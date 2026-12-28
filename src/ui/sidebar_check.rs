//! Compiled only for the loopback integration build. `qa/sidebar-check.py` sends
//! the clicks. This part runs the commands it leaves in a file of the test
//! profile, and writes there what the sidebar holds.
use super::*;

wrap_task! {
    struct Step {}
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|state| {
                if let Some(shell) = state && !EXIT.get() {
                    tick(shell);
                }
            });
        }
    }
}

pub(super) fn start() {
    if std::env::var("COEUR_BROWSER_TAB_SMOKE").as_deref() == Ok("sidebar") {
        post_delayed_task(ThreadId::UI, Some(&mut Step::new()), 100);
    }
}

fn tick(shell: &mut Shell) {
    let Some(profile) = crate::profile_path() else {
        return;
    };
    let order = profile.join("order.txt");
    let text = std::fs::read_to_string(&order).unwrap_or_default();
    if !text.is_empty() {
        let _ = std::fs::remove_file(&order);
        let (name, value) = text.split_once(' ').unwrap_or((&text, ""));
        let command = match name {
            "open" => Command::OpenSaved(value.to_owned()),
            "go" => Command::Go(value.to_owned()),
            "star" => Command::Active(TabAct::Favourite),
            "sleep" => Command::Tab(value.parse().unwrap_or(0), TabAct::Sleep),
            "private" => Command::NewPrivate,
            "new" => Command::New,
            "find" => Command::Find,
            "workspace" => Command::Workspace(value.parse().unwrap_or(0)),
            "create" => {
                shell.session.add_workspace("Work", 1);
                Command::Dismiss
            }
            _ => Command::CloseWindow,
        };
        shell.apply(command);
    }
    let session = &shell.session;
    let tabs: Vec<_> = session
        .tabs
        .iter()
        .map(|tab| {
            serde_json::json!({
                "id": tab.id,
                "url": tab.url,
                "favourite": tab.favorite,
                "workspace": tab.workspace,
                "loaded": shell.live.get(&tab.id).is_some_and(|page| !page.loading),
                "icon": shell.tab_item(tab).icon.is_some(),
            })
        })
        .collect();
    // From the corner of the window: screen coordinates differ between displays.
    let window = shell.window.bounds_in_screen();
    let places: serde_json::Map<_, _> = shell
        .controls
        .places(session)
        .into_iter()
        .map(|(name, r)| {
            (
                name,
                serde_json::json!([r.x - window.x, r.y - window.y, r.width, r.height]),
            )
        })
        .collect();
    let state = serde_json::json!({
        "active": session.active,
        "workspace": session.current_workspace(),
        "listed": session.workspace_tabs().map(|tab| tab.id).collect::<Vec<_>>(),
        "address": shell.open.popup == Some(Popup::Address),
        "tabs": tabs,
        "places": places,
        "done": text,
    });
    // The reader never sees half a file.
    let part = profile.join("state.part");
    if std::fs::write(&part, state.to_string()).is_ok() {
        let _ = std::fs::rename(&part, profile.join("state.json"));
    }
    post_delayed_task(ThreadId::UI, Some(&mut Step::new()), 100);
}
