//! Compiled only for the loopback integration build. Switches blocking per
//! site and everywhere. `qa/blocking-check.py` checks what the pages load.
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
        // The rules load beside the first page.
        Ok("blocking") => schedule(0, 2000),
        Ok("blocking-restart") => schedule(30, 2000),
        _ => {}
    }
}

fn tick(shell: &mut Shell, phase: u32) {
    use Command::*;
    shell.window.set_title(Some(&CefString::from(
        format!(
            "Blocking step {phase}, blocked {}",
            engine::blocked_count(shell.session.active)
        )
        .as_str(),
    )));
    let base = shell.start.trim_end_matches("/start").to_owned();
    let other = base.replace("127.0.0.1", "localhost");
    let page = |name: &str| Go(format!("{base}/page?{name}"));
    let ready = shell
        .live
        .get(&shell.session.active)
        .is_some_and(|p| !p.loading);
    let blocked = engine::blocked_count(shell.session.active);
    let (commands, next, delay) = match phase {
        0 | 30 if ready => (vec![page("on")], phase + 1, 1500),
        // At least three, as Chromium can ask again for a preloaded script:
        // a script, a redirected script and a script in a frame.
        1 if ready && blocked >= 3 => (vec![ToggleAds], 2, 1500),
        2 if ready && blocked == 0 => (vec![page("site-allowed")], 3, 1500),
        3 if ready && blocked == 0 => (vec![Go(format!("{other}/page?other-site"))], 4, 1500),
        4 if ready && blocked >= 3 => (vec![ToggleModule(core::Module::Ads)], 5, 1500),
        5 if ready && blocked == 0 => (vec![Go(format!("{other}/page?all-off"))], 6, 1500),
        6 if ready && blocked == 0 => (vec![ToggleModule(core::Module::Ads)], 7, 1500),
        // The rules come back before the page does. An address the user opens is
        // never blocked.
        7 if ready && blocked >= 3 => (vec![Go(format!("{other}/ad_header.js?opened"))], 8, 1500),
        8 | 31 if ready => (vec![CloseWindow], 99, 1000),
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
