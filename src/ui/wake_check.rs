//! Compiled only for the loopback integration build. It sleeps and wakes real
//! pages through the same commands as the native controls. `qa/wake-check.py`
//! checks what the pages report. A stalled step keeps its title for diagnosis.
use super::*;

const FIRST: Id = 1;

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
        Ok("wake") => schedule(0, 200),
        Ok("wake-restart") => schedule(20, 200),
        _ => {}
    }
}

fn tick(shell: &mut Shell, phase: u32) {
    use Command::*;
    let marker = |label: String| {
        shell
            .window
            .set_title(Some(&CefString::from(label.as_str())))
    };
    marker(format!("Wake step {phase}"));
    if shell.live.values().any(|p| p.loading) || !shell.retiring.is_empty() {
        schedule(phase, 50);
        return;
    }
    let active = shell.session.active;
    let kept = shell.asleep.contains_key(&FIRST) && !shell.live.contains_key(&FIRST);
    let page = |name: &str| format!("{}/{name}", shell.start.trim_end_matches("/start"));
    let at = |name: &str| shell.session.active().url == page(name);
    // Pages report 700 ms after loading. Leave each one on screen for a second.
    let (commands, next, delay) = match phase {
        0 if at("start") => (vec![Go(page("long"))], 1, 200),
        1 if at("long") => (vec![], 2, 1000),
        2 => (vec![New], 3, 1000),
        3 if active != FIRST => (vec![Select(FIRST), Active(TabAct::Sleep)], 4, 200),
        4 if kept => (vec![], 5, 300),
        5 => (vec![Select(FIRST)], 6, 200),
        6 if at("long") && !kept => (vec![], 7, 1000),
        7 => (vec![Back], 8, 300),
        8 if at("start") => (vec![], 9, 800),
        9 => (vec![Forward], 10, 300),
        10 if at("long") => (vec![Go(page("submit"))], 11, 400),
        // A submitted form must stay loaded, even after an explicit request.
        11 if at("submitted") => (vec![Active(TabAct::Sleep)], 12, 400),
        12 if active == FIRST && !kept => (vec![Go(page("long?again"))], 13, 300),
        13 if at("long?again") => (vec![], 14, 1000),
        14 => (vec![Active(TabAct::Sleep)], 15, 200),
        15 if kept => (vec![CloseWindow], 16, 1000),
        // Second launch: only the position survives, from the saved session.
        20 if active != FIRST => (vec![Select(FIRST)], 21, 200),
        21 if at("long?again") => (vec![], 22, 1000),
        22 => (vec![CloseWindow], 16, 1000),
        _ => {
            schedule(phase, 50);
            return;
        }
    };
    for cmd in commands {
        shell.apply(cmd);
    }
    schedule(next, delay);
}
