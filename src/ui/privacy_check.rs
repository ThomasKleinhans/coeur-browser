//! Compiled only for the loopback integration build. Answers real permission
//! requests and erases real site data. `qa/privacy-check.py` checks what the
//! pages observe. The window title shows the step for diagnosis.
use super::*;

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
        Ok("privacy") => schedule(0, 500),
        Ok("privacy-restart") => schedule(30, 500),
        _ => {}
    }
}

fn tick(shell: &mut Shell, phase: u32) {
    use Command::*;
    shell.window.set_title(Some(&CefString::from(
        format!("Privacy step {phase}").as_str(),
    )));
    let base = shell.start.trim_end_matches("/start").to_owned();
    let page = |name: &str| Go(format!("{base}/{name}"));
    let live = shell.live.get(&shell.session.active);
    let ready = live.is_some_and(|p| !p.loading);
    let asked = live.is_some_and(|p| p.request.is_some());
    let rules = shell.session.permissions.len();
    let (commands, next, delay) = match phase {
        0 if ready => (vec![page("ask?location-1")], 1, 100),
        1 if asked => (vec![], 2, 700),
        2 => (vec![Permission(Answer::Block)], 3, 500),
        // The stored answer applies without a question.
        3 if rules == 1 && !asked => (vec![page("ask?location-2")], 4, 1000),
        4 if !asked => (vec![ResetSite, page("ask?location-3")], 5, 100),
        5 if asked && rules == 0 => (vec![], 6, 700),
        6 => (vec![Permission(Answer::Dismiss)], 7, 500),
        7 if rules == 0 && !asked => (vec![page("ask?notifications")], 8, 50),
        // A click that lands as the question appears grants nothing.
        8 if asked => (vec![Permission(Answer::Allow)], 9, 700),
        9 if asked && rules == 0 => (vec![Permission(Answer::Allow)], 10, 500),
        10 if rules == 1 => (vec![page("ask?location-4")], 11, 100),
        // Leaving the page withdraws its question.
        11 if asked => (vec![page("store")], 12, 800),
        // Asking is not enough to erase.
        12 if ready && !asked => (vec![Show(Popup::Erase), page("read?kept")], 13, 1000),
        13 if ready => (vec![EraseAll(true), Erase], 14, 800),
        14 if rules == 0 && shell.session.history.is_empty() => {
            (vec![page("read?erased")], 15, 1000)
        }
        15 | 31 if ready => (vec![CloseWindow], 99, 1000),
        30 if ready => (vec![page("read?restarted")], 31, 1000),
        _ => {
            schedule(phase, 30);
            return;
        }
    };
    for cmd in commands {
        shell.apply(cmd);
    }
    schedule(next, delay);
}
