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
mod smoke;
mod wake;
#[cfg(feature = "tab-smoke")]
mod wake_check;
use crate::{
    controls::{Controls, PageState, TabItem, site},
    core::{self, Answer, Command, Download, Downloads, Id, Progress, Session},
    engine::{self, Event},
};
use cef::*;
use resources::{Activity, Manager, WINDOW_CLOSE};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
};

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
        Event::Interaction
            | Event::Document
            | Event::Capture(_)
            | Event::Loading(true, ..)
            | Event::Address(_)
            | Event::Crashed
            | Event::Error(_)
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
    notice: String,
    restore: Option<wake::Restore>,
    request: Option<Request>,
}

/// A question the page is waiting on.
struct Request {
    id: u64,
    origin: String,
    own: bool,
    wanted: Vec<core::Permission>,
    question: String,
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
    confirm_erase: bool,
    retiring: HashSet<Id>,
    pending_selection: Option<Id>,
    shutdown_request: Option<Id>,
    destroyed: bool,
    error: String,
}

impl Shell {
    fn show(&mut self) {
        self.selection_changed();
        let id = self.session.active;
        self.pending_selection = self.retiring.contains(&id).then_some(id);
        self.error.clear();
        if !self.wake(id) && !self.live.contains_key(&id) && !self.retiring.contains(&id) {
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
                            notice: String::new(),
                            restore,
                            request: None,
                        },
                    );
                } else {
                    self.controls.content.remove_child_view(Some(&mut child));
                }
            }
        }
        for (&key, page) in &self.live {
            View::from(&page.view).set_visible(i32::from(key == id));
        }
        self.controls.content.invalidate_layout();
        self.window.layout();
        if let Some(page) = self.live.get(&id) {
            View::from(&page.view).request_focus();
        } else {
            self.error = if self.retiring.contains(&id) {
                "The previous page is still closing"
            } else {
                "Could not open the page. Reload to try again."
            }
            .into();
        }
        self.paint();
    }

    fn apply_theme(&self, force: bool) {
        self.controls.apply_theme(
            &self.window,
            self.session.theme,
            self.session.current_workspace(),
            force,
        );
    }

    fn paint(&self) {
        let tab = self.session.active();
        let tabs: Vec<_> = self
            .session
            .workspace_tabs()
            .map(|t| TabItem {
                id: t.id,
                label: self.tab_label(t),
                site: site(&t.url),
            })
            .collect();
        let page = self.live.get(&tab.id);
        let mut status = page.map_or("", |p| p.notice.as_str());
        if !self.error.is_empty() {
            status = &self.error;
        }
        let warning = self.resource_summary();
        if let Some(text) = warning {
            status = text;
        }
        self.apply_theme(false);
        self.controls.fit(&self.window, self.session.compact);
        self.controls.update(
            &self.window,
            &tabs,
            &PageState {
                status,
                loading: page.is_some_and(|p| p.loading),
                back: page.is_some_and(|p| p.back),
                forward: page.is_some_and(|p| p.forward),
                question: page
                    .and_then(|p| p.request.as_ref())
                    .map(|r| r.question.as_str()),
                confirm_erase: self.confirm_erase,
                blocked: engine::blocked_count(tab.id),
            },
            &self.session,
        );
        self.controls.show_downloads(&self.downloads);
        self.window.layout();
        self.controls.update_geometry(&self.window);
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
        if self.downloads.update(item) {
            if self.downloads.active() == 0 {
                self.discard_downloads = false;
            }
            self.error = core::clean_label(&notice, 160);
            self.paint();
        } else if self.controls.show_downloads(&self.downloads) {
            self.window.layout();
        }
    }

    fn handle(&mut self, msg: Message) {
        match msg {
            Message::Destroyed => self.destroyed = true,
            Message::Browser(id, Event::Closed) => {
                self.retiring.remove(&id);
                self.resources.closed(id);
                self.asleep.remove(&id);
                if self.live.remove(&id).is_some() && !EXIT.get() {
                    self.error = "The page closed. Reload to try again.".into();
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
            Message::Startup => {
                let quiet = engine::set_preferences();
                self.window.layout();
                self.show();
                if !quiet {
                    self.error = "Chromium may keep its own browsing history. Erase browsing data to remove it.".into();
                    self.paint();
                }
            }
            Message::Shutdown => {
                // Closing would cancel transfers. The second request confirms.
                if self.downloads.active() > 0 && !self.discard_downloads {
                    self.discard_downloads = true;
                    self.error =
                        "Downloads are in progress. Close again to cancel them and quit.".into();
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
                    self.show();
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
                        self.resources.sleeping.insert(id, reason);
                        self.resources.last_reason = Some(reason);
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
        self.resources.confirm = None;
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

    fn apply(&mut self, cmd: Command) {
        use Command::*;
        if !matches!(cmd, AllowSleep | Sleep) {
            self.resources.confirm = None;
        }
        let confirm_erase = std::mem::take(&mut self.confirm_erase);
        let id = self.session.active;
        let browser = self.live.get(&id).and_then(|page| page.view.browser());
        match cmd {
            AllowSleep | Sleep => self.request_sleep(matches!(cmd, Sleep)),
            Protect => self.toggle_protection(),
            MinimizeWindow => self.window.minimize(),
            MaximizeWindow => {
                if self.window.is_maximized() != 0 {
                    self.window.restore();
                } else {
                    self.window.maximize();
                }
            }
            CloseWindow => self.window.close(),
            Downloads => {
                self.controls.toggle_downloads();
                self.paint();
            }
            CancelDownload(item) => engine::cancel_download(item),
            ShowDownload(item) => {
                let shown = self
                    .downloads
                    .get(item)
                    .is_some_and(|d| crate::storage::show_in_folder(&d.path));
                if !shown {
                    self.error = "This file was moved or deleted.".into();
                    self.paint();
                }
            }
            Permission(answer) => self.answer_permission(answer),
            ResetSite => self.reset_site(),
            // Remembering the site would leave a trace of the private visit.
            AllowAds if self.session.active().private => {
                self.error = "Open this site in a normal tab to allow its ads.".into();
                self.paint();
            }
            AllowAds | ToggleBlocking => {
                if matches!(cmd, ToggleBlocking) {
                    self.session.blocking_off = !self.session.blocking_off;
                } else if !self.session.toggle_ads(&self.session.active().url.clone()) {
                    return;
                }
                engine::set_blocking(self.session.blocking_off, &self.session.ads_allowed);
                self.apply(Reload);
                self.paint();
            }
            EraseHistory => self.erase_history(),
            EraseData => self.erase_data(confirm_erase),
            ClearDownloads => {
                self.downloads.clear_finished();
                self.paint();
            }
            Settings => {
                self.controls.toggle_settings();
                self.paint();
            }
            ToggleTheme => {
                self.session.theme = self.session.theme.toggled();
                self.paint();
            }
            NewPrivate => {
                self.session.new_private_tab(self.start.clone());
                self.show();
                self.controls.focus();
            }
            New => {
                self.session.new_tab(self.start.clone());
                self.show();
                self.controls.focus();
            }
            Select(key) => {
                if self.session.select(key) {
                    self.controls.dismiss_palette();
                    self.show();
                }
            }
            Next | Previous => {
                self.session.cycle(if matches!(cmd, Next) { 1 } else { -1 });
                self.show();
            }
            Reopen => {
                if self.session.reopen().is_some() {
                    self.show();
                }
            }
            Close => self.close_tab(id),
            CloseTab(tab) => self.close_tab(tab),
            Workspace(workspace) => {
                if self.session.open_workspace(workspace, &self.start) {
                    self.show();
                }
            }
            CycleWorkspace(step) => {
                let workspace = self.session.next_workspace(step);
                if self.session.open_workspace(workspace, &self.start) {
                    self.show();
                }
            }
            NewWorkspace => {
                if self.session.add_workspace(&self.start) {
                    self.show();
                    self.controls.focus();
                } else {
                    self.error = "You can have up to six workspaces.".into();
                    self.paint();
                }
            }
            MoveWorkspace => {
                let workspace = self.session.next_workspace(1);
                if workspace == self.session.current_workspace() {
                    self.error = "Create a second workspace to move this tab.".into();
                } else {
                    self.session.move_active(workspace);
                    self.error.clear();
                }
                self.paint();
            }
            RenameWorkspace(name) => {
                self.session.rename_workspace(&name);
                self.paint();
            }
            ReorderWorkspace(step) => {
                self.session.reorder_workspace(step);
                self.paint();
            }
            ReorderTab(step) => {
                self.session.reorder_tab(step);
                self.paint();
            }
            Pin => {
                self.session.toggle_pin();
                if let Some(page) = self.live.get_mut(&id) {
                    page.activity.allowed = false;
                }
                self.paint();
            }
            Favorite => {
                self.session.toggle_favorite();
                self.paint();
            }
            Compact => {
                self.session.compact = !self.session.compact;
                self.paint();
            }
            Palette => {
                self.controls.toggle_palette();
                self.paint();
            }
            PaletteQuery(query) => {
                self.controls.query(query);
                self.paint();
            }
            PaletteMode(text) => {
                self.controls.palette_mode(&text);
                self.paint();
            }
            PaletteRun(query) => {
                if let Some(name) = query.trim().strip_prefix("rename ") {
                    self.controls.dismiss_palette();
                    self.apply(RenameWorkspace(name.to_owned()));
                    self.controls.focus();
                } else if let Some(target) = self.controls.first_result(&self.session, &query) {
                    self.controls.dismiss_palette();
                    match target {
                        crate::controls::ResultAction::Select(id) => self.apply(Select(id)),
                        crate::controls::ResultAction::Open(url) => self.apply(OpenSaved(url)),
                    }
                }
            }
            OpenSaved(url) => {
                if core::safe_url(&url) {
                    self.controls.dismiss_palette();
                    self.session.new_tab(url);
                    self.show();
                }
            }
            Focus => self.controls.focus(),
            AddressBlur => self.controls.address_blurred(&self.window),
            FocusPage => {
                if let Some(page) = self.live.get(&id) {
                    View::from(&page.view).request_focus();
                }
                self.controls.finish_address();
            }
            Menu => self.controls.show_menu(&self.window),
            OpenFavorite(url) => {
                // A favourite already open in this workspace is reused.
                let open = self
                    .session
                    .workspace_tabs()
                    .find(|t| t.url == url && !t.private)
                    .map(|t| t.id);
                self.apply(match open {
                    Some(tab) => Select(tab),
                    None => OpenSaved(url),
                });
            }
            Go(input) => match core::resolve(&input) {
                Ok(url) => {
                    if let Some(page) = self.live.get_mut(&id) {
                        page.activity.allowed = false;
                    }
                    self.error.clear();
                    self.controls.finish_address();
                    if let Some(frame) = browser.and_then(|b| b.main_frame()) {
                        frame.load_url(Some(&CefString::from(url.as_str())));
                        if let Some(page) = self.live.get(&id) {
                            View::from(&page.view).request_focus();
                        }
                    } else if let Some(tab) = self.session.tabs.iter_mut().find(|t| t.id == id) {
                        tab.url = url;
                        self.show();
                    }
                }
                Err(error) => {
                    self.error = error;
                    self.paint();
                }
            },
            Reload if browser.is_none() => self.show(),
            // Opens the Windows dialog, which disables the window meanwhile.
            Print => {
                if let Some(host) = browser.and_then(|b| b.host()) {
                    host.print();
                }
            }
            Back | Forward | Reload | Stop => {
                if let Some(page) = self.live.get_mut(&id) {
                    page.activity.allowed = false;
                }
                if let Some(b) = browser {
                    match cmd {
                        Back => b.go_back(),
                        Forward => b.go_forward(),
                        Reload => b.reload(),
                        _ => b.stop_load(),
                    }
                }
            }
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
            self.error = "This tab is downloading a file. Close it again to cancel it.".into();
            self.paint();
            return;
        }
        self.closing_source = None;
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
        // Once locked, repeated typing and clicks don't change the UI.
        if matches!(ev, Event::Interaction) && page.activity.interacted && !page.activity.allowed {
            return;
        }
        if invalidates_sleep(&ev) {
            page.activity.allowed = false;
            if id == self.session.active {
                self.resources.confirm = None;
            }
        }
        match ev {
            Event::Interaction => page.activity.interacted = true,
            // Input belonged to the document that has just been replaced.
            Event::Document => page.activity.interacted = false,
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
            Event::Address(url) if core::safe_url(&url) => tab.url = url,
            Event::Loading(loading, back, forward) => {
                if loading {
                    page.notice.clear();
                    if self.session.active == id {
                        self.error.clear();
                    }
                }
                page.loading = loading;
                page.back = back;
                page.forward = forward;
                if !loading {
                    page.restore_position(&tab.url);
                }
                if !loading && page.notice.is_empty() {
                    self.session.record_visit(id);
                }
            }
            Event::Error(error) => page.notice = error,
            Event::Crashed => {
                page.loading = false;
                page.notice = "The page stopped working. Reload to restart it.".into();
            }
            _ => return,
        }
        self.paint();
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
    engine::set_blocking(session.blocking_off, &session.ads_allowed);
    controls.apply_theme(&window, session.theme, session.current_workspace(), false);
    let shell = Shell {
        resources: Manager::new(),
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
        confirm_erase: false,
        retiring: HashSet::new(),
        pending_selection: None,
        shutdown_request: None,
        destroyed: false,
        error: String::new(),
    };
    shell.window.show();
    resources::schedule();
    SHELL.with_borrow_mut(|slot| *slot = Some(shell));
    // Let the native window be shown at its initial display scale before
    // attaching the first browser view and starting its navigation.
    post(Message::Startup);
    #[cfg(feature = "tab-smoke")]
    if crate::is_fixture_url(start) {
        smoke::start();
        wake_check::start();
        downloads_check::start();
        privacy_check::start();
        blocking_check::start();
        private_check::start();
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
        mark_pending(id, &Event::Interaction);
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
