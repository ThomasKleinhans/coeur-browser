//! New versions of Coeur: when to look for them, and what happens on exit.
use super::*;
use crate::{
    controls::Update,
    core::{Page, Section, now},
    engine::updates::{self, News, Order},
    update::{Stage, Version, Waiting},
};
use std::time::{Duration, Instant};

const DAY: u64 = 24 * 60 * 60;
/// Leaves the start of the browser to the pages.
const FIRST: Duration = Duration::from_secs(if cfg!(feature = "tab-smoke") { 2 } else { 60 });
const RETRY: Duration = Duration::from_secs(if cfg!(feature = "tab-smoke") {
    4
} else {
    60 * 60
});

thread_local! {
    /// Setup to start once Chromium has stopped, and whether to open again.
    static LEAVING: RefCell<Option<(Stage, bool)>> = const { RefCell::new(None) };
}

wrap_task! {
    struct Deliver { news: News }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|slot| {
                if let Some(shell) = slot && !EXIT.get() {
                    shell.update_told(self.news);
                }
            });
        }
    }
}

/// Called on the thread of the download.
pub fn update_news(news: News) {
    post_task(ThreadId::UI, Some(&mut Deliver::new(news)));
}

/// Call last, when no process of the browser needs its files any more.
pub fn install_update() {
    if let Some((stage, restart)) = LEAVING.take() {
        // On failure the version keeps waiting, and the next exit tries again.
        let _ = stage.install(restart);
    }
}

pub(super) struct Updates {
    stage: Option<Stage>,
    /// Version that waits to be installed.
    ready: Option<Version>,
    refused: Option<Version>,
    state: Update,
    busy: bool,
    /// No check before this moment.
    next: Instant,
    pub(super) restart: bool,
}

impl Updates {
    pub(super) fn new() -> Self {
        let stage = Stage::find();
        let waiting = stage
            .as_ref()
            .map_or(Waiting::Nothing, |s| s.waiting(Version::current()));
        let (ready, refused, state) = match waiting {
            Waiting::Nothing => (None, None, Update::None),
            Waiting::Ready(version) => (Some(version), None, Update::None),
            Waiting::Failed(version) => (None, Some(version), Update::InstallFailed(version)),
        };
        Self {
            stage,
            ready,
            refused,
            state,
            busy: false,
            next: Instant::now() + FIRST,
            restart: false,
        }
    }

    pub(super) fn installed(&self) -> bool {
        self.stage.is_some()
    }

    /// A version that is ready stays on offer while a newer one arrives.
    pub(super) fn shown(&self) -> Update {
        self.ready.map_or(self.state, Update::Ready)
    }

    /// The browser is about to end.
    pub(super) fn leave(&self, automatic: bool) {
        // Its processes would keep the program files in use.
        if self.restart {
            crate::assistant::stop();
        }
        if let Some(stage) = &self.stage
            && self.ready.is_some()
            && (automatic || self.restart)
        {
            LEAVING.set(Some((stage.clone(), self.restart)));
        }
    }

    /// Shows a made-up version to `qa/scenes.py`.
    #[cfg(feature = "tab-smoke")]
    pub(super) fn pretend(&mut self, ready: bool) {
        self.ready = ready.then(|| Version::parse("9.9.9")).flatten();
    }

    fn start(&mut self, download: bool) {
        if self.busy {
            return;
        }
        let current = Version::current();
        let stage = self.stage.clone().filter(|_| download);
        self.busy = updates::check(Order {
            stage,
            newest: self.ready.unwrap_or(current),
            refused: self.refused,
        });
        self.state = if self.busy {
            Update::Checking
        } else {
            Update::CheckFailed
        };
        self.next = Instant::now() + RETRY;
    }

    /// Returns a version that has just become ready.
    fn told(&mut self, news: News) -> Option<Version> {
        self.busy = matches!(news, News::Progress(..) | News::Found(_, true));
        self.state = match news {
            News::Current => Update::None,
            News::Found(version, true) => Update::Downloading(version, 0),
            News::Found(version, false) if self.refused == Some(version) => {
                Update::InstallFailed(version)
            }
            News::Found(version, false) => Update::Available(version),
            News::Progress(version, percent) => Update::Downloading(version, percent),
            News::Ready(version) => {
                self.ready = Some(version);
                self.refused = None;
                Update::None
            }
            News::CheckFailed => Update::CheckFailed,
            News::DownloadFailed(version) | News::Damaged(version) => {
                Update::DownloadFailed(version)
            }
        };
        matches!(news, News::Ready(_))
            .then_some(self.ready)
            .flatten()
    }
}

/// A clock set back must not stop the checks.
fn due(checked: u64, now: u64) -> bool {
    checked > now || now - checked >= DAY
}

impl Shell {
    pub(super) fn update_tick(&mut self) {
        let updates = &self.updates;
        if self.session.updates_off
            || updates.busy
            || Instant::now() < updates.next
            || !due(self.session.updates_checked, now())
            || !updates::automatic()
        {
            return;
        }
        self.updates.start(true);
        self.show_update();
    }

    pub(super) fn check_updates(&mut self, download: bool) {
        self.updates.start(download);
    }

    fn update_told(&mut self, news: News) {
        // An unfinished download does not count: it continues within the hour,
        // or after the next start.
        if matches!(
            news,
            News::Current | News::Found(_, false) | News::Ready(_) | News::Damaged(_)
        ) {
            self.session.updates_checked = now();
        }
        let ready = self.updates.told(news);
        if let Some(version) = ready {
            let text = if self.session.updates_off {
                format!("Coeur {version} is ready.")
            } else {
                format!("Coeur {version} is ready. It installs when you quit.")
            };
            self.message(text, Some(("Restart now", Command::RestartToUpdate)));
            #[cfg(feature = "tab-smoke")]
            if std::env::var("COEUR_BROWSER_TAB_SMOKE").as_deref() == Ok("restart") {
                self.apply(Command::RestartToUpdate);
            }
            self.paint();
        } else {
            self.show_update();
        }
    }

    fn show_update(&self) {
        if self.open.page == Some(Page::Settings(Section::General)) {
            self.paint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn checks_once_a_day_whatever_the_clock_did() {
        assert!(due(0, DAY * 20_000));
        assert!(!due(DAY * 5, DAY * 6 - 1));
        assert!(due(DAY * 5, DAY * 6));
        assert!(due(DAY * 9, DAY * 6));
    }

    #[test]
    fn a_ready_version_stays_on_offer_and_a_refused_one_is_named() {
        let mut updates = Updates::new();
        let (next, later) = (version("99.0.0"), version("99.0.1"));
        assert!(
            !updates.installed(),
            "tests do not run from the installed copy"
        );
        updates.told(News::Found(next, false));
        assert_eq!(updates.shown(), Update::Available(next));
        updates.told(News::Found(next, true));
        assert!(updates.busy);
        updates.told(News::Progress(next, 40));
        assert!(updates.busy);
        assert_eq!(updates.told(News::Ready(next)), Some(next));
        assert!(!updates.busy);
        for news in [
            News::Current,
            News::Found(later, true),
            News::Progress(later, 3),
            News::DownloadFailed(later),
        ] {
            assert_eq!(updates.told(news), None);
            assert_eq!(updates.shown(), Update::Ready(next));
        }
        let mut updates = Updates::new();
        updates.refused = Some(next);
        updates.told(News::Found(next, false));
        assert_eq!(updates.shown(), Update::InstallFailed(next));
        updates.told(News::Found(later, false));
        assert_eq!(updates.shown(), Update::Available(later));
    }
}
