//! Compiled only for the loopback integration build. Uses the password module as
//! a person would, with the made-up account of `qa/passwords-check.py`, which
//! checks what the server and the pages received.
use super::*;
use crate::{
    core::{Field, Module, Page, VaultAct, VaultField},
    vault::{Desk, Stage, View},
};

const MASTER: &str = "made-up master 1";

wrap_task! {
    struct Step { phase: u32 }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|state| {
                if let Some(shell) = state && !EXIT.get() {
                    tick(shell, self.phase);
                }
            });
        }
    }
}

fn schedule(phase: u32, delay: i64) {
    post_delayed_task(ThreadId::UI, Some(&mut Step::new(phase)), delay);
}

pub(super) fn start() {
    match std::env::var("COEUR_BROWSER_TAB_SMOKE").as_deref() {
        Ok("passwords") => schedule(0, 1500),
        Ok("passwords-restart") => schedule(100, 1500),
        // Unlocks, then leaves the browser at rest.
        Ok("passwords-rest") => schedule(200, 1500),
        _ => {}
    }
}

fn tick(shell: &mut Shell, phase: u32) {
    use Command::*;
    use VaultField as F;
    let act = Command::Vault;
    let base = shell.start.trim_end_matches("/start").to_owned();
    let other = base.replace("127.0.0.1", "localhost");
    let go = |path: &str| Go(format!("{base}/{path}"));
    let typed = |field, text: &str| Typed(Field::Vault(field), text.to_owned());
    let secret = |shell: &Shell, field, text| shell.controls.write(Field::Vault(field), text);
    let loaded = shell
        .live
        .get(&shell.session.active)
        .is_some_and(|page| !page.loading);
    let title = shell.session.active().title.clone();
    let nothing = Desk::default();
    let desk = shell.desk.as_ref().unwrap_or(&nothing);
    let on = shell.desk.is_some();
    let idle = !desk.busy;
    let count = desk.vault().map_or(0, |vault| vault.entries.len());
    let said = |text: &str| desk.trouble.as_ref().is_some_and(|t| t.contains(text));
    let told = |text: &str| {
        let toast = shell.open.toast.as_ref();
        toast.is_some_and(|toast| toast.text.contains(text))
    };
    let find = |name: &str| {
        let entries = desk.vault().into_iter().flat_map(|vault| &vault.entries);
        entries
            .clone()
            .find(|e| e.name == name)
            .map(|e| e.id.clone())
    };
    let new = find("Typed by hand").unwrap_or_default();
    let second = desk.vault().and_then(|vault| {
        let mut entries = vault.entries.iter();
        entries.find(|entry| entry.user == "ana@example.com")
    });
    let second = second.map(|e| e.id.clone()).unwrap_or_default();
    let locked = matches!(desk.stage, Stage::Locked);
    let (commands, delay) = match phase {
        // The module does nothing before it is added.
        0 if loaded && !on => (vec![go("login?refused")], 4000),
        1 if loaded => (vec![go("control?before")], 500),
        2 if title == "Done" => (vec![AddPasswords], 300),
        3 if on => (
            vec![
                act(VaultAct::Server(2)),
                typed(F::Server, &format!("{base}/vault")),
                typed(F::Email, "Jo@example.com"),
            ],
            300,
        ),
        4 => {
            secret(shell, F::Master, "not the master");
            (vec![act(VaultAct::SignIn)], 100)
        }
        5 if idle && said("incorrect") => {
            secret(shell, F::Master, MASTER);
            (vec![Enter(Field::Vault(F::Master), false)], 100)
        }
        6 if idle && matches!(desk.stage, Stage::Code(_)) => {
            secret(shell, F::Code, "123 456");
            (vec![act(VaultAct::Prove)], 100)
        }
        // A form fills itself in, and only on its own site.
        7 if idle && count == 301 => (vec![go("login?stored")], 500),
        8 if title == "Filled" => (vec![Go(format!("{other}/login?taken"))], 4000),
        9 if loaded => (vec![Go(format!("{other}/frame"))], 4000),
        // What the user sends is offered for saving.
        10 if loaded => (vec![go("login?new")], 500),
        11 if title == "Welcome" && desk.offer.is_some() => (vec![act(VaultAct::Keep)], 100),
        12 if idle && count == 302 && told("Password saved") => (vec![go("login?changed")], 500),
        13 if title == "Welcome"
            && desk.offer.as_ref().is_some_and(|(_, o)| o.update.is_some()) =>
        {
            (vec![act(VaultAct::Keep)], 100)
        }
        // With two logins for the site, the user chooses.
        14 if idle && count == 302 && desk.offer.is_none() => (vec![go("login?hand")], 2500),
        15 if loaded => (vec![act(VaultAct::Fill(find("Made-up site")))], 300),
        // By hand, then shared, then to the bin and back.
        16 if title == "Filled" => (vec![OpenPage(Page::Passwords), act(VaultAct::New)], 300),
        17 => {
            secret(shell, F::Password, "typed-secret-4");
            let fields = vec![
                typed(F::Name, "Typed by hand"),
                typed(F::User, "jo"),
                typed(F::Site, "https://typed.example"),
                act(VaultAct::Save),
            ];
            (fields, 100)
        }
        18 if idle && desk.view == View::Item(new.clone()) => {
            (vec![act(VaultAct::Show(View::Share(new)))], 300)
        }
        19 => {
            let place = desk.vault().and_then(|vault| vault.places().pop());
            let share = place.map(|place| act(VaultAct::Share(new, place)));
            (share.into_iter().collect(), 100)
        }
        20 if idle && told("Shared") => (vec![act(VaultAct::Bin(new))], 100),
        21 if idle && count == 302 => {
            let undo = shell.open.toast.as_ref().and_then(|t| t.action.clone());
            (undo.map(|(_, command)| command).into_iter().collect(), 100)
        }
        22 if idle && count == 303 => (vec![go("control?remote")], 500),
        23 if title == "Done" => (vec![act(VaultAct::Sync)], 100),
        24 if idle && count == 304 => (vec![act(VaultAct::Bin(second))], 100),
        25 if idle && count == 303 => (vec![act(VaultAct::Lock), go("login?again")], 500),
        // Locked, and without the server.
        26 if locked && told("Unlock your passwords") => {
            (vec![go("control?stop"), Show(Popup::Passwords)], 700)
        }
        27 if title == "Done" => {
            secret(shell, F::Master, "wrong");
            (vec![act(VaultAct::Unlock)], 100)
        }
        28 if idle && locked && said("not the master password") => {
            secret(shell, F::Master, MASTER);
            (vec![act(VaultAct::Unlock)], 100)
        }
        29 if idle && count == 303 => (vec![act(VaultAct::Sync)], 100),
        30 if idle && count == 303 && said("cannot be reached") => {
            (vec![Dismiss, act(VaultAct::Lock), go("control?back")], 700)
        }
        // The page gets its password once the vault opens.
        31 if title == "Done" => (vec![go("login?again")], 1500),
        32 if loaded && locked => (vec![Show(Popup::Passwords)], 300),
        33 => {
            secret(shell, F::Master, MASTER);
            (vec![Enter(Field::Vault(F::Master), false)], 100)
        }
        34 if idle && title == "Filled" => {
            let off = ToggleModule(Module::Passwords);
            (vec![off, go("control?off")], 500)
        }
        35 if title == "Done" && !on => (vec![go("login?off")], 4000),
        36 if loaded => (vec![ToggleModule(Module::Passwords)], 300),
        37 if locked => (vec![CloseWindow], 5000),

        100 | 200 if loaded && locked => (vec![act(VaultAct::Fill(None))], 300),
        101 | 201 => {
            secret(shell, F::Master, MASTER);
            (vec![act(VaultAct::Unlock)], 100)
        }
        102 if idle && count == 303 => (vec![Dismiss, go("login?restart")], 500),
        103 if title == "Filled" => (vec![CloseWindow], 5000),
        202 if idle && count == 303 => (vec![Dismiss], 100),
        203 => {
            shell.window.set_title(Some(&CefString::from("At rest")));
            return;
        }
        _ => {
            // What a failed run stopped at.
            if let Some(profile) = crate::profile_path() {
                let state = format!("{phase}: {title:?}, {count} items, {:?}", desk.trouble);
                let _ = std::fs::write(profile.join("passwords-step.txt"), state);
            }
            schedule(phase, 100);
            return;
        }
    };
    for command in commands {
        shell.apply(command);
    }
    schedule(phase + 1, delay);
}
