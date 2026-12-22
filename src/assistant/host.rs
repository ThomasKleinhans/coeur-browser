//! Pages without a window, and what is known about them. CEF calls the handlers
//! on its own threads. The tools run on another one and wait here for answers.
use super::{
    consent::{self, Answer},
    facts::{self, Act, Recent},
    line,
    outline::Refs,
};
use crate::{
    core::{Id, file_name, origin, safe_url},
    engine::blocking,
};
use cef::*;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap, HashSet},
    sync::{
        Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub const VIEW: (i32, i32) = (1280, 800);
pub const MAX_TABS: usize = 8;
/// Time during which a request is taken for the effect of a click.
const EFFECT: Duration = Duration::from_secs(4);
/// One answer of the user covers the requests that follow it.
const COVERED: Duration = Duration::from_secs(15);

#[derive(Default)]
pub struct Page {
    pub url: String,
    pub title: String,
    pub loading: bool,
    pub failure: Option<String>,
    pub back: bool,
    pub forward: bool,
    pub refs: Refs,
    /// Things that happened, told once with the next answer.
    pub news: Vec<String>,
    acted: Option<Instant>,
    /// Last text written by the assistant in this document.
    wrote: Option<String>,
    allowed: Option<Instant>,
}

impl Page {
    fn covered(&self) -> bool {
        self.allowed.is_some_and(|at| at.elapsed() < COVERED)
    }
}

#[derive(Default)]
pub struct Pages {
    pub list: BTreeMap<Id, Page>,
    pub current: Id,
    last: Id,
    /// Sites where the user allowed sending, until the pages close.
    sites: HashSet<String>,
    /// Origins of the local network that the user allowed.
    nearby: HashSet<String>,
    questions: usize,
    pub client: String,
}

static PAGES: Mutex<Option<Pages>> = Mutex::new(None);
static CHANGED: Condvar = Condvar::new();
static ENDING: AtomicBool = AtomicBool::new(false);
/// The assistant no longer wants the answer it is waiting for.
pub static CANCELLED: AtomicBool = AtomicBool::new(false);

type Reply = Result<Value, String>;
static REPLIES: Mutex<Option<HashMap<i32, mpsc::Sender<Reply>>>> = Mutex::new(None);
static NUMBER: AtomicI32 = AtomicI32::new(1);

struct Open {
    browser: Browser,
    _observer: Option<Registration>,
}

// CEF UI thread only.
thread_local! { static OPEN: RefCell<HashMap<Id, Open>> = RefCell::new(HashMap::new()); }

fn lock() -> MutexGuard<'static, Option<Pages>> {
    PAGES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads or changes what is known. Never calls CEF inside.
pub fn with<T>(change: impl FnOnce(&mut Pages) -> T) -> T {
    let result = change(lock().get_or_insert_default());
    CHANGED.notify_all();
    result
}

fn page<T: Default>(id: Id, change: impl FnOnce(&mut Page) -> T) -> T {
    with(|pages| pages.list.get_mut(&id).map(change).unwrap_or_default())
}

pub fn ended() -> bool {
    ENDING.load(Ordering::Relaxed)
}

/// Waits until the test holds or the time is over. The time stands still while
/// the user reads a question.
pub fn wait(mut limit: Duration, mut done: impl FnMut(&Pages) -> bool) -> bool {
    const STEP: Duration = Duration::from_millis(50);
    let mut guard = lock();
    loop {
        let pages = guard.get_or_insert_default();
        let asking = pages.questions > 0;
        if !asking && done(pages) {
            return true;
        }
        if limit.is_zero() || ended() || CANCELLED.load(Ordering::Relaxed) {
            return false;
        }
        let start = Instant::now();
        guard = CHANGED
            .wait_timeout(guard, STEP)
            .unwrap_or_else(|e| e.into_inner())
            .0;
        if !asking {
            limit = limit.saturating_sub(start.elapsed());
        }
    }
}

/// Runs on the CEF UI thread.
pub fn on_ui(work: impl FnOnce() + Send + 'static) {
    let work: Job = std::sync::Arc::new(Mutex::new(Some(Box::new(work))));
    post_task(ThreadId::UI, Some(&mut Work::new(work)));
}

type Job = std::sync::Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>;

wrap_task! {
    struct Work { work: Job }
    impl Task {
        fn execute(&self) {
            let work = self.work.lock().ok().and_then(|mut slot| slot.take());
            if let Some(work) = work {
                work();
            }
        }
    }
}

fn host(id: Id) -> Option<BrowserHost> {
    let browser = OPEN.with_borrow(|open| open.get(&id).map(|o| o.browser.clone()));
    browser?.host()
}

pub fn browser(id: Id, act: impl FnOnce(Browser) + Send + 'static) {
    on_ui(move || {
        let browser = OPEN.with_borrow(|open| open.get(&id).map(|o| o.browser.clone()));
        if let Some(browser) = browser {
            act(browser);
        }
    });
}

/// Sends one command of the DevTools protocol and waits for its result. This
/// channel stays inside the process. No debugging port is opened.
pub fn call(id: Id, method: &str, params: Value) -> Reply {
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = mpsc::channel();
    let replies = || REPLIES.lock().unwrap_or_else(|e| e.into_inner());
    replies().get_or_insert_default().insert(number, sender);
    let message = json!({"id": number, "method": method, "params": params}).to_string();
    on_ui(move || {
        if let Some(host) = host(id) {
            host.send_dev_tools_message(Some(message.as_bytes()));
        }
    });
    let start = Instant::now();
    let result = loop {
        match receiver.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => break result,
            Err(_) if ended() || CANCELLED.load(Ordering::Relaxed) => break Err("Stopped".into()),
            Err(_) if start.elapsed() > Duration::from_secs(15) => {
                break Err("The page does not answer. It may be busy.".into());
            }
            Err(_) => {}
        }
    };
    replies().get_or_insert_default().remove(&number);
    result
}

wrap_dev_tools_message_observer! {
    struct Answers {}
    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self, _browser: Option<&mut Browser>, message: i32, success: i32, result: Option<&[u8]>,
        ) {
            let value = serde_json::from_slice::<Value>(result.unwrap_or(b"{}")).unwrap_or_default();
            let reply = if success != 0 {
                Ok(value)
            } else {
                Err(value["message"].as_str().unwrap_or("Chromium refused").to_owned())
            };
            let mut replies = REPLIES.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(sender) = replies.get_or_insert_default().remove(&message) {
                let _ = sender.send(reply);
            }
        }
    }
}

/// Opens a page and makes it the current one. None when there are too many.
pub fn open(url: &str) -> Option<Id> {
    let id = with(|pages| {
        if pages.list.len() >= MAX_TABS {
            return None;
        }
        pages.last += 1;
        pages.current = pages.last;
        let page = Page {
            url: url.to_owned(),
            loading: true,
            ..Page::default()
        };
        pages.list.insert(pages.last, page);
        Some(pages.last)
    })?;
    let url = url.to_owned();
    on_ui(move || create(id, &url));
    Some(id)
}

fn create(id: Id, url: &str) {
    let window = WindowInfo {
        windowless_rendering_enabled: 1,
        runtime_style: RuntimeStyle::ALLOY,
        ..Default::default()
    };
    let settings = BrowserSettings {
        // Nobody watches. Pages still see their timers run.
        windowless_frame_rate: 10,
        ..Default::default()
    };
    let browser = browser_host_create_browser_sync(
        Some(&window),
        Some(&mut Visitor::new(id)),
        Some(&CefString::from(url)),
        Some(&settings),
        None,
        None,
    );
    let Some(browser) = browser else {
        return page(id, |page| {
            page.loading = false;
            page.failure = Some("Chromium could not open a page".to_owned());
        });
    };
    let observer = browser.host().and_then(|host| {
        host.set_audio_muted(1);
        host.add_dev_tools_message_observer(Some(&mut Answers::new()))
    });
    let open = Open {
        browser,
        _observer: observer,
    };
    OPEN.with_borrow_mut(|all| all.insert(id, open));
    show(false);
}

/// Pages that are not in use stop drawing, and Chromium slows their timers.
pub fn show(rest: bool) {
    let current = with(|pages| pages.current);
    let hosts: Vec<_> = OPEN.with_borrow(|open| {
        open.iter()
            .filter_map(|(id, open)| Some((*id, open.browser.host()?)))
            .collect()
    });
    for (id, host) in hosts {
        host.was_hidden(i32::from(rest || id != current));
    }
}

pub fn close(id: Id) {
    on_ui(move || {
        if let Some(host) = host(id) {
            host.close_browser(1);
        }
    });
}

/// Closes everything, then ends the message loop.
pub fn end() {
    ENDING.store(true, Ordering::Relaxed);
    CHANGED.notify_all();
    on_ui(|| {
        let hosts: Vec<_> =
            OPEN.with_borrow(|open| open.values().filter_map(|o| o.browser.host()).collect());
        if hosts.is_empty() {
            quit_message_loop();
        }
        for host in hosts {
            host.close_browser(1);
        }
    });
}

/// The assistant is about to use the page. An answer of the user covers what
/// follows from that action, and never the next one.
pub fn acts(id: Id, asked: bool) {
    page(id, |page| {
        page.acted = Some(Instant::now());
        page.allowed = page.acted.filter(|_| asked);
    });
}

pub fn writes(id: Id, text: &str) {
    page(id, |page| page.wrote = Some(line(text, 400)));
}

pub fn news(id: Id, text: String) {
    page(id, |page| {
        if page.news.len() < 10 && page.news.last() != Some(&text) {
            page.news.push(text);
        }
    });
}

pub fn site(url: &str) -> String {
    let name = origin(url).unwrap_or_else(|| "this page".to_owned());
    line(name.strip_prefix("https://").unwrap_or(&name), 80)
}

/// Asks the user, unless an earlier answer covers this. Err holds the words for
/// the assistant.
pub fn permit(id: Id, act: Act, url: &str, what: &str) -> Result<(), String> {
    let place = origin(url).unwrap_or_default();
    let known = with(|pages| match act {
        Act::Send if pages.sites.contains(&place) => Err(()),
        Act::Nearby if pages.nearby.contains(&place) => Err(()),
        // The user has just allowed the action that this confirms.
        Act::Agree if pages.list.get(&id).is_some_and(Page::covered) => Err(()),
        _ => {
            pages.questions += 1;
            let wrote = pages.list.get(&id).and_then(|page| page.wrote.clone());
            Ok((pages.client.clone(), wrote.unwrap_or_default()))
        }
    });
    let answer = match known {
        Err(()) => Answer::Allow,
        Ok((client, wrote)) => {
            let question = consent::question(act, &client, &site(url), what, &wrote);
            let answer = consent::ask(&question);
            with(|pages| pages.questions -= 1);
            answer
        }
    };
    if !answer.allows() {
        return Err(format!(
            "{} The assistant must not try again or look for another way.",
            if answer == Answer::Refuse {
                "The user refused this action."
            } else {
                "The user did not answer in time, so Coeur refused this action."
            }
        ));
    }
    with(|pages| {
        if answer == Answer::AllowSite {
            pages.sites.insert(place.clone());
        }
        if act == Act::Nearby {
            pages.nearby.insert(place);
        }
        if let Some(page) = pages.list.get_mut(&id)
            && !matches!(act, Act::Password | Act::Card | Act::Nearby)
        {
            page.allowed = Some(Instant::now());
            page.wrote = None;
        }
    });
    Ok(())
}

/// Whether the page may ask for this address.
fn reachable(url: &str) -> bool {
    !facts::nearby(url) || origin(url).is_some_and(|o| with(|pages| pages.nearby.contains(&o)))
}

/// What the user has to allow before this request leaves.
fn doubt(id: Id, method: &str, url: &str, document: bool) -> Option<Act> {
    let (recent, own) = page(id, |page| {
        let recent = Recent {
            acted: !page.covered() && page.acted.is_some_and(|at| at.elapsed() < EFFECT),
            wrote: page.wrote.is_some(),
        };
        (recent, page.url.clone())
    });
    facts::request(method, document, facts::same_site(&own, url), recent)
}

wrap_client! {
    struct Visitor { id: Id }
    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> { Some(Nothing::new()) }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(Lifetime::new(self.id)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Display::new(self.id)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Load::new(self.id)) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Navigation::new(self.id)) }
        fn permission_handler(&self) -> Option<PermissionHandler> { Some(Refusals::new(self.id)) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(Transfers::new(self.id)) }
        fn jsdialog_handler(&self) -> Option<JsdialogHandler> { Some(Messages::new(self.id)) }
        fn dialog_handler(&self) -> Option<DialogHandler> { Some(Files::new(self.id)) }
    }
}

// Chromium draws in memory. The pictures are dropped, and `look` asks for one.
wrap_render_handler! {
    struct Nothing {}
    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                *rect = Rect { x: 0, y: 0, width: VIEW.0, height: VIEW.1 };
            }
        }
    }
}

wrap_life_span_handler! {
    struct Lifetime { id: Id }
    impl LifeSpanHandler {
        fn on_before_popup(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>, _popup_id: i32,
            target: Option<&CefString>, _name: Option<&CefString>,
            _disposition: WindowOpenDisposition, gesture: i32, _features: Option<&PopupFeatures>,
            _window: Option<&mut WindowInfo>, _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>, _extra: Option<&mut Option<DictionaryValue>>,
            _no_js_access: Option<&mut i32>,
        ) -> i32 {
            let url = target.map(ToString::to_string).unwrap_or_default();
            let opened = (gesture != 0 && safe_url(&url)).then(|| open(&url)).flatten();
            news(self.id, match opened {
                Some(tab) => format!("The page opened tab {tab}, which is now the current one."),
                None => "The page tried to open another window. Coeur blocked it.".to_owned(),
            });
            1
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            blocking::page_closed(self.id);
            with(|pages| {
                pages.list.remove(&self.id);
                if pages.current == self.id {
                    pages.current = pages.list.keys().next_back().copied().unwrap_or(0);
                }
            });
            let open = OPEN.with_borrow_mut(|open| open.remove(&self.id));
            let last = OPEN.with_borrow(HashMap::is_empty);
            drop(open);
            if ended() && last {
                quit_message_loop();
            } else if !ended() {
                on_ui(|| show(false));
            }
        }
    }
}

wrap_display_handler! {
    struct Display { id: Id }
    impl DisplayHandler {
        fn on_address_change(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>,
        ) {
            if frame.is_some_and(|f| f.is_main() != 0) {
                let url = url.map(ToString::to_string).unwrap_or_default();
                page(self.id, |page| page.url = url);
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = line(&title.map(ToString::to_string).unwrap_or_default(), 160);
            page(self.id, |page| page.title = title);
        }
    }
}

wrap_load_handler! {
    struct Load { id: Id }
    impl LoadHandler {
        fn on_load_start(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _kind: TransitionType,
        ) {
            if frame.is_some_and(|f| f.is_main() != 0) {
                page(self.id, |page| {
                    page.refs.forget();
                    page.wrote = None;
                });
            }
        }

        fn on_loading_state_change(
            &self, browser: Option<&mut Browser>, loading: i32, back: i32, forward: i32,
        ) {
            if loading == 0 && let Some(frame) = browser.and_then(|b| b.main_frame()) {
                blocking::page_settled(self.id, CefString::from(&frame.url()).to_string());
            }
            page(self.id, |page| {
                page.loading = loading != 0;
                page.back = back != 0;
                page.forward = forward != 0;
                if loading != 0 {
                    page.failure = None;
                }
            });
        }

        fn on_load_error(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            code: Errorcode, _text: Option<&CefString>, url: Option<&CefString>,
        ) {
            if code != Errorcode::ABORTED && frame.is_some_and(|f| f.is_main() != 0) {
                let url = url.map(ToString::to_string).unwrap_or_default();
                let reason = format!("{:?}", sys::cef_errorcode_t::from(code));
                page(self.id, |page| {
                    page.url = url;
                    page.failure = Some(reason);
                });
            }
        }
    }
}

wrap_request_handler! {
    struct Navigation { id: Id }
    impl RequestHandler {
        fn resource_request_handler(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            _request: Option<&mut Request>, _navigation: i32, _download: i32,
            _initiator: Option<&CefString>, _disable: Option<&mut i32>,
        ) -> Option<ResourceRequestHandler> {
            Some(Gate::new(self.id))
        }

        fn on_before_browse(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            request: Option<&mut Request>, _gesture: i32, _redirect: i32,
        ) -> i32 {
            let main = frame.is_none_or(|f| f.is_main() != 0);
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            if !main {
                return 0;
            }
            if !safe_url(&url) {
                news(self.id, "The page led to something other than a web address. Coeur blocked it.".into());
                return 1;
            }
            if !reachable(&url) {
                news(self.id, format!("The page led to {}, on the local network. Coeur blocked it. open_page can ask the user.", site(&url)));
                return 1;
            }
            blocking::page_changed(self.id, url);
            0
        }

        fn on_open_urlfrom_tab(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            target: Option<&CefString>, disposition: WindowOpenDisposition, gesture: i32,
        ) -> i32 {
            if disposition == WindowOpenDisposition::CURRENT_TAB {
                return 0;
            }
            let url = target.map(ToString::to_string).unwrap_or_default();
            if gesture != 0 && safe_url(&url) && let Some(tab) = open(&url) {
                news(self.id, format!("The page opened tab {tab}, which is now the current one."));
            }
            1
        }

        fn on_render_process_terminated(
            &self, _browser: Option<&mut Browser>, _status: TerminationStatus,
            _code: i32, _description: Option<&CefString>,
        ) {
            page(self.id, |page| {
                page.loading = false;
                page.failure = Some("The page crashed. Reload it.".to_owned());
            });
        }
    }
}

wrap_resource_request_handler! {
    struct Gate { id: Id }
    impl ResourceRequestHandler {
        // CEF IO thread. A question is asked elsewhere, and the request waits.
        fn on_before_resource_load(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            request: Option<&mut Request>, callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let Some(request) = request else { return ReturnValue::CANCEL };
            let url = CefString::from(&request.url()).to_string();
            if !reachable(&url) || blocking::refuses(self.id, request) {
                return ReturnValue::CANCEL;
            }
            let kind = request.resource_type();
            let document = matches!(kind, ResourceType::MAIN_FRAME | ResourceType::SUB_FRAME);
            // Reports that a page sends about itself, without any answer.
            if matches!(kind, ResourceType::PING | ResourceType::CSP_REPORT) {
                return ReturnValue::CONTINUE;
            }
            let method = CefString::from(&request.method()).to_string();
            if doubt(self.id, &method, &url, document).is_none() {
                return ReturnValue::CONTINUE;
            }
            let Some(callback) = callback.map(|callback| callback.clone()) else {
                return ReturnValue::CANCEL;
            };
            let id = self.id;
            // Counted now, so that the tool that clicked waits for the answer.
            with(|pages| pages.questions += 1);
            std::thread::spawn(move || {
                static TURN: Mutex<()> = Mutex::new(());
                let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
                // An answer given meanwhile can cover this request too.
                let result = match doubt(id, &method, &url, document) {
                    Some(act) => permit(id, act, &url, ""),
                    None => Ok(()),
                };
                drop(turn);
                match result {
                    Ok(()) => callback.cont(),
                    Err(reason) => {
                        page(id, |page| page.acted = None);
                        news(id, reason);
                        callback.cancel();
                    }
                }
                with(|pages| pages.questions -= 1);
            });
            ReturnValue::CONTINUE_ASYNC
        }

        fn on_protocol_execution(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            _request: Option<&mut Request>, allow: Option<&mut i32>,
        ) {
            if let Some(allow) = allow {
                *allow = 0;
            }
        }
    }
}

wrap_permission_handler! {
    struct Refusals { id: Id }
    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            _origin: Option<&CefString>, _wanted: u32, callback: Option<&mut MediaAccessCallback>,
        ) -> i32 {
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }

        fn on_show_permission_prompt(
            &self, _browser: Option<&mut Browser>, _prompt: u64, _origin: Option<&CefString>,
            _wanted: u32, callback: Option<&mut PermissionPromptCallback>,
        ) -> i32 {
            if let Some(callback) = callback {
                callback.cont(PermissionRequestResult::DENY);
            }
            1
        }
    }
}

wrap_jsdialog_handler! {
    struct Messages { id: Id }
    impl JsdialogHandler {
        fn on_jsdialog(
            &self, _browser: Option<&mut Browser>, _origin: Option<&CefString>,
            kind: JsdialogType, text: Option<&CefString>, _default: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>, _suppress: Option<&mut i32>,
        ) -> i32 {
            let text = line(&text.map(ToString::to_string).unwrap_or_default(), 300);
            let Some(callback) = callback.map(|callback| callback.clone()) else { return 0 };
            if kind == JsdialogType::CONFIRM {
                // Often the last step before something is deleted.
                let id = self.id;
                let url = page(id, |page| page.url.clone());
                with(|pages| pages.questions += 1);
                std::thread::spawn(move || {
                    let result = permit(id, Act::Agree, &url, &text);
                    let yes = result.is_ok();
                    news(id, match result {
                        Ok(()) => format!("The page asked \"{text}\" and the user agreed."),
                        Err(reason) => format!("The page asked \"{text}\". {reason}"),
                    });
                    on_ui(move || callback.cont(i32::from(yes), None));
                    with(|pages| pages.questions -= 1);
                });
            } else {
                news(self.id, format!("The page showed a message: \"{text}\""));
                callback.cont(i32::from(kind == JsdialogType::ALERT), None);
            }
            1
        }

        fn on_before_unload_dialog(
            &self, _browser: Option<&mut Browser>, _text: Option<&CefString>, _reload: i32,
            callback: Option<&mut JsdialogCallback>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };
            callback.cont(1, None);
            1
        }
    }
}

wrap_dialog_handler! {
    struct Files { id: Id }
    impl DialogHandler {
        fn on_file_dialog(
            &self, _browser: Option<&mut Browser>, _mode: FileDialogMode, _title: Option<&CefString>,
            _path: Option<&CefString>, _filters: Option<&mut CefStringList>,
            _extensions: Option<&mut CefStringList>, _names: Option<&mut CefStringList>,
            callback: Option<&mut FileDialogCallback>,
        ) -> i32 {
            news(self.id, "The page asked for a file. An assistant cannot give files to a page.".into());
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }
    }
}

/// A name that no file has yet.
fn free_path(name: &str) -> Option<std::path::PathBuf> {
    let folder = crate::storage::downloads_folder()?;
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) => (stem, format!(".{extension}")),
        None => (name, String::new()),
    };
    (0..1000)
        .map(|n| match n {
            0 => folder.join(name),
            n => folder.join(format!("{stem} ({n}){extension}")),
        })
        .find(|path| !path.exists())
}

wrap_download_handler! {
    struct Transfers { id: Id }
    impl DownloadHandler {
        // The answer comes from the user, once the name of the file is known.
        fn can_download(
            &self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>,
        ) -> i32 {
            1
        }

        fn on_before_download(
            &self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>,
            name: Option<&CefString>, callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            // Without a call to the callback, the download is cancelled.
            let (Some(item), Some(callback)) = (item, callback.map(|c| c.clone())) else { return 1 };
            let url = CefString::from(&item.url()).to_string();
            let name = file_name(&name.map(ToString::to_string).unwrap_or_default());
            let id = self.id;
            with(|pages| pages.questions += 1);
            std::thread::spawn(move || {
                match permit(id, Act::Download, &url, &name) {
                    Ok(()) => match free_path(&name).as_ref().and_then(|p| p.to_str()) {
                        Some(path) => callback.cont(Some(&CefString::from(path)), 0),
                        None => news(id, "The Downloads folder is not available.".into()),
                    },
                    Err(reason) => news(id, reason),
                }
                with(|pages| pages.questions -= 1);
            });
            1
        }

        fn on_download_updated(
            &self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>,
            _callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = item.filter(|item| item.is_valid() != 0) else { return };
            let path = CefString::from(&item.full_path()).to_string();
            if path.is_empty() {
                return;
            }
            if item.is_complete() != 0 {
                news(self.id, format!("Download finished: {path}"));
            } else if item.is_canceled() != 0 || item.is_interrupted() != 0 {
                news(self.id, format!("Download failed: {path}"));
            }
        }
    }
}
