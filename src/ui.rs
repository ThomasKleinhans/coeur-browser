mod assistants;
#[cfg(feature = "resource-bench")]
mod bench;
#[cfg(feature = "tab-smoke")]
mod blocking_check;
#[cfg(feature = "tab-smoke")]
mod downloads_check;
mod privacy;
#[cfg(feature = "tab-smoke")]
mod privacy_check;
#[cfg(feature = "tab-smoke")]
mod private_check;
mod resources;
#[cfg(feature = "tab-smoke")]
mod scenes;
#[cfg(feature = "tab-smoke")]
mod sidebar_check;
#[cfg(feature = "tab-smoke")]
mod sleep_check;
#[cfg(feature = "tab-smoke")]
mod smoke;
mod updates;
mod vault;
#[cfg(feature = "tab-smoke")]
mod vault_check;
mod views;
mod wake;
#[cfg(feature = "tab-smoke")]
mod wake_check;
use crate::{
    controls::{self, Controls, Open, Status, TabItem, site},
    core::{
        self, Answer, Command, Download, Downloads, Failure, FailureKind, Id, Popup, Progress,
        Session, TabAct,
    },
    engine::{self, Event},
};
use cef::*;
use resources::{Activity, Manager, WINDOW_CLOSE};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};
pub use updates::{install_update, update_news};

// Only the CEF UI thread touches Views. Delegates keep IDs, never the shell.
// Post commands and callbacks so CEF can finish dispatching before we change
// the view hierarchy (especially important inside DoClose and button handlers).
thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
    static INVALIDATIONS: RefCell<HashMap<Id, usize>> = RefCell::new(HashMap::new());
    static EXIT: Cell<bool> = const { Cell::new(false) };
}

enum Message {
    Command(Command),
    Browser(Id, Event),
    Startup,
    Shutdown,
    Destroyed,
    ThemeChanged,
    WindowGeometry,
    /// Shows what the last page events changed, all at once.
    Repaint,
    /// A short message has been shown long enough.
    Expired(u64),
    /// Result of the work of the password module, and the state it is for.
    Vault(u64, crate::vault::News),
    /// A copied password has been in the clipboard long enough.
    ForgetCopy(u32),
}

wrap_task! {
    struct Dispatch { message: std::rc::Rc<RefCell<Option<Message>>> }
    impl Task {
        fn execute(&self) {
            if let Some(message) = self.message.take() {
                SHELL.with_borrow_mut(|slot| {
                    if let Some(shell) = slot {
                        shell.handle(message);
                    }
                });
            }
        }
    }
}

fn post(message: Message) {
    let payload = std::rc::Rc::new(RefCell::new(Some(message)));
    post_task(ThreadId::UI, Some(&mut Dispatch::new(payload)));
}

pub fn command(cmd: Command) {
    post(Message::Command(cmd));
}
fn invalidates_sleep(event: &Event) -> bool {
    matches!(
        event,
        Event::Interaction(_)
            | Event::Document
            | Event::Capture(_)
            | Event::Audible
            | Event::Loading(true, ..)
            | Event::Address(_)
            | Event::Crashed
            | Event::Failed(_)
    )
}

fn event_pending(id: Id) -> bool {
    INVALIDATIONS.with_borrow(|counts| counts.contains_key(&id))
}

fn acknowledge(id: Id) {
    INVALIDATIONS.with_borrow_mut(|counts| {
        if let Some(count) = counts.get_mut(&id) {
            *count -= 1;
            if *count == 0 {
                counts.remove(&id);
            }
        }
    });
}

fn mark_pending(id: Id, event: &Event) {
    // All originating handlers run on the CEF UI thread. Mark unsafe-to-sleep
    // synchronously, including callbacks re-entering while SHELL is borrowed.
    if invalidates_sleep(event) {
        INVALIDATIONS.with_borrow_mut(|counts| *counts.entry(id).or_default() += 1);
    }
}

pub fn event(id: Id, event: Event) {
    mark_pending(id, &event);
    post(Message::Browser(id, event));
}

wrap_browser_view_delegate! {
    struct Page {}
    impl ViewDelegate {}
    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
    }
}

const WINDOW_SIZE: Size = Size {
    width: 1100,
    height: 760,
};

fn centered_window(area: Rect) -> Rect {
    if area.width <= 0 || area.height <= 0 {
        return Rect::default();
    }
    let width = WINDOW_SIZE.width.min(area.width);
    let height = WINDOW_SIZE.height.min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

/// Physical point of the display that `COEUR_BROWSER_SCREEN=x,y` selects. The
/// checks use it to stay away from the display somebody is working on.
fn chosen_point(value: &str) -> Option<Point> {
    let (x, y) = value.split_once(',')?;
    Some(Point {
        x: x.trim().parse().ok()?,
        y: y.trim().parse().ok()?,
    })
}

/// None when a display was asked for but cannot be used.
fn startup_bounds() -> Option<Rect> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetPhysicalCursorPos};

    if let Some(value) = std::env::var_os(crate::SCREEN) {
        let point = value.to_str().and_then(chosen_point)?;
        let display = display_get_nearest_point(Some(&point), 1)?;
        return Some(centered_window(display.work_area()));
    }
    let mut cursor = POINT::default();
    // SAFETY: cursor is writable for the one POINT returned by User32.
    let available = unsafe { GetPhysicalCursorPos(&mut cursor) } != 0;
    let display = available
        .then(|| {
            display_get_nearest_point(
                Some(&Point {
                    x: cursor.x,
                    y: cursor.y,
                }),
                1,
            )
        })
        .flatten()
        .or_else(display_get_primary);
    Some(display.map_or_else(Rect::default, |display| {
        centered_window(display.work_area())
    }))
}

wrap_window_delegate! {
    struct FrameDelegate { bounds: Rect }
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            WINDOW_SIZE
        }
        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 900, height: 470 }
        }
    }
    impl PanelDelegate {}
    impl WindowDelegate {
        fn initial_bounds(&self, _window: Option<&mut Window>) -> Rect { self.bounds.clone() }
        fn is_frameless(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn on_window_bounds_changed(&self, _window: Option<&mut Window>, _bounds: Option<&Rect>) {
            post(Message::WindowGeometry);
        }
        fn window_runtime_style(&self) -> RuntimeStyle { RuntimeStyle::ALLOY }
        fn can_resize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 { 1 }
        fn on_accelerator(&self, _window: Option<&mut Window>, id:i32) -> i32 {
            crate::controls::accelerator(id)
        }
        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            if EXIT.get() { return 1; }
            post(Message::Shutdown);
            0
        }
        fn on_theme_colors_changed(&self, _window: Option<&mut Window>, _chrome_theme: i32) {
            post(Message::ThemeChanged);
        }
        fn on_window_destroyed(&self, _window: Option<&mut Window>) {
            post(Message::Destroyed);
        }
    }
}

struct Live {
    activity: Activity,
    view: BrowserView,
    loading: bool,
    back: bool,
    forward: bool,
    failure: Option<Failure>,
    restore: Option<wake::Restore>,
    request: Option<Request>,
    /// Set until Chromium answers a reload asked by the shell.
    reloading: Option<i32>,
    forms: vault::Forms,
    icon: IconSearch,
}

/// Icons tried for the document of a page.
#[derive(Default)]
struct IconSearch {
    found: bool,
    asked: u8,
    /// Addresses left to try if the one asked for cannot be used.
    left: Vec<String>,
}

/// Downloads for one document. Some pages animate their icon.
const MAX_ICON_TRIES: u8 = 4;

/// A question the page is waiting on.
struct Request {
    id: u64,
    origin: String,
    own: bool,
    wanted: Vec<core::Permission>,
    /// When the question last came into view.
    shown: std::time::Instant,
}

struct Shell {
    resources: Manager,
    window: Window,
    controls: Controls,
    session: Session,
    start: String,
    live: HashMap<Id, Live>,
    /// Views kept without a renderer, so Chromium retains their history.
    asleep: HashMap<Id, Live>,
    /// Shared by the private tabs, and dropped with the last one.
    private: Option<RequestContext>,
    downloads: Downloads,
    /// Tab that last reported each active download.
    sources: HashMap<u32, Id>,
    discard_downloads: bool,
    /// Tab whose close request was held back because it is downloading.
    closing_source: Option<Id>,
    retiring: HashSet<Id>,
    pending_selection: Option<Id>,
    shutdown_request: Option<Id>,
    destroyed: bool,
    /// Panels, pages of the browser and messages.
    open: Open,
    messages: u64,
    /// Tab that goes to the workspace being created.
    moving: Option<Id>,
    /// Tab where the middle button went down.
    middle: Option<Id>,
    /// A repaint is on its way.
    repaint: Cell<bool>,
    /// The page takes the keyboard after the next paint.
    to_page: Cell<bool>,
    asked_to_sleep: Option<Id>,
    updates: updates::Updates,
    /// The password module. None while it is off.
    desk: Option<crate::vault::Desk>,
    /// State of the clipboard after a password was copied.
    copied: Option<u32>,
}

impl Shell {
    fn show(&mut self) {
        self.selection_changed();
        let id = self.session.active;
        self.pending_selection = self.retiring.contains(&id).then_some(id);
        self.leave_page();
        // A private tab has no renderer before its first address.
        let start = self.session.active().url.is_empty();
        if !start && !self.wake(id) && !self.live.contains_key(&id) && !self.retiring.contains(&id)
        {
            let restore = self.take_restore(id);
            let private = self.session.active().private;
            if private && self.private.is_none() {
                self.private = engine::private_context();
            }
            let mut context = self.private.clone().filter(|_| private);
            let url = &self.session.active().url;
            // A private page never falls back to the normal profile.
            let isolated = private == context.is_some();
            let view = isolated
                .then(|| {
                    browser_view_create(
                        Some(&mut engine::client(id)),
                        Some(&CefString::from(url.as_str())),
                        Some(&BrowserSettings::default()),
                        None,
                        context.as_mut(),
                        Some(&mut Page::new()),
                    )
                })
                .flatten();
            if let Some(view) = view {
                let mut child = View::from(&view);
                // Attaching the view starts CEF browser creation. Seed its
                // viewport from the laid-out content panel before that happens.
                let viewport = self.controls.content.size();
                if viewport.width > 0 && viewport.height > 0 {
                    child.set_size(Some(&viewport));
                }
                self.controls.content.add_child_view(Some(&mut child));
                if view.browser().is_some() {
                    self.resources.sleeping.remove(&id);
                    self.live.insert(
                        id,
                        Live {
                            activity: Activity::new(),
                            view,
                            loading: true,
                            back: false,
                            forward: false,
                            failure: None,
                            restore,
                            request: None,
                            reloading: None,
                            forms: vault::Forms::default(),
                            icon: IconSearch::default(),
                        },
                    );
                } else {
                    self.controls.content.remove_child_view(Some(&mut child));
                }
            }
        }
        self.look_soon(id);
        self.arrange();
        self.controls.content.invalidate_layout();
        self.window.layout();
        if self.live.contains_key(&id) {
            self.to_page.set(true);
        } else if !start {
            self.say(if self.retiring.contains(&id) {
                "The previous page is still closing."
            } else {
                "Could not open the page. Reload to try again."
            });
        }
        self.paint();
    }

    /// Shows the selected web page unless a page of the browser covers it.
    fn arrange(&self) {
        let covered = Controls::covered(&self.status());
        for (&key, page) in &self.live {
            let shown = i32::from(key == self.session.active && !covered);
            let view = View::from(&page.view);
            if view.is_visible() != shown {
                view.set_visible(shown);
            }
        }
    }

    fn apply_theme(&self, force: bool) {
        self.controls
            .apply_theme(&self.window, &self.session, force);
    }

    fn paint(&self) {
        self.repaint.set(false);
        let tabs: Vec<TabItem> = self
            .session
            .workspace_tabs()
            .map(|t| self.tab_item(t))
            .collect();
        self.apply_theme(false);
        self.controls.fit(&self.window, self.session.compact);
        let status = self.status();
        self.arrange();
        // The list needs its height before it can follow the selection.
        self.window.layout();
        self.controls.update(&tabs, &status);
        self.window.layout();
        let changed = self.controls.update_above(&self.window, &status);
        // Chromium moves the focus later, so it is asked for only when nothing
        // that takes the keyboard has just opened.
        let asked = self.to_page.take();
        if (changed || asked) && self.open.popup.is_none() && self.open.find.is_none() {
            self.focus_page();
        }
    }

    fn stop_downloads(&mut self, tab: Id) {
        let stopped: Vec<_> = self
            .sources
            .extract_if(|_, source| *source == tab)
            .map(|(item, _)| item)
            .collect();
        for item in stopped {
            engine::cancel_download(item);
            if let Some(mut download) = self.downloads.get(item).cloned() {
                download.progress = Progress::Canceled;
                self.downloads.update(download);
            }
        }
    }

    fn download(&mut self, tab: Id, mut item: Download) {
        // The path is empty before a destination is chosen, when there is
        // nothing to show, and again once a transfer is canceled.
        if item.path.as_os_str().is_empty() {
            if let Some(known) = self.downloads.get(item.id) {
                item.path.clone_from(&known.path);
                item.name.clone_from(&known.name);
            } else if !matches!(item.progress, Progress::Failed(_)) {
                return;
            }
        }
        let active = item.progress == Progress::Active;
        let known = item.id;
        let notice = match item.progress {
            Progress::Active => format!("Downloading {}", item.name),
            Progress::Done => format!("Downloaded {}", item.name),
            Progress::Canceled => format!("Download canceled: {}", item.name),
            Progress::Failed(reason) => format!("{}: {reason}", item.name),
        };
        if active {
            self.sources.insert(item.id, tab);
        } else {
            self.sources.remove(&item.id);
        }
        let done = item.progress == Progress::Done;
        let changed = self.downloads.update(item);
        if self.downloads.active() == 0 {
            self.discard_downloads = false;
            if self.open.popup == Some(Popup::Quit) {
                self.open.popup = None;
            }
        }
        let listed = self.open.popup == Some(Popup::Downloads);
        if changed && !listed {
            let action = if done {
                ("Show in folder", Command::ShowDownload(known))
            } else {
                ("Details", Command::Show(Popup::Downloads))
            };
            self.message(core::clean_label(&notice, 160), Some(action));
        }
        if changed || matches!(self.open.popup, Some(Popup::Downloads | Popup::Quit)) {
            self.paint();
        }
    }

    fn handle(&mut self, msg: Message) {
        if matches!(
            msg,
            Message::Command(_)
                | Message::Browser(
                    _,
                    Event::Document | Event::Loading(..) | Event::Interaction(_)
                )
        ) {
            self.mark_used();
        }
        if let Some(desk) = &mut self.desk
            && matches!(
                msg,
                Message::Command(_) | Message::Browser(_, Event::Interaction(_))
            )
        {
            desk.touch();
        }
        match msg {
            Message::Destroyed => self.destroyed = true,
            Message::Browser(id, Event::Closed) => {
                self.retiring.remove(&id);
                self.resources.closed(id);
                self.asleep.remove(&id);
                if self.live.remove(&id).is_some() && !EXIT.get() {
                    self.say("The page closed. Reload to try again.");
                    self.paint();
                }
                if !EXIT.get()
                    && id == self.session.active
                    && !self.live.contains_key(&id)
                    && self.pending_selection == Some(id)
                    && self.shutdown_request.is_none()
                {
                    self.show();
                }
            }
            _ if EXIT.get() => return,
            Message::ThemeChanged => {
                self.apply_theme(true);
                self.paint();
            }
            Message::WindowGeometry => self.paint(),
            Message::Repaint => {
                if self.repaint.take() {
                    self.paint();
                }
            }
            Message::Expired(message) => self.expire(message),
            Message::Vault(turn, news) => self.vault_news(turn, news),
            Message::ForgetCopy(number) => self.copy_expired(number),
            Message::Browser(id, Event::Form(form)) => self.form_seen(id, form),
            Message::Browser(id, Event::Details(filled)) => self.details_filled(id, filled),
            Message::Browser(
                id,
                Event::Login {
                    url,
                    name,
                    password,
                },
            ) => self.login_sent(id, url, name, password),
            Message::Startup => {
                let quiet = engine::set_preferences();
                self.watch_input();
                self.window.layout();
                self.show();
                if !quiet {
                    self.say("Chromium may keep its own browsing history. Erase browsing data to remove it.");
                    self.paint();
                }
            }
            Message::Shutdown => {
                // Closing would cancel transfers. Ask first.
                if self.downloads.active() > 0 && !self.discard_downloads {
                    self.open.popup = Some(Popup::Quit);
                    self.paint();
                } else {
                    self.shutdown();
                }
            }
            Message::Command(cmd) => {
                // A cancelled beforeunload leaves the page open. A subsequent
                // user command abandons that pending window-close request.
                if self.shutdown_request.is_some() {
                    self.shutdown_request = None;
                    self.updates.restart = false;
                    self.show();
                }
                // The same after the question about downloads.
                if self.open.popup == Some(Popup::Quit) && cmd != Command::DiscardDownloads {
                    self.updates.restart = false;
                }
                self.apply(cmd);
            }
            Message::Browser(id, Event::Ready) => {
                if self.live.contains_key(&id) {
                    let shutdown = self.shutdown_request == Some(id);
                    let sleep = self.resources.pending.remove(&id);
                    self.detach(id);
                    if shutdown {
                        self.shutdown_request = None;
                        self.shutdown();
                    } else if let Some(reason) = sleep {
                        self.fell_asleep(id, reason);
                        if self.shutdown_request.is_none() {
                            if self.session.active == id {
                                self.show();
                            } else {
                                self.paint();
                            }
                        }
                    } else if self.session.tabs.len() == 1 {
                        self.shutdown();
                    } else {
                        self.session.close(id);
                        self.show();
                    }
                }
            }
            Message::Browser(id, Event::Download(item)) => self.download(id, item),
            Message::Browser(
                id,
                Event::Permission {
                    request,
                    origin,
                    own,
                    wanted,
                },
            ) => self.permission_asked(id, request, origin, own, wanted),
            Message::Browser(id, Event::PermissionGone) => {
                if let Some(page) = self.live.get_mut(&id) {
                    page.request = None;
                    self.paint();
                }
            }
            Message::Browser(id, Event::Checked(token, verdict)) => {
                self.frame_checked(id, token, verdict);
            }
            Message::Browser(id, Event::Position(message, position)) => {
                self.position_measured(id, message, position);
            }
            Message::Browser(id, Event::Crashed) if self.resources.releasing.contains(&id) => {
                acknowledge(id);
                self.renderer_released(id);
            }
            Message::Browser(id, ev) => {
                if invalidates_sleep(&ev) {
                    acknowledge(id);
                }
                self.receive(id, ev);
            }
        }
        // The next private tab starts empty, even if a page is still closing.
        if !self.session.has_private_tabs() {
            self.private = None;
        }
        self.pace();
        if self.destroyed
            && self.retiring.is_empty()
            && self.live.is_empty()
            && self.asleep.is_empty()
        {
            quit_message_loop();
        }
    }

    fn shutdown(&mut self) {
        // A Ready callback authorizes tearing down just this view. Do not
        // ask the same host to close twice after intercepting DoClose.
        self.pending_selection = None;
        // Sleeping views cannot veto. Close them first, through the same path.
        if let Some(id) = self.asleep.keys().next().copied()
            && let Some(page) = self.asleep.remove(&id)
        {
            self.shutdown_request = Some(id);
            let host = page.view.browser().and_then(|b| b.host());
            self.live.insert(id, page);
            if let Some(host) = host {
                self.resources.pending.insert(id, WINDOW_CLOSE);
                host.close_browser(0);
            } else {
                self.live.remove(&id);
                self.shutdown();
            }
            return;
        }
        // Keep the selected page available if another tab vetoes shutdown.
        let candidate = self
            .live
            .iter()
            .find(|(id, _)| **id != self.session.active)
            .or_else(|| self.live.iter().next());
        if let Some((&id, page)) = candidate {
            self.shutdown_request = Some(id);
            if let Some(host) = page.view.browser().and_then(|b| b.host()) {
                // Preserve session membership even if a command cancels the
                // window close before this host's asynchronous Ready arrives.
                self.resources.pending.insert(id, WINDOW_CLOSE);
                host.close_browser(0);
                return;
            }
            self.live.remove(&id);
            self.shutdown();
            return;
        }
        EXIT.set(true);
        self.forget_copy();
        self.updates.leave(!self.session.updates_off);
        self.window.close();
    }

    fn detach(&mut self, id: Id) {
        self.stop_downloads(id);
        self.drop_request(id);
        if let Some(page) = self.live.remove(&id) {
            self.retiring.insert(id);
            self.controls
                .content
                .remove_child_view(Some(&mut View::from(&page.view)));
        }
    }

    fn close_tab(&mut self, id: Id) {
        if self.session.tabs.len() == 1 && id == self.session.active {
            self.window.close();
            return;
        }
        // CEF stops reporting a transfer once its page is gone.
        if self.sources.values().any(|&tab| tab == id)
            && self.closing_source.replace(id) != Some(id)
        {
            self.message(
                "This tab is downloading a file. Closing it cancels the download.".to_owned(),
                Some(("Close anyway", Command::CloseTab(id))),
            );
            self.paint();
            return;
        }
        self.closing_source = None;
        if self.session.tabs.iter().any(|t| t.id == id && !t.private) {
            self.message("Tab closed".to_owned(), Some(("Reopen", Command::Reopen)));
        }
        let selected = id == self.session.active;
        self.resources.sleeping.remove(&id);
        self.resources.pending.remove(&id);
        self.resources.probes.remove(&id);
        if let Some(page) = self.asleep.remove(&id) {
            self.live.insert(id, page);
        }
        if let Some(host) = self
            .live
            .get(&id)
            .and_then(|page| page.view.browser())
            .and_then(|b| b.host())
        {
            self.shutdown_request = None;
            host.close_browser(0);
        } else {
            self.session.close(id);
            if selected {
                self.show();
            } else {
                self.paint();
            }
        }
    }

    /// Asks for the next icon of a page, if one is left to try.
    fn ask_icon(&mut self, id: Id) {
        let (Some(page), Some(tab)) = (
            self.live.get_mut(&id),
            self.session.tabs.iter().find(|t| t.id == id),
        ) else {
            return;
        };
        if page.icon.left.is_empty() || page.icon.asked == MAX_ICON_TRIES {
            return;
        }
        let address = page.icon.left.remove(0);
        page.icon.asked += 1;
        if let Some(host) = page.view.browser().and_then(|b| b.host()) {
            engine::download_icon(&host, id, tab.url.clone(), address);
        }
    }

    fn receive(&mut self, id: Id, ev: Event) {
        if matches!(ev, Event::Document | Event::Crashed) {
            self.drop_request(id);
        }
        let Some(page) = self.live.get_mut(&id) else {
            return;
        };
        let Some(tab) = self.session.tabs.iter_mut().find(|t| t.id == id) else {
            return;
        };
        if matches!(ev, Event::Document | Event::Loading(..) | Event::Failed(_)) {
            page.reloading = None;
        }
        match ev {
            // Nothing shown depends on these.
            Event::Interaction(typed) => {
                page.activity.typed |= typed;
                self.look_soon(id);
                return;
            }
            Event::Audible => {
                page.activity.sounded = true;
                return;
            }
            // Input belonged to the document that has just been replaced.
            Event::Document => {
                page.activity.typed = false;
                page.activity.sounded = false;
                page.forms.renew();
                page.icon = IconSearch::default();
                if id == self.session.active
                    && let Some(search) = &mut self.open.find
                {
                    search.count = 0;
                }
            }
            Event::Found(count, active, last) => {
                if id != self.session.active {
                    return;
                }
                let Some(search) = &mut self.open.find else {
                    return;
                };
                if !search.text.is_empty() {
                    (search.count, search.active) = (count, active);
                    // A new search only counts. Go to the first match.
                    if last && active == 0 && count > 0 && !search.started {
                        search.started = true;
                        self.apply(Command::FindStep(true));
                        return;
                    }
                    if last {
                        controls::tell(&self.window, &controls::found_position(search));
                    }
                }
            }
            Event::Notice(text) => {
                if id == self.session.active {
                    let host = site(&tab.url);
                    self.say(if text == "Pop-up blocked" && !host.is_empty() {
                        format!("{text} on {host}")
                    } else {
                        text
                    });
                } else {
                    return;
                }
            }
            Event::Capture(on) => page.activity.capture = on,
            Event::Popup(url) if self.shutdown_request.is_none() && core::safe_url(&url) => {
                if tab.private {
                    self.session.new_private_tab(url);
                } else {
                    self.session.new_tab(url);
                }
                self.show();
                return;
            }
            Event::Title(title) => {
                tab.title = title
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(256)
                    .collect()
            }
            Event::Icons(addresses) => {
                // A private tab shows no icon, so that it leaves none behind.
                if tab.private || page.icon.found {
                    return;
                }
                let addresses = engine::ranked_icons(addresses);
                page.icon.found = addresses
                    .first()
                    .is_some_and(|address| self.session.take_known_icon(id, address));
                if !page.icon.found {
                    page.icon.left = addresses;
                    self.ask_icon(id);
                    return;
                }
            }
            Event::Icon {
                page: asked_by,
                address,
                png,
            } => {
                if page.icon.found || !core::same_host(&asked_by, &tab.url) {
                    return;
                }
                page.icon.found = png.is_some_and(|png| self.session.add_icon(id, &address, &png));
                if !page.icon.found {
                    self.ask_icon(id);
                    return;
                }
            }
            Event::Address(url) if core::safe_url(&url) => {
                tab.url = url;
                self.look_soon(id);
            }
            Event::Loading(loading, back, forward) => {
                if loading {
                    page.failure = None;
                }
                page.loading = loading;
                page.back = back;
                page.forward = forward;
                if !loading {
                    page.restore_position(&tab.url);
                }
                if !loading && page.failure.is_none() {
                    self.session.record_visit(id);
                    self.look_now(id);
                }
            }
            Event::Failed(failure) => page.failure = Some(failure),
            Event::Crashed => {
                page.loading = false;
                page.failure = Some(Failure {
                    kind: FailureKind::Crashed,
                    code: "The page process ended unexpectedly".to_owned(),
                });
            }
            _ => return,
        }
        // Pages report several changes in a row, and drawing takes longer than
        // noting them.
        if !self.repaint.replace(true) {
            post(Message::Repaint);
        }
    }
}

pub fn open(session: Session, start: &str) -> bool {
    let Some(bounds) = startup_bounds() else {
        return false;
    };
    let Some(window) = window_create_top_level(Some(&mut FrameDelegate::new(bounds))) else {
        return false;
    };
    let Some(controls) = Controls::install(&window) else {
        EXIT.set(true);
        window.close();
        return false;
    };
    window.set_title(Some(&CefString::from("Coeur Browser")));
    controls::set_window_icon(window.window_handle().0.cast());
    engine::set_blocking(session.blocking_off, &session.ads_allowed);
    controls.apply_theme(&window, &session, false);
    let mut shell = Shell {
        resources: Manager::new(&session.limits),
        window,
        controls,
        session,
        start: start.to_owned(),
        live: HashMap::new(),
        asleep: HashMap::new(),
        private: None,
        downloads: Downloads::default(),
        sources: HashMap::new(),
        discard_downloads: false,
        closing_source: None,
        retiring: HashSet::new(),
        pending_selection: None,
        shutdown_request: None,
        destroyed: false,
        open: Open::default(),
        messages: 0,
        moving: None,
        middle: None,
        repaint: Cell::default(),
        to_page: Cell::default(),
        asked_to_sleep: None,
        updates: updates::Updates::new(),
        desk: None,
        copied: None,
    };
    shell.set_desk();
    shell.window.show();
    shell.tick_in(resources::TICK);
    SHELL.with_borrow_mut(|slot| *slot = Some(shell));
    // Let the native window be shown at its initial display scale before
    // attaching the first browser view and starting its navigation.
    post(Message::Startup);
    #[cfg(feature = "tab-smoke")]
    if crate::is_fixture_url(start) {
        smoke::start();
        wake_check::start();
        sidebar_check::start();
        sleep_check::start();
        downloads_check::start();
        privacy_check::start();
        blocking_check::start();
        private_check::start();
        vault_check::start();
        scenes::start();
    }
    #[cfg(feature = "resource-bench")]
    if crate::is_fixture_url(start) {
        bench::start();
    }
    true
}

pub fn finish() -> Option<Session> {
    SHELL
        .with_borrow_mut(Option::take)
        .map(|shell| shell.session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_initial_window_in_the_selected_monitor_work_area() {
        let centered = centered_window(Rect {
            x: -1920,
            y: 40,
            width: 1920,
            height: 1040,
        });
        assert_eq!((centered.x, centered.y), (-1510, 180));
        assert_eq!((centered.width, centered.height), (1100, 760));
        let compact = centered_window(Rect {
            x: 900,
            y: -100,
            width: 960,
            height: 700,
        });
        assert_eq!(
            (compact.x, compact.y, compact.width, compact.height),
            (900, -100, 960, 700)
        );
        assert_eq!(centered_window(Rect::default()).width, 0);
    }

    #[test]
    fn a_chosen_display_needs_two_coordinates() {
        let point = chosen_point("-960, 700").unwrap();
        assert_eq!((point.x, point.y), (-960, 700));
        for bad in ["", "1", "1,", "a,b", "1,2,3"] {
            assert!(chosen_point(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn pending_activity_blocks_sleep_until_all_invalidations_are_processed() {
        let id = 27;
        mark_pending(id, &Event::Interaction(true));
        mark_pending(id, &Event::Loading(true, false, false));
        mark_pending(id + 1, &Event::Title("New title".into()));
        assert!(event_pending(id));
        assert!(!event_pending(id + 1));
        acknowledge(id);
        assert!(event_pending(id));
        acknowledge(id);
        assert!(!event_pending(id));
    }
}
