//! Commands, and the state of the panels and pages of the browser.
use super::*;
use crate::{
    controls::{self, Context, Search, Toast},
    core::{Choice, Engine, Field, Key, Limits, Page, Passwords, Section, VaultAct},
    policy::Policy,
};

const SHORT: i64 = 5000;
/// Time to read a longer message or to use its button.
const LONG: i64 = 9000;

/// Commands that act inside the open panel. Any other one closes it first.
fn keeps_panel(command: &Command) -> bool {
    use Command::*;
    matches!(
        command,
        Typed(..)
            | Enter(..)
            | Key(_)
            | NextArea(_)
            | Choose(_)
            | Chosen(..)
            | Tint(_)
            | ShiftWorkspace(..)
            | EraseAll(_)
            | FindStep(_)
            | ToggleAds
            | Zoom(_)
            | CancelDownload(_)
            | ShowDownload(_)
            | ClearDownloads
            | CloseToast(_)
            | MinimizeWindow
            | MaximizeWindow
            | CloseWindow
            | Vault(
                VaultAct::Unlock
                    | VaultAct::UnlockPin
                    | VaultAct::UnlockHello
                    | VaultAct::UseMaster
                    | VaultAct::Confirm
            )
    )
}

wrap_task! {
    struct Filtered { id: Id }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow(|slot| {
                if let Some(shell) = slot && !EXIT.get() {
                    shell.reload_filtered(self.id);
                }
            });
        }
    }
}

impl Shell {
    pub(super) fn status(&self) -> Status<'_> {
        let id = self.session.active;
        let page = self.live.get(&id);
        let (assistants, assistant_active) = self.assistants();
        let zoom = page
            .and_then(|p| p.view.browser())
            .and_then(|b| b.host())
            .map_or(100, |host| core::zoom_percent(host.zoom_level()));
        Status {
            session: &self.session,
            downloads: &self.downloads,
            open: &self.open,
            loading: page.is_some_and(|p| p.loading),
            back: page.is_some_and(|p| p.back),
            forward: page.is_some_and(|p| p.forward),
            zoom,
            blocked: engine::blocked_count(id),
            usage: self.usage(),
            loaded: self.live.len(),
            asleep: self.resources.sleeping.len(),
            last_sleep: self.resources.last.as_deref(),
            request: page
                .and_then(|p| p.request.as_ref())
                .map(|r| (r.origin.as_str(), r.wanted.as_slice())),
            failure: page.and_then(|p| p.failure.as_ref()),
            update: self.updates.shown(),
            assistants,
            assistant_active,
            installed: self.updates.installed(),
            vault: self.desk.as_ref(),
        }
    }

    pub(super) fn shows_usage(&self) -> bool {
        self.open.popup == Some(Popup::Menu)
            || self.open.page == Some(Page::Settings(Section::Memory))
    }

    /// Shows a short message, which replaces the previous one.
    pub(super) fn say(&mut self, text: impl Into<String>) {
        self.message(text.into(), None);
    }

    pub(super) fn message(&mut self, text: String, action: Option<(&'static str, Command)>) {
        self.messages += 1;
        let id = self.messages;
        let time = if action.is_some() || text.len() > 60 {
            LONG
        } else {
            SHORT
        };
        self.open.toast = Some(Toast { id, text, action });
        let payload = std::rc::Rc::new(RefCell::new(Some(Message::Expired(id))));
        post_delayed_task(ThreadId::UI, Some(&mut Dispatch::new(payload)), time);
    }

    pub(super) fn expire(&mut self, message: u64) {
        if self.open.toast.as_ref().is_some_and(|t| t.id == message) {
            self.open.toast = None;
            self.paint();
        }
    }

    pub(super) fn watch_input(&self) {
        controls::watch_input(self.window.window_handle().0.cast());
    }

    /// Leaves the page of the browser and the search in the page.
    pub(super) fn leave_page(&mut self) {
        self.open.page = None;
        self.open.find = None;
    }

    /// Gives the keyboard to the web page, or to the page that covers it.
    pub(super) fn focus_page(&self) {
        if let Some(page) = self.live.get(&self.session.active) {
            let view = View::from(&page.view);
            if view.is_visible() != 0 {
                view.request_focus();
                return;
            }
        }
        self.controls.focus_cover();
    }

    fn host(&self) -> Option<BrowserHost> {
        self.live.get(&self.session.active)?.view.browser()?.host()
    }

    /// Returns true when a panel was open.
    fn close_panel(&mut self) -> bool {
        let closed = self.open.popup.take().is_some();
        if closed {
            self.moving = None;
            // A question that was hidden behind the panel appears now.
            if let Some(request) = self
                .live
                .get_mut(&self.session.active)
                .and_then(|p| p.request.as_mut())
            {
                request.shown = std::time::Instant::now();
            }
        }
        closed
    }

    fn open_panel(&mut self, popup: Popup) {
        let session = &self.session;
        self.open.query.clear();
        self.open.initial = None;
        self.open.chosen = None;
        match popup {
            Popup::Address => self.open.initial = Some(session.active().url.clone()),
            Popup::Palette => self.open.chosen = Some(0),
            Popup::Site if core::origin(&session.active().url).is_none() => return,
            Popup::NewSpace if session.workspaces.len() == core::MAX_WORKSPACES => {
                self.say("You can have up to six workspaces.");
                return;
            }
            Popup::NewSpace => {
                self.open.name = session.default_workspace_name();
                self.open.tint = session.free_tint();
            }
            Popup::EditSpace(id) => {
                let Some(workspace) = session.workspaces.iter().find(|w| w.id == id) else {
                    return;
                };
                self.open.name.clone_from(&workspace.name);
                self.open.tint = workspace.tint();
            }
            Popup::Erase => self.open.erase_all = true,
            Popup::Import => self.open.sources = crate::import::sources(),
            Popup::Passwords | Popup::Confirm => {
                let Some(desk) = &mut self.desk else { return };
                desk.trouble = None;
            }
            _ => {}
        }
        self.open.popup = Some(popup);
    }

    /// Address field ready for a new destination.
    fn ask_address(&mut self) {
        self.open_panel(Popup::Address);
        self.open.initial = Some(String::new());
    }

    pub(super) fn apply(&mut self, cmd: Command) {
        // These happen all the time and change nothing else.
        match cmd {
            Command::Wheel(x, y, distance) => return self.controls.wheel(x, y, distance),
            Command::Pressed(x, y) => return self.pressed(x, y),
            Command::Middle(x, y, down) => return self.middle(x, y, down),
            Command::KeepKeyboard => return self.controls.keep_keyboard(),
            Command::Focused => return self.controls.follow_focus(&self.window),
            _ => {}
        }
        let before = self.open.popup;
        let closed = !keeps_panel(&cmd) && {
            let moving = self.moving;
            let closed = self.close_panel();
            if matches!(cmd, Command::CreateWorkspace) {
                self.moving = moving;
            }
            closed
        };
        if closed {
            self.to_page.set(true);
        }
        self.run(cmd, before);
        self.paint();
    }

    /// A click beside the address field closes it. The click itself has gone to
    /// what is under the pointer, which acts when the button goes up.
    fn pressed(&mut self, x: i32, y: i32) {
        if self.open.popup != Some(Popup::Address) || self.controls.in_panel(x, y) {
            return;
        }
        // The click may have chosen another field to type in.
        let elsewhere = self.controls.typing_elsewhere(&self.window);
        self.close_panel();
        self.to_page.set(!elsewhere);
        self.paint();
    }

    /// Closes a tab when the middle button goes down and up on it.
    fn middle(&mut self, x: i32, y: i32, down: bool) {
        let tab = self.controls.tab_at(&self.session, x, y);
        if down {
            self.middle = tab;
        } else if let Some(tab) = self.middle.take().filter(|&id| tab == Some(id)) {
            self.apply(Command::CloseTab(tab));
        }
    }

    fn run(&mut self, cmd: Command, before: Option<Popup>) {
        use Command::*;
        let id = self.session.active;
        let browser = self.live.get(&id).and_then(|page| page.view.browser());
        match cmd {
            MinimizeWindow => self.window.minimize(),
            MaximizeWindow => {
                if self.window.is_maximized() != 0 {
                    self.window.restore();
                } else {
                    self.window.maximize();
                }
            }
            CloseWindow => self.window.close(),

            Dismiss | Wheel(..) | Pressed(..) | Middle(..) | KeepKeyboard | Focused => {}
            Show(popup) => {
                if before != Some(popup) || popup == Popup::Address {
                    self.open_panel(popup);
                }
            }
            OpenPage(page) => {
                let settings = |page| matches!(page, Some(Page::Settings(_)));
                if self.open.page == Some(page) {
                    return;
                }
                if !(settings(self.open.page) && settings(Some(page))) {
                    self.open.filter.clear();
                    self.open.older = 0;
                }
                self.close_find();
                self.open.page = Some(page);
                if page == Page::Passwords {
                    self.passwords_opened();
                    self.to_page.set(true);
                }
            }
            ClosePage => {
                self.leave_page();
                self.to_page.set(true);
            }
            ShowOlder => self.open.older += 1,
            CloseToast(message) => {
                if self.open.toast.as_ref().is_some_and(|t| t.id == message) {
                    self.open.toast = None;
                }
            }
            Typed(field, text) => self.typed(field, text),
            Enter(field, shift) => self.enter(field, shift),
            Key(key) => self.key(key),
            // An open panel keeps the keyboard.
            NextArea(_) if self.open.popup.is_some() => {}
            NextArea(forward) => {
                if !self.controls.next_area(&self.window, forward) {
                    self.focus_page();
                }
            }
            Choose(choice) => {
                let desk = self.desk.as_ref();
                self.controls
                    .choose(&self.window, &self.session, desk, choice);
            }
            Chosen(choice, index) => self.chosen(choice, index),
            Context(x, y) => self.context(x, y),

            Find => {
                let covered = Controls::covered(&self.status());
                if browser.is_some() && !covered {
                    // Opening it again selects the text for a new search.
                    let text = self.open.find.take().map_or_else(String::new, |f| f.text);
                    self.paint();
                    self.open.find = Some(Search {
                        text: text.clone(),
                        ..Default::default()
                    });
                    self.search(text);
                }
            }
            FindStep(forward) => {
                if let (Some(search), Some(host)) = (&self.open.find, self.host())
                    && !search.text.is_empty()
                {
                    let text = CefString::from(search.text.as_str());
                    host.find(Some(&text), i32::from(forward), 0, 1);
                }
            }
            CloseFind => {
                self.close_find();
                self.to_page.set(true);
            }
            Zoom(step) => {
                if let Some(host) = self.host() {
                    let percent = step.apply(core::zoom_percent(host.zoom_level()));
                    host.set_zoom_level(core::zoom_level(percent));
                    if before != Some(Popup::Menu) {
                        let reset = (percent != 100).then_some(("Reset", Zoom(core::Zoom::Reset)));
                        self.message(format!("Zoom {percent}%"), reset);
                    }
                }
            }

            NewPrivate => {
                self.session.new_private_tab(String::new());
                self.show();
                self.ask_address();
            }
            New => {
                self.session.new_tab(self.start.clone());
                self.show();
                self.ask_address();
            }
            Select(key) => {
                if self.session.select(key) {
                    self.show();
                }
            }
            Next | Previous => {
                self.session.cycle(if matches!(cmd, Next) { 1 } else { -1 });
                self.show();
            }
            Reopen => {
                self.open.toast = None;
                if self.session.reopen().is_some() {
                    self.show();
                }
            }
            ReopenClosed(tab) => {
                if self.session.reopen_closed(tab).is_some() {
                    self.show();
                }
            }
            Close if self.open.page.is_some() => self.run(ClosePage, before),
            Close => self.close_tab(id),
            CloseTab(tab) => self.close_tab(tab),
            Active(act) => self.tab_act(id, act),
            Tab(tab, act) => self.tab_act(tab, act),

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
            CreateWorkspace => self.create_workspace(),
            // The name and the color already apply.
            EditWorkspace => {}
            Tint(tint) => {
                self.open.tint = tint;
                if let Some(Popup::EditSpace(id)) = self.open.popup
                    && let Some(w) = self.session.workspaces.iter_mut().find(|w| w.id == id)
                {
                    w.color = Some(tint as u8);
                }
            }
            ShiftWorkspace(workspace, step) => self.session.reorder_workspace(workspace, step),
            DeleteWorkspace(workspace) => {
                let name = self.session.workspace_name(workspace).to_owned();
                if let Some(target) = self.session.delete_workspace(workspace) {
                    let target = self.session.workspace_name(target).to_owned();
                    self.say(format!("{name} deleted. Its tabs are now in {target}."));
                }
            }

            SetTheme(theme) => self.session.theme = theme,
            ToggleTheme => self.session.theme = self.session.theme.toggled(),
            ToggleSidebar => self.session.compact = !self.session.compact,
            DeleteFavorite(url) => self.session.delete_favorite(&url),
            Import(index) => self.import(index),
            ToggleTile(url) => self.session.toggle_tile(&url),
            DeleteVisit(url) => self.session.history.retain(|page| page.url != url),
            DeleteClosed(tab) => self.session.forget_closed(tab),

            CancelDownload(item) => engine::cancel_download(item),
            ShowDownload(item) => {
                let shown = self
                    .downloads
                    .get(item)
                    .is_some_and(|d| crate::storage::show_in_folder(&d.path));
                if !shown {
                    self.say("This file was moved or deleted.");
                }
            }
            ClearDownloads => self.downloads.clear_finished(),
            DiscardDownloads => {
                self.discard_downloads = true;
                self.window.close();
            }

            Permission(answer) => self.answer_permission(answer),
            ResetSite => self.reset_site(),
            ForgetSite(origin) => self.forget_site(&origin),
            // Remembering the site would leave a trace of the private visit.
            ToggleAds if self.session.active().private => {
                self.say("Open this site in a normal tab to allow its ads.");
            }
            ToggleAds => {
                let url = self.session.active().url.clone();
                if self.session.toggle_ads(&url) {
                    self.blocking_changed();
                }
            }
            BlockAdsAgain(origin) => {
                self.session.ads_allowed.retain(|site| *site != origin);
                self.blocking_changed();
            }
            ToggleModule(module) => self.toggle_module(module),
            AddPasswords => self.add_passwords(),
            RemovePasswords => self.remove_passwords(),
            Vault(act) => self.vault_act(act),
            ToggleSleep => self.session.sleep_off = !self.session.sleep_off,
            ToggleUpdates => self.session.updates_off = !self.session.updates_off,
            CopySetup(setup) => self.copy_setup(setup),
            NewAssistantKey => self.new_assistant_key(),
            StopAssistant => self.stop_assistant(),
            EraseAssistant => self.erase_assistant(),
            CheckUpdates(download) => self.check_updates(download),
            RestartToUpdate => {
                self.updates.restart = true;
                self.window.close();
            }
            EraseAll(all) => self.open.erase_all = all,
            Erase if self.open.erase_all => self.erase_data(),
            Erase => self.erase_history(),

            OpenSaved(url) => {
                if core::safe_url(&url) {
                    self.session.new_tab(url);
                    self.show();
                }
            }
            OpenFavorite(url) if self.session.open_tile(&url) => self.show(),
            OpenFavorite(url) => {
                // A favourite already open in this workspace is reused.
                let open = self
                    .session
                    .workspace_tabs()
                    .find(|t| t.url == url && !t.private)
                    .map(|t| t.id);
                match open {
                    Some(tab) => self.run(Select(tab), before),
                    None => self.run(OpenSaved(url), before),
                }
            }
            OpenLicences => {
                let shown = std::env::current_exe().is_ok_and(|exe| {
                    crate::storage::show_in_folder(&exe.with_file_name("COEUR_BROWSER_LICENSE.txt"))
                });
                if !shown {
                    self.say("The licence file is missing from the program folder.");
                }
            }
            Go(input) => match core::resolve(&input, &self.session.engine) {
                Ok(url) => {
                    self.leave_page();
                    if let Some(frame) = browser.and_then(|b| b.main_frame()) {
                        frame.load_url(Some(&CefString::from(url.as_str())));
                        self.to_page.set(true);
                    } else if let Some(tab) = self.session.tabs.iter_mut().find(|t| t.id == id) {
                        tab.url = url;
                        self.show();
                    }
                }
                Err(error) => self.say(error),
            },
            Back if self.open.page.is_some() => self.run(ClosePage, before),
            Reload if browser.is_none() => self.show(),
            // Opens the Windows dialog, which disables the window meanwhile.
            Print => {
                if let Some(host) = browser.and_then(|b| b.host()) {
                    host.print();
                }
            }
            Back | Forward | Reload | Stop => {
                self.open.page = None;
                let crashed = self.live.get(&id).is_some_and(|page| {
                    page.failure
                        .as_ref()
                        .is_some_and(|f| f.kind == FailureKind::Crashed)
                });
                if let Some(b) = browser {
                    match cmd {
                        Back => b.go_back(),
                        Forward => b.go_forward(),
                        // The page answers itself unless it has crashed, and
                        // may first ask to confirm.
                        Reload if !crashed => b.reload(),
                        Reload => self.reload_page(id),
                        _ => b.stop_load(),
                    }
                }
            }
        }
    }

    /// Applies to the current page at once.
    pub(super) fn blocking_changed(&mut self) {
        engine::set_blocking(self.session.blocking_off, &self.session.ads_allowed);
        self.reload_filtered(self.session.active);
    }

    /// Loads a page again once the rules it needs are there.
    fn reload_filtered(&self, id: Id) {
        if !engine::rules_ready() {
            post_delayed_task(ThreadId::UI, Some(&mut Filtered::new(id)), 20);
        } else if let Some(browser) = self.live.get(&id).and_then(|page| page.view.browser()) {
            browser.reload();
        }
    }

    fn tab_act(&mut self, id: Id, act: TabAct) {
        match act {
            TabAct::Pin => self.session.toggle_pin(id),
            TabAct::Favourite => self.session.toggle_favorite(id),
            TabAct::Up => self.session.reorder_tab(id, -1),
            TabAct::Down => self.session.reorder_tab(id, 1),
            TabAct::To(workspace) => {
                self.session.move_tab(id, workspace);
                let name = self.session.workspace_name(workspace).to_owned();
                self.say(format!("Tab moved to {name}"));
            }
            TabAct::ToNew => {
                self.open_panel(Popup::NewSpace);
                self.moving = Some(id);
            }
            TabAct::Sleep => self.request_sleep(id),
            TabAct::KeepAwake => {
                if let Some(tab) = self.session.tabs.iter_mut().find(|t| t.id == id) {
                    tab.protected = !tab.protected;
                }
            }
            TabAct::Close => self.close_tab(id),
        }
    }

    fn import(&mut self, index: usize) {
        let Some(source) = self.open.sources.get(index) else {
            return;
        };
        let browser = source.browser;
        let Some(found) = source.read() else {
            self.say(format!("The favourites of {browser} could not be read."));
            return;
        };
        let total = found.len();
        let (added, left) = self.session.import_favorites(found);
        let text = match (added, left, total) {
            (_, _, 0) => format!("{browser} has no favourites to import."),
            (0, 0, _) => format!("The favourites of {browser} are already here."),
            (_, 0, _) => format!("Favourites imported from {browser}: {added}."),
            _ => format!(
                "Favourites imported from {browser}: {added}. Coeur is full, {left} were left out."
            ),
        };
        let show = self.open.page != Some(Page::Favourites) && added > 0;
        self.message(
            text,
            show.then_some(("Show", Command::OpenPage(Page::Favourites))),
        );
        if added > 0 && !self.save_now() {
            self.say("The favourites were imported but could not be saved yet. They will be when you quit.");
        }
    }

    fn create_workspace(&mut self) {
        let name = std::mem::take(&mut self.open.name);
        let Some(workspace) = self.session.add_workspace(&name, self.open.tint) else {
            self.say("You can have up to six workspaces.");
            return;
        };
        if let Some(tab) = self.moving.take() {
            self.session.move_tab(tab, workspace);
        } else if self.session.open_workspace(workspace, &self.start) {
            self.show();
            self.ask_address();
        }
    }

    fn context(&mut self, x: i32, y: i32) {
        let keyboard = x == controls::KEYBOARD;
        let target = if keyboard {
            Some(Context::Tab(self.session.active))
        } else {
            self.controls.context_at(&self.session, x, y)
        };
        match target {
            Some(Context::Tab(tab)) => {
                let sleeping = !self.live.contains_key(&tab);
                let point = (!keyboard).then_some((x, y));
                self.controls
                    .tab_menu(&self.window, &self.session, tab, sleeping, point);
            }
            Some(Context::Workspace(workspace)) => {
                self.open_panel(Popup::EditSpace(workspace));
            }
            None => {}
        }
    }

    fn search(&mut self, text: String) {
        let Some(search) = &mut self.open.find else {
            return;
        };
        search.text = text;
        (search.count, search.active, search.started) = (0, 0, false);
        let text = CefString::from(search.text.as_str());
        let empty = search.text.is_empty();
        if let Some(host) = self.host() {
            if empty {
                host.stop_finding(1);
            } else {
                host.find(Some(&text), 1, 0, 0);
            }
        }
    }

    pub(super) fn close_find(&mut self) {
        if self.open.find.take().is_some()
            && let Some(host) = self.host()
        {
            host.stop_finding(1);
        }
    }

    fn typed(&mut self, field: Field, text: String) {
        match field {
            Field::Address | Field::Palette => {
                self.open.initial = None;
                self.open.chosen =
                    (field == Field::Palette || !text.trim().is_empty()).then_some(0);
                self.open.query = text;
            }
            Field::Find => self.search(text),
            Field::SpaceName => {
                if let Some(Popup::EditSpace(id)) = self.open.popup {
                    self.session.rename_workspace(id, &text);
                }
                self.open.name = text;
            }
            Field::Favourites | Field::History => {
                self.open.filter = text;
                self.open.older = 0;
            }
            Field::SearchUrl => self.session.engine.set_template(&text),
            Field::Vault(field) => self.vault_typed(field, text),
        }
    }

    fn enter(&mut self, field: Field, shift: bool) {
        let command = match field {
            Field::Address | Field::Palette => {
                let found = controls::found(&self.session, &self.open);
                let chosen = self.open.chosen.and_then(|i| found.into_iter().nth(i));
                match (chosen, field, &self.open.initial) {
                    (Some(command), ..) => command,
                    // The address was not edited: load it again.
                    (None, Field::Address, Some(url)) if !url.is_empty() => {
                        Command::Go(url.clone())
                    }
                    (None, Field::Palette, _) if !self.open.query.trim().is_empty() => {
                        match core::resolve(&self.open.query, &self.session.engine) {
                            Ok(url) => Command::OpenSaved(url),
                            Err(_) => return,
                        }
                    }
                    _ => return,
                }
            }
            Field::Find => Command::FindStep(!shift),
            Field::SpaceName => match self.open.popup {
                Some(Popup::NewSpace) => Command::CreateWorkspace,
                _ => Command::EditWorkspace,
            },
            Field::Favourites | Field::History | Field::SearchUrl => return,
            Field::Vault(field) => match self.vault_enter(field) {
                Some(command) => command,
                None => return,
            },
        };
        self.apply(command);
    }

    fn key(&mut self, key: Key) {
        let list = matches!(self.open.popup, Some(Popup::Address | Popup::Palette));
        match key {
            Key::Escape => {
                let command = if self.open.popup.is_some() {
                    Command::Dismiss
                } else if self.open.find.is_some() {
                    Command::CloseFind
                } else {
                    Command::ClosePage
                };
                self.apply(command);
            }
            Key::Up | Key::Down if list => {
                let count = controls::found(&self.session, &self.open).len();
                if count > 0 {
                    let last = count - 1;
                    self.open.chosen = Some(match (self.open.chosen, key) {
                        (None, Key::Down) => 0,
                        (None, _) | (Some(0), Key::Up) => last,
                        (Some(index), Key::Down) => (index + 1) % count,
                        (Some(index), _) => index.min(count) - 1,
                    });
                    // The field keeps the focus, so nothing else says it.
                    if let Some(name) = controls::choice(&self.session, &self.open) {
                        controls::tell(&self.window, &name);
                    }
                }
            }
            Key::Up => self.controls.step_focus(-1),
            Key::Down => self.controls.step_focus(1),
        }
    }

    fn chosen(&mut self, choice: Choice, index: usize) {
        let limits = &mut self.session.limits;
        let pick = |values: [u32; 4], current: u32| values.get(index).copied().unwrap_or(current);
        match choice {
            Choice::Search => {
                if self.session.engine.index() != index {
                    self.session.engine = Engine::from_index(index);
                }
                return;
            }
            Choice::Permission(permission) => {
                let allow = [None, Some(true), Some(false)].get(index).copied();
                self.set_permission(permission, allow.flatten());
                return;
            }
            Choice::Idle => limits.idle_minutes = pick(Limits::IDLE, limits.idle_minutes),
            Choice::Memory => limits.memory_gb = pick(Limits::MEMORY, limits.memory_gb),
            Choice::Loaded => limits.loaded = pick(Limits::LOADED, limits.loaded),
            Choice::Shelf => {
                if let Some(desk) = &mut self.desk
                    && let Some((_, only)) = desk.shelves().into_iter().nth(index)
                {
                    desk.only = only;
                    self.open.older = 0;
                }
                return;
            }
            Choice::Folder => return self.move_item(index),
            Choice::Lock => {
                let minutes = &mut self.session.passwords.lock_minutes;
                *minutes = pick(Passwords::LOCKS, *minutes);
                return;
            }
        }
        self.resources.policy = Policy::new(&self.session.limits);
    }
}
