//! Settings: a list of sections and the rows of the selected one.
use super::*;
use crate::core::{Added, Choice, Engine, Module, Passwords, now, valid_search};
use crate::{assistant::Setup, policy::Limits};

const NAV: i32 = 180;
const GAP: i32 = 56;

enum Control {
    None,
    Button(&'static str, Kind, Command),
    Switch(bool, Command),
    Select(String, Command),
    /// A button, when there is something to open, before a switch.
    Module(Option<(&'static str, Command)>, bool, Command),
}

struct Rows<'a, 'b> {
    scene: &'a mut Scene<'b>,
    x: i32,
    y: i32,
    w: i32,
}

impl Rows<'_, '_> {
    fn title(&mut self, text: &str) {
        let look = self.scene.look;
        self.scene.text(
            area(self.x, self.y, self.w, 22),
            text,
            Font::Heading,
            look.ink,
        );
        self.y += 32;
    }

    fn note(&mut self, text: &str) {
        let muted = self.scene.look.muted;
        self.y += self
            .scene
            .paragraph((self.x, self.y, self.w), 20, text, Font::Small, muted);
    }

    fn row(&mut self, title: &str, detail: &str, control: Control) {
        let look = self.scene.look;
        let used = match &control {
            Control::None => 0,
            Control::Button(label, kind, _) => self.scene.button_width(label, *kind) + 20,
            Control::Switch(..) => 38 + 20,
            Control::Select(value, _) => self.scene.width(Font::Body, value) + 44 + 20,
            Control::Module(button, ..) => {
                let button = button.as_ref().map_or(0, |(label, _)| {
                    self.scene.button_width(label, Kind::Quiet) + 12
                });
                button + 38 + 20
            }
        };
        let width = self.w - used;
        let lines = self.scene.wrap(Font::Small, detail, width).len() as i32;
        let text = 20 + if lines > 0 { 2 + lines * 18 } else { 0 };
        let height = (text + 20).max(60);
        self.scene.rule(self.x, self.y, self.w);
        let top = self.y + (height - text) / 2;
        self.scene
            .text(area(self.x, top, width, 20), title, Font::Body, look.ink);
        self.scene.paragraph(
            (self.x, top + 22, width),
            18,
            detail,
            Font::Small,
            look.muted,
        );
        let right = self.x + self.w;
        match control {
            Control::None => {}
            Control::Button(label, kind, command) => {
                let place = (right - used + 20, self.y + (height - 34) / 2, 34);
                self.scene.button(place, label, kind, None, command);
                if let Some(Item::Press(_, press)) = self.scene.items.last_mut() {
                    press.name = format!("{label}, {title}");
                }
            }
            Control::Switch(on, command) => {
                self.scene
                    .switch(right - 38, self.y + (height - 22) / 2, on, title, command);
            }
            Control::Module(button, on, command) => {
                if let Some((label, command)) = button {
                    let place = (right - used + 20, self.y + (height - 34) / 2, 34);
                    self.scene.button(place, label, Kind::Quiet, None, command);
                    if let Some(Item::Press(_, press)) = self.scene.items.last_mut() {
                        press.name = format!("{label}, {title}");
                    }
                }
                self.scene
                    .switch(right - 38, self.y + (height - 22) / 2, on, title, command);
            }
            Control::Select(value, command) => {
                self.scene
                    .select(right, self.y + (height - 32) / 2, title, &value, command);
            }
        }
        self.y += height;
    }

    fn space(&mut self) {
        self.y += 34;
    }
}

/// Text of a limit, where zero turns it off.
pub(in super::super) fn limit_name(choice: Choice, value: u32) -> String {
    match (choice, value) {
        (Choice::Idle, 0) => "Never".to_owned(),
        (Choice::Lock, 0) => "When Coeur closes".to_owned(),
        (_, 0) => "No limit".to_owned(),
        (Choice::Idle | Choice::Lock, 60) => "1 hour".to_owned(),
        (Choice::Idle | Choice::Lock, minutes) => format!("{minutes} minutes"),
        (Choice::Memory, size) => format!("{size} GB"),
        (_, count) => format!("{count} tabs"),
    }
}

/// Entries of the list opened by a setting, and the current one.
pub(in super::super) fn choices(
    session: &Session,
    desk: Option<&Desk>,
    choice: Choice,
) -> (Vec<String>, usize) {
    let limits = &session.limits;
    let list = |values: &[u32], current: u32| {
        (
            values.iter().map(|v| limit_name(choice, *v)).collect(),
            values
                .iter()
                .position(|v| *v == current)
                .unwrap_or(usize::MAX),
        )
    };
    let nothing = (Vec::new(), usize::MAX);
    match choice {
        Choice::Shelf => desk.map_or(nothing, |desk| {
            let (names, shelves): (Vec<_>, Vec<_>) = desk.shelves().into_iter().unzip();
            let current = shelves.iter().position(|only| *only == desk.only);
            (names, current.unwrap_or(usize::MAX))
        }),
        Choice::Folder => desk.map_or(nothing, |desk| {
            let (ids, names): (Vec<_>, Vec<_>) = desk.folders().into_iter().unzip();
            let entry = match (&desk.view, desk.vault()) {
                (crate::vault::View::Item(id), Some(vault)) => vault.entry(id),
                _ => None,
            };
            let current = entry.and_then(|entry| ids.iter().position(|id| *id == entry.folder));
            (names, current.unwrap_or(0))
        }),
        Choice::Search => (
            Engine::NAMES.map(str::to_owned).to_vec(),
            session.engine.index(),
        ),
        Choice::Idle => list(&Limits::IDLE, limits.idle_minutes),
        Choice::Memory => list(&Limits::MEMORY, limits.memory_gb),
        Choice::Loaded => list(&Limits::LOADED, limits.loaded),
        Choice::Lock => list(&Passwords::LOCKS, session.passwords.lock_minutes),
        Choice::Permission(permission) => {
            let answer = crate::core::origin(&session.active().url)
                .and_then(|origin| session.permission(&origin, permission));
            (
                [None, Some(true), Some(false)]
                    .map(|a| super::panels::answer_name(a).to_owned())
                    .to_vec(),
                match answer {
                    None => 0,
                    Some(true) => 1,
                    Some(false) => 2,
                },
            )
        }
    }
}

pub(in super::super) fn settings(
    status: &Status,
    section: Section,
    w: i32,
    look: Look,
    measure: Measure,
) -> Sheet {
    let mut scene = Scene::new(look, measure);
    let content = 620.min(w - 80 - NAV - GAP);
    let left = (w - NAV - GAP - content) / 2;
    scene.text(
        area(left + 10, 48, NAV - 10, 30),
        "Settings",
        Font::Title,
        look.ink,
    );
    let mut y = 94;
    for entry in Section::ALL {
        let selected = entry == section.parent();
        let line = Line {
            title: entry.name().to_owned(),
            font: if selected { Font::Strong } else { Font::Body },
            hot: selected,
            ..Line::default()
        };
        scene.line(
            area(left, y, NAV, 34),
            line,
            Command::OpenPage(Page::Settings(entry)),
        );
        if selected && let Some(Item::Press(_, press)) = scene.items.last_mut() {
            press.name.push_str(", selected");
        }
        y += 36;
    }
    let mut rows = Rows {
        scene: &mut scene,
        x: left + NAV + GAP,
        y: 53,
        w: content,
    };
    if section.parent() != section {
        let look = rows.scene.look;
        let back = area(rows.x - 10, rows.y - 7, 36, 36);
        rows.scene.icon_button(
            back,
            (Icon::Back, 17.0),
            look.ink,
            "Back to the modules",
            Command::OpenPage(Page::Settings(Section::Modules)),
        );
        rows.scene.text(
            area(rows.x + 34, rows.y, rows.w - 34, 22),
            section.name(),
            Font::Dialog,
            look.ink,
        );
        rows.y += 44;
    }
    match section {
        Section::General => general(&mut rows, status),
        Section::Appearance => appearance(&mut rows, status),
        Section::Privacy => privacy(&mut rows, status),
        Section::Memory => memory(&mut rows, status),
        Section::Modules => modules(&mut rows, status),
        Section::Shortcuts => shortcuts(&mut rows, status),
        Section::Ads => ads(&mut rows, status),
        Section::Assistants => assistants(&mut rows, status),
        Section::Passwords => passwords(&mut rows, status),
    }
    let bottom = rows.y.max(y);
    Sheet {
        w,
        h: bottom + 48,
        items: scene.items,
    }
}

fn general(rows: &mut Rows, status: &Status) {
    let engine = &status.session.engine;
    updates(rows, status);
    rows.space();
    rows.title("Search");
    rows.row(
        "Search engine",
        "Receives what you type in the address bar when it is not an address.",
        Control::Select(
            Engine::NAMES[engine.index()].to_owned(),
            Command::Choose(Choice::Search),
        ),
    );
    if let Engine::Custom(template) = engine {
        let look = rows.scene.look;
        rows.scene.entry(
            area(rows.x, rows.y, rows.w, 38),
            None,
            Entry {
                field: Field::SearchUrl,
                hint: "Custom search address".into(),
                text: template.clone(),
                select: false,
                fill: look.field,
                large: false,
                hidden: false,
                fresh: 0,
            },
        );
        rows.y += 44;
        let (text, color) = if valid_search(template) {
            (
                "Use an HTTPS address. {query} is replaced by your search.",
                look.muted,
            )
        } else {
            (
                "Not usable yet. Enter an HTTPS address with {query} after the question mark, such as https://search.example/?q={query}",
                look.bad,
            )
        };
        rows.y += rows
            .scene
            .paragraph((rows.x, rows.y, rows.w), 18, text, Font::Small, color);
        rows.y += 14;
    }
    rows.space();
    rows.title("Favourites");
    rows.row(
        "Import from another browser",
        "Chrome, Edge, Brave, Vivaldi, Opera, Firefox and Zen.",
        Control::Button("Import…", Kind::Plain, Command::Show(Popup::Import)),
    );
    rows.space();
    rows.title("Downloads");
    rows.row(
        "Save location",
        "Windows asks for a name and a folder before each file. Coeur never opens a file itself.",
        Control::None,
    );
    rows.space();
    rows.title("About");
    rows.y += 6;
    let dark = rows.scene.look.dark;
    let (width, height) = art::LOGO;
    rows.scene
        .art(area(rows.x, rows.y, width, height), Art::Logo(dark));
    rows.y += height + 14;
    rows.row(
        concat!("Coeur Browser ", env!("CARGO_PKG_VERSION")),
        "Chromium 158. Free software under GPL 3.0.",
        Control::Button("Licences", Kind::Plain, Command::OpenLicences),
    );
}

fn updates(rows: &mut Rows, status: &Status) {
    let session = status.session;
    let automatic = !session.updates_off;
    rows.title("Updates");
    rows.row(
        "Update automatically",
        if status.installed {
            "Once a day, Coeur asks GitHub for a new version, downloads it, and installs it when you quit."
        } else {
            "Once a day, Coeur asks GitHub for a new version. This copy was not installed with install.cmd, so it cannot replace itself."
        },
        Control::Switch(automatic, Command::ToggleUpdates),
    );
    let releases = || {
        let page = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
        Control::Button(
            "See releases",
            Kind::Plain,
            Command::OpenSaved(page.to_owned()),
        )
    };
    let check = |label| Control::Button(label, Kind::Plain, Command::CheckUpdates(automatic));
    let retry = Control::Button("Try again", Kind::Plain, Command::CheckUpdates(true));
    let (title, detail, control) = match status.update {
        Update::None => {
            let detail = match (Moment::local(session.updates_checked), Moment::local(now())) {
                (Some(checked), Some(today)) => {
                    let day = checked.heading(&today);
                    format!("Last checked: {day}, {}.", checked.time())
                }
                _ => "Not checked yet.".to_owned(),
            };
            ("No newer version known".to_owned(), detail, check("Check now"))
        }
        Update::Checking => ("Checking…".to_owned(), String::new(), Control::None),
        Update::Available(version) if status.installed => (
            format!("Coeur {version} is available"),
            "Around 200 MB to download.".to_owned(),
            Control::Button("Download", Kind::Main, Command::CheckUpdates(true)),
        ),
        Update::Available(version) => (
            format!("Coeur {version} is available"),
            "Download it from GitHub, then run install.cmd.".to_owned(),
            releases(),
        ),
        Update::Downloading(version, percent) => (
            format!("Downloading Coeur {version}"),
            format!("{percent}%. You can keep browsing."),
            Control::None,
        ),
        Update::Ready(version) => (
            format!("Coeur {version} is ready"),
            if automatic {
                "It installs when you quit. To have it now, restart: your tabs come back after a few seconds."
            } else {
                "Restart to install it. Your tabs come back after a few seconds."
            }
            .to_owned(),
            Control::Button("Restart now", Kind::Main, Command::RestartToUpdate),
        ),
        Update::CheckFailed => (
            "Could not look for a new version".to_owned(),
            "GitHub did not answer as expected. Check your connection.".to_owned(),
            check("Try again"),
        ),
        Update::DownloadFailed(version) => (
            format!("Coeur {version} could not be downloaded"),
            "Check your connection and the free disk space.".to_owned(),
            retry,
        ),
        Update::InstallFailed(version) => (
            format!("Coeur {version} could not be installed"),
            "The present version still works. Download the new one from GitHub, then run install.cmd."
                .to_owned(),
            releases(),
        ),
    };
    rows.row(&title, &detail, control);
}

fn appearance(rows: &mut Rows, status: &Status) {
    let session = status.session;
    let look = rows.scene.look;
    rows.title("Theme");
    rows.y += 4;
    let width = (rows.w - 16) / 2;
    for (index, (theme, name)) in [(Theme::Dark, "Dark"), (Theme::Light, "Light")]
        .into_iter()
        .enumerate()
    {
        let x = rows.x + index as i32 * (width + 16);
        let selected = theme == session.theme;
        let (ground, _) = swatch(theme, session.tint());
        let (first, second, page) = match theme {
            Theme::Dark => (0x33ffffff, 0x17ffffff, 0xff1c1b21),
            Theme::Light => (0xffffffff, 0x80ffffff, 0xffffffff),
        };
        let (w, h) = (width as f32, 150.0);
        // The image extends four pixels around the card for the selection.
        let mut blocks: Vec<art::Block> = if selected {
            vec![
                ((0.0, 0.0), (w + 8.0, h + 8.0), 16.0, look.dot),
                ((2.0, 2.0), (w + 4.0, h + 4.0), 14.0, look.ground),
            ]
        } else {
            vec![((3.0, 3.0), (w + 2.0, h + 2.0), 13.0, look.line)]
        };
        blocks.push(((4.0, 4.0), (w, h), 12.0, ground));
        for (line, color) in [first, second, second].into_iter().enumerate() {
            blocks.push(((16.0, 28.0 + line as f32 * 19.0), (56.0, 12.0), 4.0, color));
        }
        blocks.push(((82.0, 14.0), (w - 88.0, h - 20.0), 6.0, page));
        rows.scene
            .art(area(x - 4, rows.y - 4, width + 8, 158), Art::Blocks(blocks));
        rows.scene.text(
            area(x, rows.y + 160, width, 20),
            name,
            Font::Medium,
            look.ink,
        );
        let state = if selected { ", selected" } else { "" };
        rows.scene.press(
            area(x, rows.y, width, 180),
            12.0,
            format!("{name} theme{state}"),
            Command::SetTheme(theme),
        );
    }
    rows.y += 194;
    rows.note("Changes Coeur only. Sites keep their own colours.");
    rows.space();
    rows.title("Sidebar");
    rows.row(
        "Show the sidebar",
        "Ctrl+Shift+B hides it or brings it back.",
        Control::Switch(!session.compact, Command::ToggleSidebar),
    );
    rows.space();
    rows.title("Workspaces");
    for workspace in &session.workspaces {
        let count = session
            .tabs
            .iter()
            .filter(|t| t.listed() && t.workspace == workspace.id)
            .count();
        let y = rows.y;
        rows.scene.rule(rows.x, y, rows.w);
        let (_, dot) = swatch(session.theme, workspace.tint());
        rows.scene
            .art(area(rows.x, y + 20, 12, 12), Art::Discs(vec![(6.0, dot)]));
        let button = rows.scene.button_width("Edit", Kind::Quiet);
        let room = rows.w - 24 - button - 100;
        let name = rows
            .scene
            .width(Font::Body, &workspace.name)
            .clamp(1, room.max(1));
        rows.scene.text(
            area(rows.x + 24, y, name, 52),
            workspace.name.as_str(),
            Font::Body,
            look.ink,
        );
        let text = if count == 1 {
            "1 tab".to_owned()
        } else {
            format!("{count} tabs")
        };
        rows.scene.text(
            area(rows.x + 24 + name + 12, y, 80, 52),
            text,
            Font::Small,
            look.muted,
        );
        rows.scene.button(
            (rows.x + rows.w - button, y + 9, 34),
            "Edit",
            Kind::Quiet,
            None,
            Command::Show(Popup::EditSpace(workspace.id)),
        );
        if let Some(Item::Press(_, press)) = rows.scene.items.last_mut() {
            press.name = format!("Edit {}", workspace.name);
        }
        rows.y += 52;
    }
}

fn modules(rows: &mut Rows, status: &Status) {
    let session = status.session;
    rows.title("Modules");
    rows.y -= 6;
    rows.note(
        "Parts of Coeur that you can do without. A module that is off does nothing and uses no memory. Its settings and data stay for the next time.",
    );
    rows.y += 10;
    let settings = |module: Module, on: bool| {
        on.then(|| {
            (
                "Settings",
                Command::OpenPage(Page::Settings(module.section())),
            )
        })
    };
    let mut line = |module: Module, detail: &str, on: bool| {
        rows.row(
            module.name(),
            detail,
            Control::Module(settings(module, on), on, Command::ToggleModule(module)),
        );
    };
    line(
        Module::Ads,
        "Blocks ads and trackers with EasyList and EasyPrivacy. Uses about 5 MB of memory.",
        !session.blocking_off,
    );
    line(
        Module::Assistants,
        "Lets Claude, ChatGPT and others open pages without a window, in a profile of their own. Uses memory only while an assistant works.",
        status.assistants,
    );
    let detail = "Fills in your passwords and saves new ones, with a Bitwarden account. Uses a few MB of memory, only while it is unlocked.";
    let added = session.passwords.added;
    if added == Added::No {
        rows.row(
            Module::Passwords.name(),
            detail,
            Control::Button("Add", Kind::Main, Command::AddPasswords),
        );
        return;
    }
    let on = added == Added::On;
    rows.row(
        Module::Passwords.name(),
        detail,
        Control::Module(
            settings(Module::Passwords, on)
                .or(Some(("Remove…", Command::Show(Popup::RemovePasswords)))),
            on,
            Command::ToggleModule(Module::Passwords),
        ),
    );
}

fn ads(rows: &mut Rows, status: &Status) {
    rows.title("Sites with ads");
    if status.session.ads_allowed.is_empty() {
        rows.note(
            "Every site is filtered. To allow the ads of one, open it and use the padlock in the address bar.",
        );
    }
    for origin in &status.session.ads_allowed {
        rows.row(
            &origin_name(origin),
            "Ads allowed on this site",
            Control::Button(
                "Block again",
                Kind::Quiet,
                Command::BlockAdsAgain(origin.clone()),
            ),
        );
    }
}

fn passwords(rows: &mut Rows, status: &Status) {
    let choices = &status.session.passwords;
    let act = |act| Command::Vault(act);
    rows.title("Account");
    let signed = !choices.account.is_empty();
    rows.row(
        if signed {
            &choices.account
        } else {
            "Not signed in"
        },
        "Your passwords stay encrypted on this PC and on the Bitwarden server.",
        Control::Button(
            "Open passwords",
            Kind::Plain,
            Command::OpenPage(Page::Passwords),
        ),
    );
    if signed {
        rows.row(
            "Sign out",
            "Forgets the account on this PC. Your passwords stay in Bitwarden.",
            Control::Button("Sign out…", Kind::Plain, Command::Show(Popup::SignOut)),
        );
    }
    rows.space();
    rows.title("Security");
    rows.row(
        "Lock after",
        "Without use of Coeur for this long, your passwords are locked again.",
        Control::Select(
            limit_name(Choice::Lock, choices.lock_minutes),
            Command::Choose(Choice::Lock),
        ),
    );
    let vault = status.vault.and_then(|desk| desk.vault());
    let open = |view| act(VaultAct::Show(view));
    if signed {
        let set = vault.is_some_and(|vault| vault.quick().0);
        rows.row(
            "PIN",
            "A short code unlocks your passwords until you close Coeur. When Coeur starts, or after 5 wrong codes, your master password is asked.",
            Control::Button(
                if set { "Change…" } else { "Set…" },
                Kind::Plain,
                open(crate::vault::View::Pin),
            ),
        );
        rows.row(
            "Windows Hello",
            "Your fingerprint, your face or the PIN of Windows unlocks your passwords, also when Coeur starts.",
            Control::Switch(choices.hello, act(VaultAct::Hello(!choices.hello))),
        );
        rows.space();
        rows.title("Email aliases");
        let made = vault.map_or_else(
            || "Unlock your passwords to see who makes them.".to_owned(),
            |vault| format!("Now: {}.", vault.account.alias.service.name()),
        );
        rows.row(
            "Another address for each site",
            &made,
            Control::Button("Choose…", Kind::Plain, open(crate::vault::View::Alias)),
        );
    }
    rows.space();
    rows.title("On web pages");
    rows.row(
        "Fill in sign-in forms",
        "Only on the exact site of the login. When several fit, use the key in the top bar.",
        Control::Switch(!choices.fill_off, act(VaultAct::ToggleFill)),
    );
    rows.row(
        "Offer to save passwords",
        "After you sign in to a site, except in private tabs.",
        Control::Switch(!choices.offer_off, act(VaultAct::ToggleOffers)),
    );
    for origin in &choices.never {
        rows.row(
            &origin_name(origin),
            "Never offered on this site",
            Control::Button(
                "Offer again",
                Kind::Quiet,
                act(VaultAct::OfferAgain(origin.clone())),
            ),
        );
    }
    rows.space();
    rows.title("Module");
    rows.row(
        "Remove the module",
        "Also forgets the account on this PC.",
        Control::Button(
            "Remove…",
            Kind::Plain,
            Command::Show(Popup::RemovePasswords),
        ),
    );
}

fn privacy(rows: &mut Rows, status: &Status) {
    let session = status.session;
    rows.title("Site permissions");
    let sites = session.answered_sites();
    if sites.is_empty() {
        rows.note("Sites you allow or block appear here. Each site asks the first time.");
    }
    for (origin, answers) in sites {
        rows.row(
            &origin_name(origin),
            &answers,
            Control::Button(
                "Remove",
                Kind::Quiet,
                Command::ForgetSite(origin.to_owned()),
            ),
        );
    }
    rows.space();
    rows.title("Your data on this PC");
    rows.row(
        "Browsing data",
        "History, cookies, permissions and cache. You choose what goes.",
        Control::Button("Erase…", Kind::Plain, Command::Show(Popup::Erase)),
    );
}

fn memory(rows: &mut Rows, status: &Status) {
    let look = rows.scene.look;
    rows.title("Right now");
    let usage = |text: fn(Usage) -> String| status.usage.map_or_else(|| "–".to_owned(), text);
    let figures = [
        ("Memory", usage(Usage::memory)),
        ("Processor, one core", usage(|u| format!("{:.0}%", u.cpu))),
        ("Tabs loaded", status.loaded.to_string()),
        ("Tabs asleep", status.asleep.to_string()),
    ];
    let columns = if rows.w >= 520 { 4 } else { 2 };
    let width = (rows.w - (columns - 1) * 16) / columns;
    for (index, (name, value)) in figures.into_iter().enumerate() {
        let index = index as i32;
        let x = rows.x + index % columns * (width + 16);
        let y = rows.y + index / columns * 62;
        rows.scene
            .text(area(x, y, width, 18), name, Font::Small, look.muted);
        rows.scene
            .text(area(x, y + 20, width, 30), value, Font::Figure, look.ink);
    }
    rows.y += 4 / columns * 62;
    if let Some(last) = status.last_sleep {
        rows.note(last);
    }
    rows.space();
    rows.title("Automatic sleep");
    rows.y -= 6;
    rows.note(
        "Unused tabs release their memory and reload at the same place when you come back. A tab stays awake while it plays, downloads a file, uses the camera or microphone, holds text you typed or may send you notifications. The favourites of the sidebar stay loaded once opened. Right-click a tab to always keep it awake.",
    );
    rows.y += 10;
    let on = !status.session.sleep_off;
    rows.row(
        "Put unused tabs to sleep",
        "",
        Control::Switch(on, Command::ToggleSleep),
    );
    if !on {
        return;
    }
    let limits = &status.session.limits;
    for (choice, name, value) in [
        (
            Choice::Idle,
            "When a tab is unused for",
            limits.idle_minutes,
        ),
        (
            Choice::Memory,
            "When Coeur uses more than",
            limits.memory_gb,
        ),
        (
            Choice::Loaded,
            "When more tabs are loaded than",
            limits.loaded,
        ),
    ] {
        rows.row(
            name,
            "",
            Control::Select(limit_name(choice, value), Command::Choose(choice)),
        );
    }
}

fn assistants(rows: &mut Rows, status: &Status) {
    let button = |label, command| Control::Button(label, Kind::Plain, command);
    rows.title("Access");
    rows.y -= 6;
    rows.note(
        "Claude, ChatGPT and others can open and use pages, without a window. They get a profile of their own: they never see your tabs, your history, your passwords or the sites where you are signed in.",
    );
    rows.y += 10;
    if status.assistant_active {
        rows.row(
            "An assistant has pages open now",
            "Stopping closes them at once.",
            Control::Button("Stop", Kind::Main, Command::StopAssistant),
        );
    }
    rows.y += 14;
    rows.note(
        "Coeur asks you before an assistant signs in, pays, sends, deletes or downloads something. It recognizes most of these actions, not all of them. What the assistant reads goes to the company that runs it.",
    );
    if status.assistants {
        rows.space();
        rows.title("Connect an assistant");
        for (name, detail, setup) in [
            (
                "Claude Code",
                "Copies a command. Run it once in PowerShell.",
                Setup::ClaudeCode,
            ),
            (
                "Claude Desktop",
                "Copies the setup. In Claude, open Settings > Developer > Edit Config and paste it in the file. Then quit Claude and open it again.",
                Setup::ClaudeDesktop,
            ),
            (
                "ChatGPT and Codex",
                "Copies the setup. Paste it at the end of .codex\\config.toml in your user folder, then restart the app. ChatGPT on the web cannot use it.",
                Setup::ChatGpt,
            ),
        ] {
            rows.row(name, detail, button("Copy", Command::CopySetup(setup)));
            if let Some(Item::Press(_, press)) = rows.scene.items.last_mut() {
                press.name = format!("Copy the setup for {name}");
            }
        }
        rows.row(
            "Key",
            "The setup holds a secret key. With a new one, every assistant has to be connected again.",
            button("New key", Command::NewAssistantKey),
        );
    }
    rows.space();
    rows.title("Data of the assistants");
    rows.row(
        "Browsing data",
        "Cookies, sign-ins and cache of their profile. Yours stay.",
        button("Erase", Command::EraseAssistant),
    );
}

fn shortcuts(rows: &mut Rows, status: &Status) {
    const GROUPS: [(&str, &[(&str, &str)]); 3] = [
        (
            "Tabs",
            &[
                ("New tab", "Ctrl+T"),
                ("New private tab", "Ctrl+Shift+N"),
                ("Close tab", "Ctrl+W"),
                ("Reopen closed tab", "Ctrl+Shift+T"),
                ("Next or previous tab", "Ctrl+Tab, Ctrl+Shift+Tab"),
                ("Move tab up or down", "Ctrl+Shift+Page up, Page down"),
                (
                    "Next or previous workspace",
                    "Ctrl+Shift+Right, Ctrl+Shift+Left",
                ),
            ],
        ),
        (
            "Page",
            &[
                ("Edit the address", "Ctrl+L"),
                ("Back or forward", "Alt+Left, Alt+Right"),
                ("Reload", "Ctrl+R or F5"),
                ("Find in page", "Ctrl+F"),
                ("Zoom", "Ctrl+Plus, Ctrl+Minus, Ctrl+0"),
                ("Add to favourites", "Ctrl+D"),
                ("Print", "Ctrl+P"),
            ],
        ),
        (
            "Coeur",
            &[
                ("Search and commands", "Ctrl+K"),
                ("Favourites", "Ctrl+Shift+O"),
                ("History", "Ctrl+H"),
                ("Downloads", "Ctrl+J"),
                ("Show or hide the sidebar", "Ctrl+Shift+B"),
                ("Settings", "Ctrl+,"),
                ("Page, address bar or tabs", "F6, Shift+F6"),
            ],
        ),
    ];
    let look = rows.scene.look;
    for (index, (title, entries)) in GROUPS.into_iter().enumerate() {
        if index > 0 {
            rows.space();
        }
        rows.title(title);
        let more = (title == "Page" && status.vault.is_some())
            .then_some(&("Fill in the password", "Ctrl+Shift+L"));
        for (name, keys) in entries.iter().chain(more) {
            rows.scene.rule(rows.x, rows.y, rows.w);
            let first = rows.w / 2;
            rows.scene
                .text(area(rows.x, rows.y, first, 38), *name, Font::Body, look.ink);
            rows.scene.text(
                area(rows.x + first, rows.y, rows.w - first, 38),
                *keys,
                Font::Body,
                look.muted,
            );
            rows.y += 38;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{Sample, looks};
    use super::*;
    use crate::controls::scene::check::{assert_fits, measure, texts};

    fn every() -> impl Iterator<Item = Section> {
        Section::ALL
            .into_iter()
            .chain(Module::ALL.map(Module::section))
    }

    fn offers(sheet: &Sheet, wanted: &Command) -> bool {
        sheet
            .items
            .iter()
            .any(|i| matches!(i, Item::Press(_, press) if press.command == *wanted))
    }

    #[test]
    fn a_module_shows_its_settings_only_while_it_is_on() {
        let mut sample = Sample::new();
        let look = looks()[0].page();
        let page = |sample: &Sample| {
            let sheet = settings(&sample.status(), Section::Modules, 1000, look, &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
            sheet
        };
        let open = |section| Command::OpenPage(Page::Settings(section));
        let sheet = page(&sample);
        assert!(offers(&sheet, &open(Section::Ads)));
        assert!(offers(&sheet, &Command::AddPasswords));
        assert!(!offers(&sheet, &open(Section::Passwords)));
        sample.session.blocking_off = true;
        sample.session.passwords.added = Added::Off;
        let sheet = page(&sample);
        assert!(offers(&sheet, &Command::ToggleModule(Module::Ads)));
        assert!(!offers(&sheet, &open(Section::Ads)));
        assert!(!offers(&sheet, &open(Section::Passwords)));
        assert!(offers(&sheet, &Command::Show(Popup::RemovePasswords)));
        sample.session.passwords.added = Added::On;
        assert!(offers(&page(&sample), &open(Section::Passwords)));
    }

    #[test]
    fn every_section_fits_at_every_width() {
        let mut sample = Sample::new();
        for index in 0..3 {
            sample.session.engine = Engine::from_index(index);
            for look in looks() {
                for w in [600, 900, 1600] {
                    for section in every() {
                        let status = sample.status();
                        let sheet = settings(&status, section, w, look.page(), &measure);
                        assert_fits(&sheet.items, sheet.w, sheet.h);
                    }
                }
            }
        }
    }

    #[test]
    fn every_state_of_an_update_fits_and_offers_what_is_possible() {
        let mut sample = Sample::new();
        let version = Version::parse("10.20.30").unwrap();
        for (update, installed, wanted) in [
            (Update::None, true, Some(Command::CheckUpdates(true))),
            (Update::Checking, true, None),
            (
                Update::Available(version),
                true,
                Some(Command::CheckUpdates(true)),
            ),
            (Update::Available(version), false, None),
            (Update::Downloading(version, 40), true, None),
            (Update::Ready(version), true, Some(Command::RestartToUpdate)),
            (Update::CheckFailed, true, Some(Command::CheckUpdates(true))),
            (
                Update::DownloadFailed(version),
                true,
                Some(Command::CheckUpdates(true)),
            ),
            (Update::InstallFailed(version), true, None),
        ] {
            (sample.update, sample.installed) = (update, installed);
            let look = looks()[0].page();
            for w in [600, 1600] {
                let sheet = settings(&sample.status(), Section::General, w, look, &measure);
                assert_fits(&sheet.items, sheet.w, sheet.h);
                let offered = sheet.items.iter().find_map(|item| match item {
                    Item::Press(_, press)
                        if matches!(
                            press.command,
                            Command::CheckUpdates(_) | Command::RestartToUpdate
                        ) =>
                    {
                        Some(press.command.clone())
                    }
                    _ => None,
                });
                assert_eq!(offered, wanted, "{update:?}");
            }
        }
    }

    #[test]
    fn privacy_lists_the_choices_made_for_sites() {
        let sample = Sample::new();
        let look = looks()[0].page();
        let shown: Vec<String> = [Section::Privacy, Section::Ads]
            .into_iter()
            .flat_map(|section| {
                texts(&settings(&sample.status(), section, 1000, look, &measure).items)
            })
            .collect();
        for text in ["news.example", "meet.example", "Camera allowed"] {
            assert!(shown.contains(&text.to_owned()), "{text}");
        }
    }

    #[test]
    fn lists_name_each_limit_and_mark_the_current_one() {
        let sample = Sample::new();
        assert_eq!(choices(&sample.session, None, Choice::Idle).1, 1);
        assert_eq!(choices(&sample.session, None, Choice::Idle).0[3], "Never");
        assert_eq!(choices(&sample.session, None, Choice::Memory).0[1], "2 GB");
        assert_eq!(
            choices(&sample.session, None, Choice::Loaded).0[3],
            "No limit"
        );
        assert_eq!(choices(&sample.session, None, Choice::Search).1, 0);
    }
}
