//! Compiled only for the loopback integration build. This driver runs the same
//! commands as the native controls and waits for real CEF callbacks.
use super::*;

thread_local! { static CYCLE: Cell<u32> = const { Cell::new(1) }; }
// The first tab survives all three batches of nine new tabs.
const REOPENED: Id = 20;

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
    if std::env::var("COEUR_BROWSER_TAB_SMOKE").as_deref() == Ok("1") {
        schedule(0, 200);
    }
}

fn tick(shell: &mut Shell, phase: u32) {
    use Command::*;
    let n = shell.session.tabs.len();
    let active = shell.session.active;
    let url = &shell.session.active().url;
    let Some(page) = shell.live.get(&active) else {
        return;
    };
    if page.loading
        || !shell.retiring.is_empty()
        || shell.live.values().any(|p| p.view.browser().is_none())
    {
        schedule(phase, 100);
        return;
    }
    let marker = |label: &str| shell.window.set_title(Some(&CefString::from(label)));
    let ready = shell.session.active().title == "Browser smoke fixture";
    let (cmd, next) = match phase {
        0 if ready && n == 1 && active == 1 => (Go(format!("{}/second", shell.start)), 1),
        1 if url.ends_with("/second") && page.back => (Back, 2),
        2 if url == &shell.start && page.forward => (Forward, 3),
        3 if url.ends_with("/second") => (Back, 4),
        4 if ready && url == &shell.start && n < 10 => (New, 4),
        4 if ready
            && n == 10
            && shell.live.len() == 10
            && shell
                .session
                .tabs
                .iter()
                .all(|t| t.title == "Browser smoke fixture") =>
        {
            marker(&format!("Ten loaded {}", CYCLE.get()));
            schedule(5, 2000);
            return;
        }
        5 if n > 1 => (Close, 5),
        5 if n == 1 && shell.live.len() == 1 => {
            marker(&format!("One remaining {}", CYCLE.get()));
            schedule(6, 2000);
            return;
        }
        6 if CYCLE.get() < 3 => {
            CYCLE.set(CYCLE.get() + 1);
            (New, 4)
        }
        6 => (Reopen, 7),
        7 if ready && n == 2 && active == REOPENED && shell.live.len() == 2 => {
            (Go(format!("{}#restored", shell.start)), 8)
        }
        8 if url.ends_with("#restored") => {
            marker("Save two");
            schedule(9, 1200);
            return;
        }
        9 => {
            marker("Closing");
            shell.window.close();
            return;
        }
        0 if ready
            && n == 2
            && active == REOPENED
            && url.ends_with("#restored")
            && shell.live.len() == 1 =>
        {
            (Select(1), 10)
        }
        10 if ready && active == 1 && shell.live.len() == 2 => (Next, 11),
        11 if active == REOPENED && url.ends_with("#restored") => (Close, 12),
        12 if n == 1 && active == 1 && shell.live.len() == 1 => {
            marker("Restore verified");
            schedule(13, 1200);
            return;
        }
        13 => {
            marker("Closing");
            shell.apply(Close);
            return;
        }
        _ => {
            marker(&format!(
                "Waiting {phase} tabs {n} live {}",
                shell.live.len()
            ));
            schedule(phase, 100);
            return;
        }
    };
    marker("Running");
    shell.apply(cmd);
    schedule(next, 120);
}
