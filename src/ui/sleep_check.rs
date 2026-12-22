//! Compiled only for the loopback integration build. Opens one tab for each
//! case of `qa/sleep-check.py`, leaves them, and tells its server which ones
//! went to sleep by themselves. Then every sleeping tab must load again.
use super::*;

#[derive(Clone, Copy)]
enum Step {
    Open(usize),
    Act(usize),
    /// Rounds left.
    Leave(u32),
    Wake(usize, u32),
    Finish,
}

wrap_task! {
    struct Next { step: Step }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|state| {
                if let Some(shell) = state && !EXIT.get() {
                    advance(shell, self.step);
                }
            });
        }
    }
}

fn schedule(step: Step, delay: i64) {
    post_delayed_task(ThreadId::UI, Some(&mut Next::new(step)), delay);
}

fn number(name: &str, default: u32) -> u32 {
    let value = std::env::var(name).ok();
    value.and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn cases() -> Vec<String> {
    let list = std::env::var("COEUR_BROWSER_SLEEP_CASES").unwrap_or_default();
    list.split(',').map(str::to_owned).collect()
}

pub(super) fn start() {
    if std::env::var("COEUR_BROWSER_TAB_SMOKE").as_deref() == Ok("sleep") {
        schedule(Step::Open(0), 500);
    }
}

fn advance(shell: &mut Shell, step: Step) {
    let title = |text: &str| shell.window.set_title(Some(&CefString::from(text)));
    if shell.live.values().any(|p| p.loading) || !shell.retiring.is_empty() {
        for (id, page) in shell.live.iter().filter(|(_, p)| p.loading) {
            let engine = page.view.browser().map(|b| b.is_loading());
            title(&format!(
                "Waiting for tab {id} engine {engine:?} asked {:?}",
                page.reloading
            ));
        }
        schedule(step, 50);
        return;
    }
    let cases = cases();
    let base = shell.start.trim_end_matches("/start").to_owned();
    match step {
        Step::Open(index) => {
            let Some(case) = cases.get(index) else {
                shell.apply(Command::Select(1));
                let wait = i64::from(number("COEUR_BROWSER_SLEEP_WAIT", 20_000));
                schedule(Step::Leave(number("COEUR_BROWSER_SLEEP_ROUNDS", 1)), wait);
                return;
            };
            let case = case.trim_end_matches('!');
            title(&format!("Open {case}"));
            let address = if case.starts_with("notify") {
                // Another site, so its permission does not cover the others.
                let origin = base.replace("127.0.0.1", "localhost");
                shell
                    .session
                    .remember(&origin, &[core::Permission::Notifications], true);
                format!("{origin}/{case}")
            } else {
                format!("{base}/{case}")
            };
            shell.apply(Command::OpenSaved(address));
            if case.starts_with("kept") {
                shell.apply(Command::Active(TabAct::KeepAwake));
            }
            schedule(Step::Act(index), 300);
        }
        Step::Act(index) => {
            // The same user activation as a click, without touching the mouse.
            let host = shell.live.get(&shell.session.active);
            if cases[index].ends_with('!')
                && let Some(host) = host.and_then(|p| p.view.browser()?.host())
                && let Some(parameters) = dictionary_value_create()
            {
                let set = |key: &str, value: &str| {
                    parameters.set_string(Some(&key.into()), Some(&value.into()))
                };
                set("expression", "act()");
                parameters.set_bool(Some(&"userGesture".into()), 1);
                host.execute_dev_tools_method(
                    0,
                    Some(&"Runtime.evaluate".into()),
                    Some(&mut parameters.clone()),
                );
            }
            schedule(Step::Open(index + 1), 400);
        }
        Step::Leave(rounds) => {
            let asleep: Vec<_> = shell
                .session
                .tabs
                .iter()
                .filter(|t| shell.resources.sleeping.contains_key(&t.id))
                .filter_map(|t| t.url.rsplit('/').next())
                .collect();
            let report = format!("{}?round={rounds}&asleep={}", shell.start, asleep.join(","));
            shell.apply(Command::Go(report));
            schedule(Step::Wake(0, rounds), 300);
        }
        Step::Wake(index, rounds) => {
            let Some(tab) = shell.session.tabs.get(index) else {
                shell.apply(Command::Select(1));
                if rounds > 1 {
                    let wait = i64::from(number("COEUR_BROWSER_SLEEP_WAIT", 20_000));
                    schedule(Step::Leave(rounds - 1), wait);
                } else {
                    schedule(Step::Finish, 500);
                }
                return;
            };
            if shell.resources.sleeping.contains_key(&tab.id) {
                title(&format!("Wake {index}"));
                shell.apply(Command::Select(tab.id));
                schedule(Step::Wake(index + 1, rounds), 60);
            } else {
                schedule(Step::Wake(index + 1, rounds), 0);
            }
        }
        Step::Finish => {
            // Closing would ask about the pages with unsaved changes.
            for page in shell.live.values() {
                if let Some(frame) = page.view.browser().and_then(|b| b.main_frame()) {
                    frame.execute_java_script(Some(&"window.saved = true".into()), None, 0);
                }
            }
            shell.apply(Command::CloseWindow);
        }
    }
}
