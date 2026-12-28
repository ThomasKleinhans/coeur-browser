//! Pages and panels of the password module. A password is written here only when
//! the user asked to see it.
use super::pages::{BATCH, column, heading, matcher};
use super::*;
use crate::core::Choice;
use crate::vault::{Custom, Draft, Entry as Login, Kind as What, Pin, Proof, Service, Stage, View};

const ROW: i32 = 44;
const DOTS: &str = "••••••••••";
/// Shown until the engine has the last security fixes.
const ENGINE: &str = "This version of Coeur uses the engine of Chromium 158, which has known security flaws. Until Coeur is updated, try this module with a test account and not with your real passwords.";

fn act(act: VaultAct) -> Command {
    Command::Vault(act)
}

fn show(view: View) -> Command {
    act(VaultAct::Show(view))
}

/// A page written from top to bottom in one column.
struct Flow<'a, 'b> {
    scene: &'a mut Scene<'b>,
    desk: &'a Desk,
    x: i32,
    y: i32,
    w: i32,
}

impl Flow<'_, '_> {
    fn title(&mut self, text: &str) {
        let look = self.scene.look;
        self.y += self
            .scene
            .paragraph((self.x, self.y, self.w), 32, text, Font::Title, look.ink);
        self.y += 10;
    }

    fn note(&mut self, text: &str) {
        let muted = self.scene.look.muted;
        self.y += self
            .scene
            .paragraph((self.x, self.y, self.w), 20, text, Font::Body, muted);
        self.y += 14;
    }

    fn label(&mut self, text: &str) {
        let muted = self.scene.look.muted;
        self.scene
            .text(area(self.x, self.y, self.w, 18), text, Font::Small, muted);
        self.y += 22;
    }

    /// A field under its name, with room for buttons on its right.
    fn field(
        &mut self,
        field: VaultField,
        name: &'static str,
        text: &str,
        buttons: Vec<(&str, Command)>,
    ) {
        self.label(name);
        let used: i32 = buttons
            .iter()
            .map(|(label, _)| self.scene.button_width(label, Kind::Plain) + 8)
            .sum();
        self.input((self.x, self.w - used), field, name, text);
        let mut x = self.x + self.w - used + 8;
        for (label, command) in buttons {
            x += self
                .scene
                .button((x, self.y + 2, 34), label, Kind::Plain, None, command)
                + 8;
        }
        self.y += 38 + 16;
    }

    /// The field alone, without going down.
    fn input(
        &mut self,
        (x, w): (i32, i32),
        field: VaultField,
        name: impl Into<std::borrow::Cow<'static, str>>,
        text: &str,
    ) {
        let draft = &self.desk.draft;
        let secret = match field {
            VaultField::Password => true,
            VaultField::Part(index) => draft.kind.parts().get(index).is_some_and(|part| part.2),
            VaultField::FieldValue(index) => draft
                .fields
                .get(index)
                .is_some_and(|field| field.kind == Custom::HIDDEN),
            _ => false,
        };
        let hidden = match field {
            VaultField::Master | VaultField::Pin | VaultField::AliasKey => true,
            _ => secret && !self.desk.clear,
        };
        // These are never written by Coeur while the user types.
        let fresh = match field {
            VaultField::Server | VaultField::Email => 0,
            _ => self.desk.fresh,
        };
        self.scene.entry(
            area(x, self.y, w, 38),
            None,
            Entry {
                field: Field::Vault(field),
                hint: name.into(),
                text: text.to_owned(),
                select: self.desk.focus == Some(field),
                fill: self.scene.look.field,
                large: false,
                hidden,
                fresh,
            },
        );
    }

    /// Says what the last button is about, to those who only hear it.
    fn about(&mut self, what: &str) {
        if let Some(Item::Press(_, press)) = self.scene.items.last_mut() {
            press.name = format!("{}, {what}", press.name);
        }
    }

    fn buttons(&mut self, buttons: Vec<(&str, Kind, Command)>) {
        let mut x = self.x;
        for (label, kind, command) in buttons {
            x += self
                .scene
                .button((x, self.y, 36), label, kind, None, command)
                + 8;
        }
        self.y += 36 + 16;
    }

    /// Why the last work failed. Comes after the fields: what is above them
    /// must not move while something is typed.
    fn trouble(&mut self) {
        let bad = self.scene.look.bad;
        if let Some(text) = &self.desk.trouble {
            self.y += self
                .scene
                .paragraph((self.x, self.y, self.w), 20, text, Font::Body, bad);
            self.y += 14;
        }
    }

    fn back(&mut self, name: &str, command: Command) {
        let look = self.scene.look;
        self.scene.icon_button(
            area(self.x - 10, self.y, 36, 36),
            (Icon::Back, 17.0),
            look.ink,
            name,
            command,
        );
        self.y += 44;
    }
}

fn busy<'a>(desk: &Desk, label: &'a str, working: &'a str) -> &'a str {
    if desk.busy { working } else { label }
}

pub(in super::super) fn passwords(status: &Status, w: i32, look: Look, measure: Measure) -> Sheet {
    let mut scene = Scene::new(look, measure);
    let bottom = match status.vault {
        None => 1,
        Some(desk) => {
            let list = matches!((&desk.stage, &desk.view), (Stage::Open(_), View::List));
            if list {
                all(&mut scene, status, desk, w)
            } else {
                let (x, w) = column(w, 520, 40);
                let mut flow = Flow {
                    scene: &mut scene,
                    desk,
                    x,
                    y: 48,
                    w,
                };
                match (&desk.stage, &desk.view) {
                    (Stage::SignedOut, _) => sign_in(&mut flow, status),
                    (Stage::Code(_), _) => code(&mut flow),
                    (Stage::Locked, _) => locked(&mut flow, status),
                    (_, View::Item(id)) => item(&mut flow, status, id),
                    (_, View::Edit(id)) => edit(&mut flow, id.as_deref()),
                    (_, View::Share(id)) => share(&mut flow, id),
                    (_, View::Folders) => folders(&mut flow),
                    (_, View::Pin) => pin(&mut flow),
                    (_, View::Alias) => alias(&mut flow),
                    (_, View::List) => {}
                }
                flow.y
            }
        }
    };
    Sheet {
        w,
        h: bottom + 40,
        items: scene.items,
    }
}

fn sign_in(flow: &mut Flow, status: &Status) {
    let desk = flow.desk;
    flow.title("Sign in to Bitwarden");
    flow.note(
        "Coeur keeps your passwords in a Bitwarden account, so that you also have them on your phone and can share some of them.",
    );
    flow.note(ENGINE);
    flow.label("Server");
    let mut x = flow.x;
    for (index, name) in ["bitwarden.com", "bitwarden.eu", "My own server"]
        .into_iter()
        .enumerate()
    {
        let chosen = index == desk.server;
        let kind = if chosen { Kind::Main } else { Kind::Plain };
        let command = act(VaultAct::Server(index));
        x += flow
            .scene
            .button((x, flow.y, 34), name, kind, None, command)
            + 8;
        if chosen && let Some(Item::Press(_, press)) = flow.scene.items.last_mut() {
            press.name.push_str(", selected");
        }
    }
    flow.y += 34 + 16;
    if desk.server == 2 {
        flow.field(VaultField::Server, "Server address", &desk.address, vec![]);
    }
    flow.field(VaultField::Email, "Email", &desk.email, vec![]);
    flow.field(VaultField::Master, "Master password", "", vec![]);
    let mut buttons = vec![(
        busy(desk, "Sign in", "Signing in…"),
        Kind::Main,
        act(VaultAct::SignIn),
    )];
    if !status.session.passwords.account.is_empty() {
        buttons.push(("Cancel", Kind::Quiet, act(VaultAct::Lock)));
    }
    flow.buttons(buttons);
    flow.trouble();
    flow.note(
        "The master password never leaves this PC. Coeur is not made by Bitwarden and has no link with it.",
    );
    flow.buttons(vec![(
        "Create an account",
        Kind::Quiet,
        act(VaultAct::Web("/#/signup")),
    )]);
}

fn proof_name(proof: Proof) -> &'static str {
    match proof {
        Proof::Authenticator => "Use an authenticator app",
        Proof::Email => "Use a code by email",
        Proof::YubiKey => "Use a YubiKey",
        Proof::NewDevice => "",
    }
}

fn code(flow: &mut Flow) {
    let desk = flow.desk;
    let Stage::Code(waiting) = &desk.stage else {
        return;
    };
    let proof = desk.proof.unwrap_or(Proof::Authenticator);
    flow.title("Enter your code");
    flow.note(match proof {
        Proof::Authenticator => "Open your authenticator app and type the code for Bitwarden.",
        Proof::Email => "Bitwarden sends a code to your email address.",
        Proof::YubiKey => "Click in the field, then touch your YubiKey.",
        Proof::NewDevice => {
            "Bitwarden does not know this PC yet. It has just sent a code to your email address."
        }
    });
    flow.field(VaultField::Code, "Code", "", vec![]);
    let mut buttons = vec![(
        busy(desk, "Continue", "Checking…"),
        Kind::Main,
        act(VaultAct::Prove),
    )];
    if proof == Proof::Email {
        buttons.push(("Send a code", Kind::Plain, act(VaultAct::SendCode)));
    }
    buttons.push(("Start again", Kind::Quiet, act(VaultAct::SignInAgain)));
    flow.buttons(buttons);
    flow.trouble();
    for other in waiting.proofs.iter().filter(|other| **other != proof) {
        flow.buttons(vec![(
            proof_name(*other),
            Kind::Quiet,
            act(VaultAct::Proof(*other)),
        )]);
    }
}

fn locked(flow: &mut Flow, status: &Status) {
    let desk = flow.desk;
    flow.title("Your passwords are locked");
    flow.note(&status.session.passwords.account);
    let (field, name, go) = if desk.asks_pin() {
        (VaultField::Pin, "PIN", VaultAct::UnlockPin)
    } else {
        (VaultField::Master, "Master password", VaultAct::Unlock)
    };
    flow.field(field, name, "", vec![]);
    let mut buttons = vec![(busy(desk, "Unlock", "Unlocking…"), Kind::Main, act(go))];
    if status.session.passwords.hello {
        buttons.push(("Windows Hello", Kind::Plain, act(VaultAct::UnlockHello)));
    }
    buttons.push(if desk.asks_pin() {
        (
            "Use the master password",
            Kind::Quiet,
            act(VaultAct::UseMaster),
        )
    } else {
        ("Sign in again", Kind::Quiet, act(VaultAct::SignInAgain))
    });
    flow.buttons(buttons);
    flow.trouble();
}

fn all(scene: &mut Scene, status: &Status, desk: &Desk, w: i32) -> i32 {
    let look = scene.look;
    let (x, width) = column(w, 720, 40);
    let mut y = heading(
        scene,
        (x, width),
        "Passwords",
        (Field::Vault(VaultField::Filter), "Search passwords"),
        &status.open.filter,
        Some(("Add", act(VaultAct::New))),
    );
    let Some(vault) = desk.vault() else { return y };
    let synced = match (
        Moment::local(vault.account.synced),
        Moment::local(crate::core::now()),
    ) {
        (Some(then), Some(today)) => format!("Synced {}, {}", then.heading(&today), then.time()),
        _ => "Not synced".to_owned(),
    };
    let text = if desk.busy {
        "Working…"
    } else {
        synced.as_str()
    };
    scene.text(
        area(x + 10, y - 6, width - 260, 34),
        text,
        Font::Small,
        look.muted,
    );
    scene.buttons_right(
        (x + width, y - 6, 34),
        vec![
            ("Sync", Kind::Quiet, act(VaultAct::Sync)),
            ("Lock", Kind::Quiet, act(VaultAct::Lock)),
            (
                "Settings",
                Kind::Quiet,
                Command::OpenPage(Page::Settings(Section::Passwords)),
            ),
        ],
    );
    y += 38;
    if let Some(trouble) = &desk.trouble {
        y += scene.paragraph((x + 10, y, width - 20), 20, trouble, Font::Body, look.bad);
        y += 10;
        if desk.again {
            scene.button(
                (x + 10, y, 34),
                "Sign in again",
                Kind::Plain,
                None,
                act(VaultAct::SignInAgain),
            );
            y += 44;
        }
    }
    let shelves = desk.shelves();
    let shelf = shelves.iter().find(|(_, only)| *only == desk.only);
    let name = shelf.map_or("All items", |(name, _)| name);
    let command = Command::Choose(Choice::Shelf);
    let right = x + 10 + scene.width(Font::Body, name) + 44;
    scene.select(right, y, "Shown", name, command);
    scene.button(
        (right + 8, y - 1, 34),
        "Folders…",
        Kind::Quiet,
        None,
        show(View::Folders),
    );
    y += 44;
    let shows = matcher(&status.open.filter);
    let found: Vec<&Login> = vault
        .entries
        .iter()
        .filter(|entry| {
            let site = entry.sites.first().map_or("", |site| &site.url);
            desk.on_shelf(entry) && shows(&entry.name, &format!("{} {site}", entry.user))
        })
        .collect();
    if found.is_empty() {
        let text = if vault.entries.is_empty() {
            "No passwords yet. To bring those of LastPass or of another manager, use the import page of Bitwarden, then press Sync here."
        } else {
            "Nothing here matches."
        };
        y += scene.paragraph((x + 10, y, width - 20), 20, text, Font::Body, look.muted);
        y += 12;
        if vault.entries.is_empty() {
            scene.button(
                (x + 10, y, 34),
                "Open the import page",
                Kind::Plain,
                None,
                act(VaultAct::Web("/#/tools/import")),
            );
            y += 34;
        }
    }
    let shown = BATCH * (status.open.older + 1);
    for entry in found.iter().take(shown) {
        let mut line = line(entry);
        if entry.password && entry.reveal {
            line.actions.push(LineAction::Text(
                "Copy",
                act(VaultAct::CopyPassword(entry.id.clone())),
            ));
        }
        scene.line(
            area(x, y, width, ROW),
            line,
            show(View::Item(entry.id.clone())),
        );
        y += ROW;
    }
    if found.len() > shown {
        y += 16;
        scene.button(
            (x + 10, y, 34),
            &format!("Show more, {} left", found.len() - shown),
            Kind::Plain,
            None,
            Command::ShowOlder,
        );
        y += 34;
    }
    if vault.skipped > 0 {
        y += 16;
        let text = format!(
            "Items that this version of Coeur cannot open: {}. They are safe in Bitwarden.",
            vault.skipped
        );
        y += scene.paragraph((x + 10, y, width - 20), 18, &text, Font::Small, look.muted);
    }
    y
}

fn line(entry: &Login) -> Line {
    let host = entry.sites.first().map_or_else(String::new, |s| {
        let host = site(&s.url);
        if host.is_empty() { s.url.clone() } else { host }
    });
    let badge = if host.is_empty() { &entry.name } else { &host };
    let name = crate::core::clean_label(&entry.name, 120);
    Line {
        lead: Some(Art::Badge(initial(badge), site_color(badge))),
        title: if name.is_empty() {
            "Unnamed".to_owned()
        } else {
            name
        },
        detail: match entry.kind {
            What::Login => crate::core::clean_label(&entry.user, 120),
            other if entry.user.is_empty() => other.name().to_owned(),
            other => format!(
                "{}, {}",
                other.name(),
                crate::core::clean_label(&entry.user, 80)
            ),
        },
        note: match (entry.favourite, entry.org.is_some()) {
            (true, true) => "Favourite, shared",
            (true, false) => "Favourite",
            (false, true) => "Shared",
            _ => "",
        }
        .to_owned(),
        font: Font::Medium,
        radius: 8.0,
        ..Line::default()
    }
}

/// The name of a choice about the item, with its control on the right.
fn choice(flow: &mut Flow, name: &str) -> i32 {
    let ink = flow.scene.look.ink;
    flow.scene.rule(flow.x, flow.y, flow.w);
    flow.scene
        .text(area(flow.x, flow.y + 13, 120, 24), name, Font::Body, ink);
    let top = flow.y;
    flow.y += 50;
    top
}

fn item(flow: &mut Flow, status: &Status, id: &str) {
    let desk = flow.desk;
    flow.back("Back to the passwords", show(View::List));
    let (Some(vault), Some(detail)) = (desk.vault(), &desk.detail) else {
        return;
    };
    let Some(entry) = vault.entry(id) else { return };
    let look = flow.scene.look;
    flow.title(&crate::core::clean_label(&entry.name, 120));
    let kind = match entry.org.as_deref().and_then(|org| vault.org(org)) {
        Some(org) => format!("{}, shared with {org}", entry.kind.name()),
        None => entry.kind.name().to_owned(),
    };
    flow.note(&kind);
    for (index, row) in detail.rows.iter().enumerate() {
        let shown = !row.hidden || desk.shown.contains(&index);
        let allowed = !row.hidden || entry.reveal;
        let mut buttons = Vec::new();
        if allowed {
            if row.hidden {
                let label = if shown { "Hide" } else { "Show" };
                buttons.push((label, Kind::Quiet, act(VaultAct::Reveal(index))));
            }
            buttons.push(("Copy", Kind::Quiet, act(VaultAct::CopyRow(index))));
        }
        let used: i32 = buttons
            .iter()
            .map(|(label, kind, _)| flow.scene.button_width(label, *kind) + 8)
            .sum();
        flow.scene.rule(flow.x, flow.y, flow.w);
        let label = crate::core::clean_label(&row.label, 80);
        flow.scene.text(
            area(flow.x, flow.y + 8, flow.w - used, 18),
            label.as_str(),
            Font::Small,
            look.muted,
        );
        let value = match (allowed, shown) {
            (false, _) => "Hidden by the person who shares it".to_owned(),
            (_, false) => DOTS.to_owned(),
            _ => row.value.replace(char::is_control, " "),
        };
        flow.scene.text(
            area(flow.x, flow.y + 27, flow.w - used, 22),
            value,
            Font::Body,
            look.ink,
        );
        let before = flow.scene.items.len();
        flow.scene
            .buttons_right((flow.x + flow.w, flow.y + 11, 34), buttons);
        for item in &mut flow.scene.items[before..] {
            if let Item::Press(_, press) = item {
                press.name = format!("{}, {label}", press.name);
            }
        }
        flow.y += 58;
    }
    for place in &entry.sites {
        flow.scene.rule(flow.x, flow.y, flow.w);
        flow.scene.text(
            area(flow.x, flow.y + 8, flow.w - 80, 18),
            "Website",
            Font::Small,
            look.muted,
        );
        flow.scene.text(
            area(flow.x, flow.y + 27, flow.w - 80, 22),
            crate::core::clean_label(&place.url, 200),
            Font::Body,
            look.ink,
        );
        if crate::core::safe_url(&place.url) && place.url.starts_with("http") {
            flow.scene.buttons_right(
                (flow.x + flow.w, flow.y + 11, 34),
                vec![("Open", Kind::Quiet, Command::OpenSaved(place.url.clone()))],
            );
        }
        flow.y += 58;
    }
    if !detail.notes.is_empty() {
        flow.scene.rule(flow.x, flow.y, flow.w);
        flow.y += 8;
        flow.label("Notes");
        if entry.ask && desk.cleared.as_deref() != Some(id) {
            flow.buttons(vec![(
                "Show the notes",
                Kind::Quiet,
                act(VaultAct::Reveal(usize::MAX)),
            )]);
        } else {
            for text in detail.notes.lines() {
                let used =
                    flow.scene
                        .paragraph((flow.x, flow.y, flow.w), 20, text, Font::Body, look.ink);
                flow.y += used.max(10);
            }
        }
    }
    if !detail.notes.is_empty() {
        flow.y += 12;
    }
    let top = choice(flow, "Favourite");
    flow.scene.switch(
        flow.x + flow.w - 38,
        top + 14,
        entry.favourite,
        "Favourite",
        act(VaultAct::Favourite(id.to_owned())),
    );
    let folders = desk.folders();
    if folders.len() > 1 {
        let own = folders.iter().find(|(folder, _)| *folder == entry.folder);
        let name = own.map_or("No folder", |(_, name)| name);
        let top = choice(flow, "Folder");
        let command = Command::Choose(Choice::Folder);
        flow.scene
            .select(flow.x + flow.w, top + 9, "Folder", name, command);
    }
    flow.y += 20;
    let mut buttons = Vec::new();
    if matches!(entry.kind, What::Card | What::Identity)
        && crate::vault::safe_page(&status.session.active().url)
    {
        flow.buttons(vec![(
            "Fill in the open page",
            Kind::Main,
            act(VaultAct::Fill(Some(id.to_owned()))),
        )]);
    }
    if entry.edit && entry.reveal && entry.kind.editable() {
        let kind = if entry.kind == What::Login {
            Kind::Main
        } else {
            Kind::Plain
        };
        buttons.push(("Edit", kind, show(View::Edit(Some(id.to_owned())))));
    }
    if entry.org.is_none() {
        buttons.push(("Share…", Kind::Plain, show(View::Share(id.to_owned()))));
    }
    if entry.edit {
        buttons.push((
            "Move to the bin",
            Kind::Quiet,
            act(VaultAct::Bin(id.to_owned())),
        ));
    }
    if !buttons.is_empty() {
        flow.buttons(buttons);
    }
    flow.trouble();
    if !entry.kind.editable() {
        flow.note("Coeur does not know this kind of item. Use Bitwarden to change it.");
    }
    if detail.attachments {
        flow.note("This item has files. Open it in Bitwarden to see them.");
    }
}

fn edit(flow: &mut Flow, id: Option<&str>) {
    let desk = flow.desk;
    let draft = &desk.draft;
    let back = id.map_or(View::List, |id| View::Item(id.to_owned()));
    let name = draft.kind.name().to_lowercase();
    flow.title(&if id.is_some() {
        format!("Edit the {name}")
    } else {
        format!("New {name}")
    });
    if id.is_none() {
        let kinds = What::EDITABLE.map(|kind| {
            let look = if kind == draft.kind {
                Kind::Main
            } else {
                Kind::Plain
            };
            (kind.name(), look, act(VaultAct::Kind(kind)))
        });
        let before = flow.scene.items.len();
        flow.buttons(kinds.to_vec());
        for item in &mut flow.scene.items[before..] {
            if let Item::Press(_, press) = item
                && press.command == act(VaultAct::Kind(draft.kind))
            {
                press.name.push_str(", selected");
            }
        }
    }
    let shown = if desk.clear { "Hide" } else { "Show" };
    let show_typed = (shown, act(VaultAct::ShowTyped));
    if draft.kind == What::Login {
        flow.field(VaultField::Site, "Website", &draft.site, vec![]);
    }
    flow.field(VaultField::Name, "Name", &draft.name, vec![]);
    if draft.kind == What::Login {
        let alias = ("New alias", act(VaultAct::Alias));
        flow.field(
            VaultField::User,
            "Username or email",
            &draft.user,
            vec![alias],
        );
        flow.field(
            VaultField::Password,
            "Password",
            &draft.password,
            vec![show_typed, ("Generate", act(VaultAct::Generate))],
        );
    } else {
        let half = (flow.w - 16) / 2;
        for (index, ((_, label, hidden), text)) in
            draft.kind.parts().iter().zip(&draft.parts).enumerate()
        {
            let x = flow.x + (index as i32 % 2) * (half + 16);
            let muted = flow.scene.look.muted;
            flow.scene
                .text(area(x, flow.y, half, 18), *label, Font::Small, muted);
            flow.y += 22;
            let mut w = half;
            if *hidden {
                w -= flow.scene.button_width(shown, Kind::Quiet) + 4;
                let command = act(VaultAct::ShowTyped);
                flow.scene.button(
                    (x + w + 4, flow.y + 2, 34),
                    shown,
                    Kind::Quiet,
                    None,
                    command,
                );
                flow.about(label);
            }
            flow.input((x, w), VaultField::Part(index), *label, text);
            flow.y -= 22;
            if index % 2 == 1 || index + 1 == draft.parts.len() {
                flow.y += 22 + 38 + 16;
            }
        }
    }
    custom(flow);
    flow.label("Notes");
    match &draft.notes {
        Some(lines) => {
            for (index, line) in lines.iter().enumerate() {
                flow.input(
                    (flow.x, flow.w),
                    VaultField::Note(index),
                    format!("Notes, line {}", index + 1),
                    line,
                );
                flow.y += 42;
            }
            flow.y += 6;
            if lines.len() < Draft::LINES {
                let last = lines.len().saturating_sub(1);
                flow.buttons(vec![(
                    "Add a line",
                    Kind::Quiet,
                    act(VaultAct::AddLine(last)),
                )]);
            }
        }
        None => flow.note("These notes are long. Change them in Bitwarden."),
    }
    flow.buttons(vec![
        (
            busy(desk, "Save", "Saving…"),
            Kind::Main,
            act(VaultAct::Save),
        ),
        ("Cancel", Kind::Quiet, show(back)),
    ]);
    flow.trouble();
}

/// The fields that the user adds to an item.
fn custom(flow: &mut Flow) {
    let desk = flow.desk;
    let look = flow.scene.look;
    let fields = &desk.draft.fields;
    if !fields.is_empty() {
        flow.label("Your own fields");
    }
    let third = flow.w / 3;
    let remove = flow.scene.button_width("Remove", Kind::Quiet);
    for (index, field) in fields.iter().enumerate() {
        let command = act(VaultAct::DropField(index));
        let right = flow.x + flow.w - remove;
        if field.linked() {
            let name = crate::core::clean_label(&field.name, 60);
            flow.scene.text(
                area(flow.x, flow.y, right - flow.x - 8, 38),
                format!("{name}, linked to another field in Bitwarden"),
                Font::Body,
                look.muted,
            );
        } else {
            let own = VaultField::FieldName(index);
            flow.input(
                (flow.x, third),
                own,
                format!("Name of field {}", index + 1),
                &field.name,
            );
            let x = flow.x + third + 8;
            let mut w = right - x - 8;
            if field.kind == Custom::BOOLEAN {
                let name = format!("Value of {}", crate::core::clean_label(&field.name, 60));
                let tick = act(VaultAct::Tick(index));
                flow.scene.switch(x, flow.y + 8, field.on(), &name, tick);
            } else {
                if field.kind == Custom::HIDDEN {
                    let label = if desk.clear { "Hide" } else { "Show" };
                    w -= flow.scene.button_width(label, Kind::Quiet) + 4;
                    let place = (x + w + 4, flow.y + 2, 34);
                    let command = act(VaultAct::ShowTyped);
                    flow.scene.button(place, label, Kind::Quiet, None, command);
                    flow.about(&format!("field {}", index + 1));
                }
                let own = VaultField::FieldValue(index);
                flow.input(
                    (x, w),
                    own,
                    format!("Value of field {}", index + 1),
                    &field.value,
                );
            }
        }
        flow.scene.button(
            (right, flow.y + 2, 34),
            "Remove",
            Kind::Quiet,
            None,
            command,
        );
        flow.about(&format!("field {}", index + 1));
        flow.y += 38 + 8;
    }
    if fields.len() < Draft::FIELDS {
        let add = |kind| act(VaultAct::AddField(kind));
        flow.buttons(vec![
            ("Add a text field", Kind::Quiet, add(Custom::TEXT)),
            ("Add a hidden field", Kind::Quiet, add(Custom::HIDDEN)),
            ("Add a switch", Kind::Quiet, add(Custom::BOOLEAN)),
        ]);
    }
}

fn folders(flow: &mut Flow) {
    let desk = flow.desk;
    let look = flow.scene.look;
    flow.back("Back to the passwords", show(View::List));
    let Some(vault) = desk.vault() else { return };
    flow.title("Folders");
    flow.note("Folders are yours alone, even for the items you share.");
    let (name, label) = if desk.folder.is_some() {
        ("New name", "Rename")
    } else {
        ("New folder", "Add")
    };
    let mut buttons = vec![(label, act(VaultAct::SaveFolder))];
    if desk.folder.is_some() {
        buttons.push(("Cancel", act(VaultAct::Rename(None))));
    }
    flow.field(VaultField::Folder, name, &desk.text, buttons);
    flow.trouble();
    for folder in &vault.folders {
        flow.scene.rule(flow.x, flow.y, flow.w);
        let id = || folder.id.clone();
        let sure = desk.sure.as_ref() == Some(&folder.id);
        let buttons = if sure {
            vec![
                ("Keep", Kind::Quiet, show(View::Folders)),
                ("Remove", Kind::Danger, act(VaultAct::DropFolder(id()))),
            ]
        } else {
            vec![
                ("Rename", Kind::Quiet, act(VaultAct::Rename(Some(id())))),
                ("Remove…", Kind::Quiet, act(VaultAct::AskDrop(id()))),
            ]
        };
        let used: i32 = buttons
            .iter()
            .map(|(label, kind, _)| flow.scene.button_width(label, *kind) + 8)
            .sum();
        let inside = vault
            .entries
            .iter()
            .filter(|e| e.folder.as_ref() == Some(&folder.id));
        let detail = match (sure, inside.count()) {
            (true, _) => "Its items stay, without a folder.".to_owned(),
            (_, 1) => "1 item".to_owned(),
            (_, count) => format!("{count} items"),
        };
        let w = flow.w - used;
        flow.scene.text(
            area(flow.x, flow.y + 8, w, 22),
            folder.name.as_str(),
            Font::Body,
            look.ink,
        );
        flow.scene.text(
            area(flow.x, flow.y + 30, w, 18),
            detail,
            Font::Small,
            look.muted,
        );
        let before = flow.scene.items.len();
        flow.scene
            .buttons_right((flow.x + flow.w, flow.y + 11, 34), buttons);
        for item in &mut flow.scene.items[before..] {
            if let Item::Press(_, press) = item {
                press.name = format!("{}, {}", press.name, folder.name);
            }
        }
        flow.y += 58;
    }
}

const TO_SETTINGS: Command = Command::OpenPage(Page::Settings(Section::Passwords));

fn pin(flow: &mut Flow) {
    let desk = flow.desk;
    let Some(vault) = desk.vault() else { return };
    let set = vault.quick().0;
    flow.back("Back to the settings", TO_SETTINGS);
    flow.title(if set { "Change the PIN" } else { "Set a PIN" });
    flow.note(&format!(
        "At least {} characters. It unlocks your passwords until you close Coeur. After {} wrong codes, or when Coeur starts, your master password is asked.",
        Pin::SHORTEST,
        Pin::TRIES,
    ));
    flow.note("A short code is easier to guess than your master password. It protects from someone who uses this PC while you are away, not from a program that spies on it.");
    flow.field(VaultField::Pin, "New PIN", "", vec![]);
    let mut buttons = vec![(
        busy(desk, "Set the PIN", "Working…"),
        Kind::Main,
        act(VaultAct::SetPin),
    )];
    if set {
        buttons.push(("Remove the PIN", Kind::Plain, act(VaultAct::DropPin)));
    }
    flow.buttons(buttons);
    flow.trouble();
}

fn alias(flow: &mut Flow) {
    let desk = flow.desk;
    let Some(vault) = desk.vault() else { return };
    flow.back("Back to the settings", TO_SETTINGS);
    flow.title("Email aliases");
    flow.note("An alias is an address made for one site, that sends its mail on to yours. Press \"New alias\" while you add a login.");
    for service in Service::ALL {
        let chosen = service == desk.service;
        let kind = if chosen { Kind::Main } else { Kind::Plain };
        let command = act(VaultAct::Service(service));
        flow.scene
            .button((flow.x, flow.y, 34), service.name(), kind, None, command);
        if chosen && let Some(Item::Press(_, press)) = flow.scene.items.last_mut() {
            press.name.push_str(", selected");
        }
        flow.y += 42;
    }
    flow.y += 8;
    if desk.service == Service::Tag {
        flow.note("Turns jo@mail.example into jo+shop1a2b@mail.example. It needs no account and works with most mail services, but a site can guess your real address.");
    } else {
        flow.note(&format!(
            "You need an account at {0}, and an API key made in its settings. The key is kept encrypted with your passwords. {0} learns for which site you make each alias.",
            desk.service.name(),
        ));
        if desk.service == Service::Addy {
            flow.field(
                VaultField::Domain,
                "Domain of the aliases",
                &desk.text,
                vec![],
            );
        }
        let known = vault.account.alias.service == desk.service && vault.alias_ready();
        let name = if known {
            "API key, empty to keep the current one"
        } else {
            "API key"
        };
        flow.field(VaultField::AliasKey, name, "", vec![]);
    }
    flow.buttons(vec![(
        busy(desk, "Save", "Saving…"),
        Kind::Main,
        act(VaultAct::SaveAlias),
    )]);
    flow.trouble();
}

fn share(flow: &mut Flow, id: &str) {
    let desk = flow.desk;
    flow.back("Back to the login", show(View::Item(id.to_owned())));
    let Some(vault) = desk.vault() else { return };
    let name = vault.entry(id).map_or("", |entry| &entry.name);
    flow.title(&format!("Share {}", crate::core::clean_label(name, 80)));
    let places = vault.places();
    if places.is_empty() {
        flow.note(
            "Bitwarden shares passwords through an organization. The free one is for two people. Create it on the Bitwarden website, invite the other person, then come back here and press Sync.",
        );
        flow.buttons(vec![
            (
                "Create an organization",
                Kind::Main,
                act(VaultAct::Web("/#/create-organization")),
            ),
            ("Sync", Kind::Plain, act(VaultAct::Sync)),
        ]);
    } else {
        flow.note(
            "Everyone who can see the collection you choose will see this item, and later changes too. The item then belongs to the organization: Coeur cannot take it back.",
        );
        for place in places {
            let label = place.name.clone();
            let line = Line {
                title: label,
                font: Font::Medium,
                lead: Some(Art::Icon(Icon::Folder, 17.0, flow.scene.look.muted)),
                ..Line::default()
            };
            let command = act(VaultAct::Share(id.to_owned(), place));
            flow.scene
                .line(area(flow.x - 10, flow.y, flow.w + 10, ROW), line, command);
            flow.y += ROW;
        }
        flow.y += 14;
    }
    flow.trouble();
}

/// Panel of the key in the top bar.
pub(in super::super) fn key_panel(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 380;
    /// More would not help to choose.
    const SHOWN: usize = 8;
    let mut scene = Scene::new(look, measure);
    let url = &status.session.active().url;
    scene.text(
        area(16, 14, W - 32, 24),
        "Passwords",
        Font::Heading,
        look.ink,
    );
    let mut y = 46;
    let Some(desk) = status.vault else {
        return Sheet {
            w: W,
            h: y,
            items: scene.items,
        };
    };
    let all = Command::OpenPage(Page::Passwords);
    match &desk.stage {
        Stage::Open(vault) => {
            let found = desk.matches(url);
            if found.is_empty() {
                y += scene.paragraph(
                    (16, y, W - 32),
                    20,
                    "No login for this site.",
                    Font::Body,
                    look.muted,
                );
                y += 8;
            }
            for (entry, _) in found.iter().take(SHOWN) {
                let mut line = line(entry);
                if !entry.user.is_empty() {
                    line.title = crate::core::clean_label(&entry.user, 80);
                    line.detail = crate::core::clean_label(&entry.name, 80);
                }
                if entry.reveal {
                    line.actions.push(LineAction::Text(
                        "Copy",
                        act(VaultAct::CopyPassword(entry.id.clone())),
                    ));
                }
                scene.line(
                    area(6, y, W - 12, ROW),
                    line,
                    act(VaultAct::Fill(Some(entry.id.clone()))),
                );
                y += ROW;
            }
            let own = |entry: &&Login| matches!(entry.kind, What::Card | What::Identity);
            let mut others: Vec<&Login> = vault.entries.iter().filter(own).collect();
            others.sort_by_key(|entry| !entry.favourite);
            if !others.is_empty() && crate::vault::safe_page(url) {
                let text = "Cards and addresses";
                let place = area(16, y + 4, W - 32, 18);
                scene.text(place, text, Font::Small, look.muted);
                y += 28;
                for entry in others.into_iter().take(SHOWN) {
                    let command = act(VaultAct::Fill(Some(entry.id.clone())));
                    scene.line(area(6, y, W - 12, ROW), line(entry), command);
                    y += ROW;
                }
            }
            y += 4;
            scene.rule(16, y, W - 32);
            y += 7;
            for (title, command) in [
                ("Add a login for this site", act(VaultAct::New)),
                ("All passwords", all),
                ("Lock", act(VaultAct::Lock)),
            ] {
                let line = Line {
                    title: title.to_owned(),
                    note: if title == "All passwords" {
                        vault.entries.len().to_string()
                    } else {
                        String::new()
                    },
                    ..Line::default()
                };
                scene.line(area(6, y, W - 12, 34), line, command);
                y += 34;
            }
            y += 6;
        }
        Stage::Locked => {
            let go = if desk.asks_pin() {
                VaultAct::UnlockPin
            } else {
                VaultAct::Unlock
            };
            y += master(&mut scene, desk, y, W, "Unlock", go);
            let mut x = 8;
            let mut quick = |label, command| {
                x += scene.button((x, y, 34), label, Kind::Quiet, None, command) + 4;
            };
            if status.session.passwords.hello {
                quick("Windows Hello", act(VaultAct::UnlockHello));
            }
            if desk.asks_pin() {
                quick("Use the master password", act(VaultAct::UseMaster));
            }
            if x > 8 {
                y += 34 + 10;
            }
        }
        _ => {
            y += scene.paragraph(
                (16, y, W - 32),
                20,
                "Sign in to your Bitwarden account to fill in your passwords.",
                Font::Body,
                look.muted,
            );
            y += 14;
            scene.button((16, y, 34), "Sign in", Kind::Main, None, all);
            y += 34 + 16;
        }
    }
    Sheet {
        w: W,
        h: y,
        items: scene.items,
    }
}

/// Field for the master password, or the PIN, with its button. Returns the height used.
fn master(scene: &mut Scene, desk: &Desk, top: i32, w: i32, label: &str, go: VaultAct) -> i32 {
    let look = scene.look;
    let (field, hint) = if go == VaultAct::UnlockPin {
        (VaultField::Pin, "PIN")
    } else {
        (VaultField::Master, "Master password")
    };
    scene.entry(
        area(16, top, w - 32, 38),
        None,
        Entry {
            field: Field::Vault(field),
            hint: hint.into(),
            text: String::new(),
            select: true,
            fill: look.field,
            large: false,
            hidden: true,
            fresh: desk.fresh,
        },
    );
    let mut y = top + 38 + 14;
    let label = busy(desk, label, "Checking…");
    scene.buttons_right(
        (w - 16, y, 34),
        vec![
            ("Cancel", Kind::Quiet, Command::Dismiss),
            (label, Kind::Main, act(go)),
        ],
    );
    y += 34 + 14;
    if let Some(trouble) = &desk.trouble {
        y += scene.paragraph((16, y, w - 32), 20, trouble, Font::Body, look.bad);
        y += 14;
    }
    y - top
}

/// Some items ask for the master password at each use.
pub(in super::super) fn confirm(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 420;
    let mut scene = Scene::new(look, measure);
    scene.text(
        area(16, 16, W - 32, 26),
        "Master password",
        Font::Dialog,
        look.ink,
    );
    let mut y = 48;
    y += scene.paragraph(
        (16, y, W - 32),
        20,
        "You chose in Bitwarden to protect this item with your master password.",
        Font::Body,
        look.muted,
    );
    y += 12;
    if let Some(desk) = status.vault {
        y += master(&mut scene, desk, y, W, "Continue", VaultAct::Confirm);
    }
    Sheet {
        w: W,
        h: y,
        items: scene.items,
    }
}

/// Signs out, or also removes the module.
pub(in super::super) fn forget(module: bool, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 440;
    let mut scene = Scene::new(look, measure);
    let (title, label, command) = if module {
        (
            "Remove the password module?",
            "Remove",
            Command::RemovePasswords,
        )
    } else {
        ("Sign out of Bitwarden?", "Sign out", act(VaultAct::SignOut))
    };
    scene.text(area(22, 20, W - 44, 26), title, Font::Dialog, look.ink);
    let mut y = 54;
    y += scene.paragraph(
        (22, y, W - 44),
        20,
        "Coeur forgets the account on this PC. Your passwords stay in Bitwarden, and on your other devices.",
        Font::Body,
        look.muted,
    );
    y += 20;
    scene.buttons_right(
        (W - 22, y, 34),
        vec![
            ("Cancel", Kind::Plain, Command::Dismiss),
            (label, Kind::Danger, command),
        ],
    );
    Sheet {
        w: W,
        h: y + 34 + 22,
        items: scene.items,
    }
}

pub(in super::super) fn offer(offer: &crate::vault::Offer, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 380;
    let mut scene = Scene::new(look, measure);
    scene.art(area(18, 19, 20, 20), Art::Icon(Icon::Key, 20.0, look.dot));
    let (question, yes) = if offer.update.is_some() {
        ("Update the password?", "Update")
    } else {
        ("Save this password?", "Save")
    };
    scene.text(area(50, 18, W - 68, 22), question, Font::Heading, look.ink);
    let user = crate::core::clean_label(&offer.user, 80);
    let site = origin_name(&offer.site);
    let text = if user.is_empty() {
        site
    } else {
        format!("{user} on {site}")
    };
    let mut y = 46;
    y += scene.paragraph((50, y, W - 68), 20, &text, Font::Body, look.muted);
    y += 16;
    scene.button(
        (8, y, 34),
        "Never here",
        Kind::Quiet,
        None,
        act(VaultAct::Never),
    );
    scene.buttons_right(
        (W - 18, y, 34),
        vec![
            ("Not now", Kind::Plain, act(VaultAct::NotNow)),
            (yes, Kind::Main, act(VaultAct::Keep)),
        ],
    );
    Sheet {
        w: W,
        h: y + 34 + 18,
        items: scene.items,
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{Sample, looks};
    use super::*;
    use crate::controls::scene::check::{assert_fits, measure, texts};
    use crate::core::Added;
    use crate::vault::samples as made_up;
    use std::sync::Arc;

    fn sample(desk: Desk) -> Sample {
        let mut sample = Sample::new();
        sample.session.passwords.added = Added::On;
        sample.vault = Some(desk);
        sample
    }

    fn open() -> Desk {
        let mut desk = Desk::new(true);
        desk.open(Arc::new(made_up::some().unwrap()));
        desk
    }

    fn page(sample: &Sample, w: i32) -> Sheet {
        let sheet = passwords(&sample.status(), w, looks()[0].page(), &measure);
        assert_fits(&sheet.items, sheet.w, sheet.h);
        sheet
    }

    #[test]
    fn every_state_fits() {
        let code = |proofs: Vec<Proof>| {
            let mut desk = Desk::new(false);
            desk.proof = proofs.first().copied();
            desk.stage = Stage::Code(made_up::waiting(proofs).unwrap());
            desk
        };
        let mut own = Desk::new(false);
        own.server = 2;
        for mut desk in [
            Desk::new(false),
            own,
            Desk::new(true),
            code(vec![Proof::NewDevice]),
            code(vec![Proof::Authenticator, Proof::YubiKey, Proof::Email]),
            open(),
        ] {
            for busy in [false, true] {
                desk.busy = busy;
                desk.trouble = busy.then(|| "A rather long reason, for once. ".repeat(4));
                desk.again = busy;
                let sample = sample(std::mem::take(&mut desk));
                for w in [600, 1000, 1700] {
                    page(&sample, w);
                }
                for look in looks() {
                    for sheet in [
                        key_panel(&sample.status(), look.panel(), &measure),
                        confirm(&sample.status(), look.panel(), &measure),
                        forget(busy, look.panel(), &measure),
                    ] {
                        assert_fits(&sheet.items, sheet.w, sheet.h);
                    }
                }
                desk = sample.vault.unwrap();
            }
        }
    }

    #[test]
    fn a_password_shows_only_when_asked() {
        let mut desk = open();
        for (id, visible) in [("item-0", true), ("item-2", false)] {
            desk.show(View::Item(id.into()));
            let mut sample = sample(std::mem::take(&mut desk));
            let hidden = texts(&page(&sample, 1000).items);
            assert!(!hidden.iter().any(|text| text.contains("made-up")), "{id}");
            sample.vault.as_mut().unwrap().shown = vec![1];
            let shown = texts(&page(&sample, 1000).items);
            assert_eq!(
                shown.contains(&"made-up-password".to_owned()),
                visible,
                "{id}"
            );
            desk = sample.vault.unwrap();
        }
    }

    #[test]
    fn views_of_an_open_vault_fit() {
        let mut desk = open();
        for view in [
            View::Item("item-0".into()),
            View::Item("item-1".into()),
            View::Item("item-4".into()),
            View::Edit(None),
            View::Edit(Some("item-0".into())),
            View::Share("item-0".into()),
            View::Item("item-6".into()),
            View::Item("item-7".into()),
            View::Folders,
            View::Pin,
            View::Alias,
        ] {
            desk.show(view);
            desk.sure = Some("folder-0".into());
            desk.draft.password = crate::vault::generate().unwrap();
            let sample = sample(std::mem::take(&mut desk));
            for w in [600, 1000] {
                let sheet = page(&sample, w);
                // What a field holds is never drawn as text.
                let secret = sample.vault.as_ref().unwrap().draft.password.to_string();
                assert!(!texts(&sheet.items).contains(&secret));
            }
            desk = sample.vault.unwrap();
        }
    }

    #[test]
    fn every_kind_can_be_edited() {
        let mut desk = open();
        let vault = desk.vault().unwrap().clone();
        for id in ["item-0", "item-4", "item-6", "item-7"] {
            let (entry, raw) = (vault.entry(id).unwrap(), vault.raw(id).unwrap());
            desk.show(View::Edit(Some(id.into())));
            desk.draft = Draft::of(entry, raw, vault.keys()).unwrap();
            for clear in [false, true] {
                desk.clear = clear;
                let sample = sample(std::mem::take(&mut desk));
                for w in [600, 1000] {
                    let sheet = page(&sample, w);
                    let bare = sheet.items.iter().any(|item| {
                        matches!(item, Item::Entry(_, entry) if !entry.hidden
                            && ["4111111111111111", "made-up-password", "made-up-field"].contains(&entry.text.as_str()))
                    });
                    assert_eq!(bare, clear && matches!(id, "item-0" | "item-6"), "{id}");
                }
                desk = sample.vault.unwrap();
            }
        }
        for kind in What::EDITABLE {
            desk.show(View::Edit(None));
            desk.draft = Draft::new(kind);
            for kind in [Custom::TEXT, Custom::HIDDEN, Custom::BOOLEAN, 3] {
                desk.draft.fields.push(Custom::new(kind));
            }
            let sample = sample(std::mem::take(&mut desk));
            page(&sample, 600);
            desk = sample.vault.unwrap();
        }
    }

    #[test]
    fn a_locked_vault_asks_for_the_quickest_proof() {
        let mut vault = made_up::some().unwrap();
        vault.set_pin(Some("2580")).unwrap();
        let mut desk = Desk::new(true);
        desk.pin = vault.pin.clone();
        let mut sample = sample(desk);
        sample.session.passwords.hello = true;
        for master in [false, true] {
            sample.vault.as_mut().unwrap().master = master;
            let panel = key_panel(&sample.status(), looks()[0].panel(), &measure);
            assert_fits(&panel.items, panel.w, panel.h);
            for sheet in [page(&sample, 600), panel] {
                let has = |field| {
                    let wanted = Field::Vault(field);
                    let is = |i: &Item| matches!(i, Item::Entry(_, e) if e.field == wanted);
                    sheet.items.iter().any(is)
                };
                assert_eq!(has(VaultField::Pin), !master);
                assert_eq!(has(VaultField::Master), master);
            }
        }
    }

    #[test]
    fn the_panel_offers_the_logins_of_the_site() {
        let mut sample = sample(open());
        let id = sample.session.active;
        let tab = sample.session.tabs.iter_mut().find(|t| t.id == id).unwrap();
        tab.url = "https://shop.example/login".into();
        let sheet = key_panel(&sample.status(), looks()[1].panel(), &measure);
        let wanted = act(VaultAct::Fill(Some("item-0".into())));
        let offered = |i: &Item| matches!(i, Item::Press(_, press) if press.command == wanted);
        assert!(sheet.items.iter().any(offered));
        for update in [None, Some("item-0".to_owned())] {
            let login = crate::vault::Offer {
                site: "https://shop.example".into(),
                user: "jo@example.com".into(),
                password: Default::default(),
                update,
            };
            let sheet = offer(&login, looks()[1].panel(), &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
        }
    }
}
