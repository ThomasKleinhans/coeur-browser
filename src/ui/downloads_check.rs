//! Compiled only for the loopback integration build. Drives real transfers and
//! the close confirmation. `qa/downloads-check.py` serves the files and checks
//! the folder. The window title shows the step for diagnosis.
use super::*;

wrap_task! {
    struct Step { phase: u32, seen: u64 }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|state| {
                if let Some(shell) = state && !EXIT.get() {
                    tick(shell, self.phase, self.seen);
                }
            });
        }
    }
}

fn schedule(phase: u32, seen: u64, delay: i64) {
    post_delayed_task(ThreadId::UI, Some(&mut Step::new(phase, seen)), delay);
}

pub(super) fn start() {
    if std::env::var("COEUR_BROWSER_TAB_SMOKE").as_deref() == Ok("downloads") {
        schedule(0, 0, 500);
    }
}

fn tick(shell: &mut Shell, phase: u32, seen: u64) {
    use Command::*;
    let latest = shell.downloads.visible().max_by_key(|d| d.id).cloned();
    let summary = latest.as_ref().map(Download::state).unwrap_or_default();
    shell.window.set_title(Some(&CefString::from(
        format!("Download step {phase}: {summary}").as_str(),
    )));
    let page = |name: &str| Go(format!("{}/{name}", shell.start.trim_end_matches("/start")));
    let progress = latest.as_ref().map(|d| &d.progress);
    let running = progress == Some(&Progress::Active);
    let received = latest.as_ref().map_or(0, |d| d.received);
    let id = latest.as_ref().map_or(0, |d| d.id);
    let tab = shell.session.active;
    let (commands, next) = match phase {
        0 => (vec![Show(Popup::Downloads), page("get?fast")], 1),
        1 if progress == Some(&Progress::Done) => (vec![page("get?slow")], 2),
        // A tab that is downloading must not sleep.
        2 if running && received > 0 => (vec![New, Select(tab), Active(TabAct::Sleep)], 3),
        3 if running && !shell.asleep.contains_key(&tab) => (vec![CloseTab(tab)], 4),
        // The first request only warns. The second one cancels the transfer.
        4 if running && shell.live.contains_key(&tab) && received > seen => {
            (vec![CloseTab(tab)], 10)
        }
        10 if progress == Some(&Progress::Canceled) && !shell.live.contains_key(&seen) => {
            (vec![page("get?slow")], 11)
        }
        11 if running => (vec![CancelDownload(id)], 5),
        5 if progress == Some(&Progress::Canceled) => (vec![page("get?broken")], 6),
        6 if matches!(progress, Some(Progress::Failed(_))) => {
            (vec![ClearDownloads, page("get?slow")], 7)
        }
        7 if running => (vec![CloseWindow], 8),
        // The first request only asks.
        8 if running
            && shell.open.popup == Some(Popup::Quit)
            && shell.shutdown_request.is_none() =>
        {
            (vec![DiscardDownloads], 9)
        }
        _ => {
            schedule(phase, seen, 50);
            return;
        }
    };
    for cmd in commands {
        shell.apply(cmd);
    }
    // Remember the closed tab, then compare received bytes elsewhere.
    schedule(next, if next == 10 { tab } else { received }, 400);
}
