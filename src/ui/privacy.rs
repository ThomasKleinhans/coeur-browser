//! Permission answers and data erasure.
use super::*;
use std::time::{Duration, Instant};

/// A page can time its request to land under a click. Ignore early grants.
const SETTLE: Duration = Duration::from_millis(500);

impl Shell {
    pub(super) fn permission_asked(
        &mut self,
        id: Id,
        request: u64,
        origin: String,
        own: bool,
        wanted: Vec<core::Permission>,
    ) {
        // Stored answers never apply to a site embedded in another one, and
        // private tabs always ask.
        let private = self.session.tabs.iter().any(|t| t.id == id && t.private);
        let stored = (own && !private)
            .then(|| self.session.stored_answer(&origin, &wanted))
            .flatten();
        let Some(page) = self.live.get_mut(&id) else {
            engine::answer(request, Answer::Dismiss);
            return;
        };
        if let Some(allow) = stored {
            engine::answer(request, if allow { Answer::Allow } else { Answer::Block });
            return;
        }
        page.request = Some(Request {
            id: request,
            question: core::permission_question(&origin, &wanted),
            origin,
            own,
            wanted,
            shown: Instant::now(),
        });
        self.paint();
    }

    pub(super) fn answer_permission(&mut self, answer: Answer) {
        let Some(page) = self.live.get_mut(&self.session.active) else {
            return;
        };
        let early = page
            .request
            .as_ref()
            .is_some_and(|r| r.shown.elapsed() < SETTLE);
        if early && answer == Answer::Allow {
            return;
        }
        if let Some(request) = page.request.take() {
            if request.own && answer != Answer::Dismiss && !self.session.active().private {
                self.session
                    .remember(&request.origin, &request.wanted, answer == Answer::Allow);
            }
            engine::answer(request.id, answer);
        }
        self.paint();
    }

    pub(super) fn drop_request(&mut self, id: Id) {
        if let Some(request) = self.live.get_mut(&id).and_then(|p| p.request.take()) {
            engine::answer(request.id, Answer::Dismiss);
        }
    }

    pub(super) fn reset_site(&mut self) {
        if let Some(origin) = core::origin(&self.session.active().url) {
            self.session.permissions.retain(|r| r.origin != origin);
            engine::forget_site(&origin);
            self.error = "This site will ask again. Reload it to stop current use.".into();
        }
        self.paint();
    }

    pub(super) fn erase_history(&mut self) {
        self.session.erase_history();
        self.error = if self.save_now() {
            "History and recently closed tabs erased.".into()
        } else {
            "History erased here. It could not be saved yet and will be when you quit.".into()
        };
        self.paint();
    }

    pub(super) fn erase_data(&mut self, confirmed: bool) {
        if !confirmed {
            self.confirm_erase = true;
            self.error =
                "You will be signed out of sites. Tabs, favourites and downloaded files stay."
                    .into();
            self.paint();
            return;
        }
        for rule in std::mem::take(&mut self.session.permissions) {
            engine::forget_site(&rule.origin);
        }
        self.session.erase_history();
        self.session.ads_allowed.clear();
        engine::set_blocking(self.session.blocking_off, &[]);
        self.downloads.clear_finished();
        engine::erase_network_data();
        let marked = crate::profile_path()
            .is_some_and(|profile| crate::storage::request_erase(&profile).is_ok());
        self.error = if self.save_now() && marked {
            "History, cookies and cache erased. Quit the browser to erase the remaining site data."
        } else {
            "Some data could not be erased. Check access to the profile folder and try again."
        }
        .into();
        self.paint();
    }

    /// Erased entries must not come back after a crash.
    fn save_now(&self) -> bool {
        crate::profile_path().is_some_and(|profile| self.session.save(&profile).is_ok())
    }
}
