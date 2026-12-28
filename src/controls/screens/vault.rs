//! Pages and panels of the password module. A password is written here only when
//! the user asked to see it.
use super::pages::{BATCH, column, heading, matcher};
use super::*;
use crate::vault::{Entry as Login, Proof, Stage, View};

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
        let look = self.scene.look;
        let used: i32 = buttons
            .iter()
            .map(|(label, _)| self.scene.button_width(label, Kind::Plain) + 8)
            .sum();
        let hidden = match field {
            VaultField::Master => true,
            VaultField::Password => !self.desk.clear,
            _ => false,
        };
        // Only what is typed in a secret field is known, not when.
        let fresh = if Field::Vault(field).secret() {
            self.desk.fresh
        } else {
            0
        };
        self.scene.entry(
            area(self.x, self.y, self.w - used, 38),
            None,
            Entry {
                field: Field::Vault(field),
                hint: name,
                text: text.to_owned(),
                select: false,
                fill: look.field,
                large: false,
                hidden,
                fresh,
            },
        );
        let mut x = self.x + self.w - used + 8;
        for (label, command) in buttons {
            x += self
                .scene
                .button((x, self.y + 2, 34), label, Kind::Plain, None, command)
                + 8;
        }
        self.y += 38 + 16;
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
                    (_, View::Item(id)) => item(&mut flow, id),
                    (_, View::Edit(id)) => edit(&mut flow, id.as_deref()),
                    (_, View::Share(id)) => share(&mut flow, id),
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
    flow.field(VaultField::Master, "Master password", "", vec![]);
    flow.buttons(vec![
        (
            busy(desk, "Unlock", "Unlocking…"),
            Kind::Main,
            act(VaultAct::Unlock),
        ),
        ("Sign in again", Kind::Quiet, act(VaultAct::SignInAgain)),
    ]);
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
    let shows = matcher(&status.open.filter);
    let found: Vec<&Login> = vault
        .entries
        .iter()
        .filter(|entry| {
            let site = entry.sites.first().map_or("", |site| &site.url);
            shows(&entry.name, &format!("{} {site}", entry.user))
        })
        .collect();
    if found.is_empty() {
        let text = if vault.entries.is_empty() {
            "No passwords yet. To bring those of LastPass or of another manager, use the import page of Bitwarden, then press Sync here."
        } else {
            "No password matches."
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
            crate::vault::Kind::Login => crate::core::clean_label(&entry.user, 120),
            other => other.name().to_owned(),
        },
        note: if entry.org.is_some() {
            "Shared".to_owned()
        } else {
            String::new()
        },
        font: Font::Medium,
        radius: 8.0,
        ..Line::default()
    }
}

fn item(flow: &mut Flow, id: &str) {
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
    flow.y += 20;
    let mut buttons = Vec::new();
    if entry.edit && entry.reveal && entry.kind.editable() {
        buttons.push(("Edit", Kind::Main, show(View::Edit(Some(id.to_owned())))));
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
        flow.note("Coeur shows this item but changes only logins. Use Bitwarden to change it.");
    }
    if detail.attachments {
        flow.note("This item has files. Open it in Bitwarden to see them.");
    }
}

fn edit(flow: &mut Flow, id: Option<&str>) {
    let desk = flow.desk;
    let draft = &desk.draft;
    let back = id.map_or(View::List, |id| View::Item(id.to_owned()));
    flow.title(if id.is_some() {
        "Edit the login"
    } else {
        "New login"
    });
    flow.field(VaultField::Site, "Website", &draft.site, vec![]);
    flow.field(VaultField::Name, "Name", &draft.name, vec![]);
    flow.field(VaultField::User, "Username or email", &draft.user, vec![]);
    let shown = if desk.clear { "Hide" } else { "Show" };
    flow.field(
        VaultField::Password,
        "Password",
        &draft.password,
        vec![
            (shown, act(VaultAct::ShowTyped)),
            ("Generate", act(VaultAct::Generate)),
        ],
    );
    // The field has one line, and would lose the others.
    if draft.notes.contains('\n') {
        flow.note("The notes have several lines. Change them in Bitwarden.");
    } else {
        flow.field(VaultField::Notes, "Notes", &draft.notes, vec![]);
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
            y += master(&mut scene, desk, y, W, "Unlock", VaultAct::Unlock);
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

/// Field for the master password with its button. Returns the height used.
fn master(scene: &mut Scene, desk: &Desk, top: i32, w: i32, label: &str, go: VaultAct) -> i32 {
    let look = scene.look;
    scene.entry(
        area(16, top, w - 32, 38),
        None,
        Entry {
            field: Field::Vault(VaultField::Master),
            hint: "Master password",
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
        ] {
            desk.show(view);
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
