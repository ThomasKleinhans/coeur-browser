//! Compiled only for the loopback integration build. Opens normal and private
//! tabs on one site. `qa/private-check.py` compares what each of them can read
//! and searches the profile for traces.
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
        Ok("private") => schedule(0, 500),
        Ok("private-restart") => schedule(20, 1500),
        Ok("private-killed") => schedule(30, 500),
        _ => {}
    }
}

fn tick(shell: &mut Shell, phase: u32) {
    use Command::*;
    shell.window.set_title(Some(&CefString::from(
        format!("Private step {phase}").as_str(),
    )));
    let base = shell.start.trim_end_matches("/start").to_owned();
    let page = |name: &str| format!("{base}/mark?{name}");
    let active = shell.session.active;
    // A private tab has no page before its first address.
    let empty = shell.session.active().url.is_empty();
    let ready = shell.live.get(&active).map_or(empty, |p| !p.loading);
    let private: Vec<_> = shell
        .session
        .tabs
        .iter()
        .filter(|t| t.private)
        .map(|t| t.id)
        .collect();
    let normal = shell.session.tabs.iter().find(|t| !t.private).map(|t| t.id);
    let (commands, next) = match phase {
        0 if ready => (vec![Go(page("normal-1"))], 1),
        1 | 3 | 7 | 30 if ready => (vec![NewPrivate], phase + 1),
        2 if ready => (vec![Go(page("private-1"))], 3),
        4 if ready => (vec![Go(page("private-2"))], 5),
        5 if ready => {
            // What a link that opens a new tab sends.
            shell.receive(active, Event::Popup(page("private-3")));
            // Chromium remembers the zoom of each site.
            (vec![Zoom(core::Zoom::In)], 6)
        }
        6 if ready && private.len() == 3 => {
            let mut commands: Vec<_> = normal.map(Select).into_iter().collect();
            commands.push(Go(page("normal-2")));
            commands.extend(private.into_iter().map(CloseTab));
            (commands, 7)
        }
        8 if ready && private.len() == 1 => (vec![Go(page("private-4"))], 9),
        9 if ready => (vec![CloseWindow], 99),
        20 if ready => (vec![Zoom(core::Zoom::In), CloseWindow], 99),
        // The script ends the process here.
        31 if ready => (vec![Go(page("private-5"))], 98),
        _ => {
            schedule(phase, 30);
            return;
        }
    };
    for cmd in commands {
        shell.apply(cmd);
    }
    schedule(next, 2500);
}
