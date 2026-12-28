//! All state except the sampler belongs to the CEF UI thread. A queued tick
//! holds no browser or window references and stops rescheduling on exit.
use super::*;
use crate::{
    controls::{TabState, Usage},
    core::{Limits, Tab},
    monitor::{self, Monitor},
    policy::{Candidate, Policy, Reason},
};
use std::time::{Duration, Instant};

/// Pending reason of a page closed for good with its window.
pub(super) const WINDOW_CLOSE: &str = "window close";

/// Reason of a sleep asked by the user.
pub(super) const MANUAL: &str = "You asked for it.";

pub(super) struct Activity {
    /// Text may have been typed, which a reload would lose.
    pub(super) typed: bool,
    pub(super) capture: bool,
    /// This document made sound. Whether it still does is asked before sleep.
    pub(super) sounded: bool,
    /// When the page was last found to have something to lose.
    pub(super) refused: Option<Instant>,
    created: Instant,
    hidden: Instant,
}

impl Activity {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            typed: false,
            capture: false,
            sounded: false,
            refused: None,
            created: now,
            hidden: now,
        }
    }
}

pub(super) struct Manager {
    pub(super) policy: Policy,
    monitor: Monitor,
    selected: Option<Id>,
    // A beforeunload veto has no completion notification. Keep the intent
    // until the host actually closes so a late Ready can never delete a tab.
    pub(super) pending: HashMap<Id, &'static str>,
    pub(super) sleeping: HashMap<Id, &'static str>,
    /// Number of the scheduled tick. An older one does nothing.
    turn: u32,
    /// The figures are on screen.
    shown: bool,
    /// The last tick put a tab to sleep, and there may be more to do.
    working: bool,
    /// More tabs are loaded, or more memory is used, than the limits allow.
    over: bool,
    /// When the browser was last used, until its caches are released.
    used: Option<Instant>,
    /// What the settings say about the last tab put to sleep.
    pub(super) last: Option<String>,
    last_close: Option<Instant>,
    pub(super) probes: HashMap<Id, wake::Probe>,
    /// Number of the last question asked before a sleep, or of a reload.
    pub(super) token: i32,
    /// Renderers this shell asked Chromium to end. Other exits are crashes.
    pub(super) releasing: HashSet<Id>,
}

impl Manager {
    pub(super) fn new(limits: &Limits) -> Self {
        Self {
            policy: Policy::new(limits),
            monitor: Monitor::start(),
            selected: None,
            pending: HashMap::new(),
            sleeping: HashMap::new(),
            turn: 0,
            shown: false,
            working: false,
            over: false,
            used: None,
            last: None,
            last_close: None,
            probes: HashMap::new(),
            token: 0,
            releasing: HashSet::new(),
        }
    }

    pub(super) fn closed(&mut self, id: Id) {
        self.pending.remove(&id);
        self.probes.remove(&id);
        self.releasing.remove(&id);
        self.last_close = Some(Instant::now());
    }
}

wrap_task! {
    struct Poll { turn: u32 }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|state| {
                if let Some(shell) = state
                    && shell.resources.turn == self.turn && !EXIT.get() && !shell.destroyed
                {
                    shell.resource_tick();
                    shell.update_tick();
                    shell.release_caches();
                    shell.lock_if_idle();
                    shell.pace();
                    let r = &shell.resources;
                    let fast = r.shown || r.working || r.over;
                    shell.tick_in(if fast { FAST_TICK } else { TICK });
                }
            });
        }
    }
}

// The integration build has many tabs to put to sleep, one at each tick.
pub(super) const TICK: i64 = if cfg!(feature = "tab-smoke") {
    250
} else {
    10_000
};
const FAST_TICK: i64 = if cfg!(feature = "tab-smoke") {
    250
} else {
    2000
};
/// Time for the process of a closed page to end.
const ENDING: Duration = Duration::from_secs(1);
/// Time for a sample to be taken when the figures appear.
const FIRST_TICK: i64 = 150;
/// Without use for this long, the browser gives its caches back.
const CACHES: Duration = Duration::from_secs(30);

impl Shell {
    /// Replaces the scheduled tick.
    pub(super) fn tick_in(&mut self, delay: i64) {
        self.resources.turn = self.resources.turn.wrapping_add(1);
        let mut poll = Poll::new(self.resources.turn);
        post_delayed_task(ThreadId::UI, Some(&mut poll), delay);
    }

    /// Measures as often as the figures are needed. Call after any change.
    pub(super) fn pace(&mut self) {
        let shown = self.shows_usage();
        let limited =
            !self.session.sleep_off && self.resources.policy.budget_mib > 0 && self.live.len() > 1;
        self.resources.monitor.every(
            if shown || self.resources.over || cfg!(feature = "tab-smoke") {
                monitor::SHOWN
            } else if limited {
                monitor::LIMITED
            } else {
                monitor::RESTING
            },
        );
        let shown = shown || self.shows_assistants();
        if shown && !self.resources.shown {
            self.tick_in(FIRST_TICK);
        }
        self.resources.shown = shown;
    }

    /// The caches may have grown.
    pub(super) fn mark_used(&mut self) {
        self.resources.used = Some(Instant::now());
    }

    /// Asks Chromium once, after each period of use, to give back what it keeps
    /// only to go faster. Most of it is graphics memory.
    fn release_caches(&mut self) {
        if self.shutdown_request.is_some()
            || self.resources.used.is_none_or(|at| at.elapsed() < CACHES)
        {
            return;
        }
        // Any page can pass the request on, so spare the one being read.
        let hidden = self.live.iter().find(|(id, page)| {
            **id != self.session.active && !page.loading && page.failure.is_none()
        });
        let host = hidden
            .map(|(_, page)| page)
            .or_else(|| self.live.get(&self.session.active))
            .and_then(|page| page.view.browser()?.host());
        if let Some(host) = host {
            self.resources.used = None;
            engine::release_caches(&host);
        }
    }

    pub(super) fn selection_changed(&mut self) {
        let active = self.session.active;
        let old = self.resources.selected.replace(active);
        if old != Some(active) {
            if let Some(page) = old.and_then(|id| self.live.get_mut(&id)) {
                page.activity.hidden = Instant::now();
                page.activity.refused = None;
            }
            if let Some(page) = self.live.get_mut(&active)
                && let Some(request) = &mut page.request
            {
                request.shown = Instant::now();
            }
        }
    }

    pub(super) fn tab_item(&self, tab: &Tab) -> TabItem {
        let page = self.live.get(&tab.id);
        let state = if self.resources.pending.contains_key(&tab.id) {
            TabState::Closing
        } else if self.resources.sleeping.contains_key(&tab.id) {
            TabState::Asleep
        } else if let Some(page) = page {
            if page.loading {
                TabState::Loading
            } else if page.failure.is_some() {
                TabState::Failed
            } else {
                TabState::Ready
            }
        } else if tab.url.is_empty() {
            TabState::Ready
        } else {
            TabState::NotLoaded
        };
        let site = site(&tab.url);
        let title = core::clean_label(&tab.shown_title(), 160);
        TabItem {
            id: tab.id,
            title: match (title.is_empty(), site.is_empty()) {
                (false, _) => title,
                (true, false) => site.clone(),
                _ if tab.private => "Private tab".to_owned(),
                _ => "Untitled".to_owned(),
            },
            icon: (!tab.private)
                .then(|| self.session.icons.find(&tab.url, tab.icon))
                .flatten(),
            site,
            state,
            pinned: tab.pinned,
            private: tab.private,
            awake: tab.protected,
        }
    }

    pub(super) fn usage(&self) -> Option<Usage> {
        let (_, sample) = self.resources.monitor.latest()?;
        sample.complete.then_some(())?;
        Some(Usage {
            megabytes: sample.private_bytes >> 20,
            cpu: sample.cpu_percent,
        })
    }

    /// Sleep asked for one tab. Text typed in a page would be lost, so such a
    /// page stays loaded.
    pub(super) fn request_sleep(&mut self, id: Id) {
        let Some(tab) = self.session.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        let refusal = match self.live.get(&id) {
            None => return,
            _ if tab.protected => Some("This tab is kept awake. Right-click it to change that."),
            _ if self.sources.values().any(|&source| source == id) => {
                Some("This tab is downloading a file and stays loaded.")
            }
            Some(page) if page.activity.typed => {
                Some("Text may have been typed in this page. It stays loaded.")
            }
            Some(page)
                if event_pending(id)
                    || self.resources.pending.contains_key(&id)
                    || !page.can_sleep() =>
            {
                Some("This page is busy and cannot sleep now.")
            }
            _ if id == self.session.active
                && self.session.workspace_tabs().all(|tab| tab.id == id) =>
            {
                Some("Open another tab before putting this one to sleep.")
            }
            _ => None,
        };
        if let Some(refusal) = refusal {
            self.say(refusal);
            return;
        }
        if id == self.session.active {
            self.session.cycle(1);
            self.show();
            let ready = self.session.active().url.is_empty()
                || self.live.contains_key(&self.session.active);
            if !ready {
                self.session.select(id);
                self.show();
                self.say("Could not switch to another tab. Sleep cancelled.");
                return;
            }
        }
        self.asked_to_sleep = Some(id);
        self.begin_sleep(id, MANUAL);
    }

    /// Records why a tab went to sleep, for the settings.
    pub(super) fn fell_asleep(&mut self, id: Id, reason: &'static str) {
        self.resources.sleeping.insert(id, reason);
        self.mark_used();
        let title = self
            .session
            .tabs
            .iter()
            .find(|t| t.id == id)
            .map(|t| self.tab_item(t).title)
            .unwrap_or_default();
        self.resources.last = Some(format!("Last put to sleep: {title}. {reason}"));
        if self.asked_to_sleep == Some(id) {
            self.asked_to_sleep = None;
            self.say("Tab asleep. It will reopen at the same place.");
        }
    }

    fn begin_sleep(&mut self, id: Id, reason: &'static str) {
        if event_pending(id)
            || self.sources.values().any(|&tab| tab == id)
            || id == self.session.active
            || self.shutdown_request.is_some()
            || self.resources.pending.contains_key(&id)
            || self
                .session
                .tabs
                .iter()
                .find(|t| t.id == id)
                .is_none_or(|t| t.protected)
        {
            return;
        }
        if self.live.get(&id).is_some_and(|page| {
            page.can_sleep() && page.view.browser().is_some_and(|b| b.is_loading() == 0)
        }) {
            self.resources.pending.insert(id, reason);
            self.ask_page(id, false);
        }
    }

    /// Sites allowed to notify need their page to run.
    fn notifies(&self, tab: &Tab) -> bool {
        core::origin(&tab.url).is_some_and(|origin| {
            self.session
                .permission(&origin, core::Permission::Notifications)
                == Some(true)
        })
    }

    pub(super) fn resource_tick(&mut self) {
        if EXIT.get() || self.destroyed || self.shutdown_request.is_some() {
            return;
        }
        // Figures on screen follow the measurements.
        if self.shows_usage() || self.shows_assistants() {
            self.paint();
        }
        self.resources.working = !self.resources.pending.is_empty();
        self.resources.over &= !self.session.sleep_off;
        let r = &self.resources;
        if self.session.sleep_off || !r.pending.is_empty() || !self.retiring.is_empty() {
            return;
        }
        // Asking again at each tick would wake the page for nothing.
        let retry = r.policy.cooldown * 5;
        // The memory of a page that has just closed does not count again.
        let memory = r
            .monitor
            .latest()
            .filter(|(at, s)| s.complete && r.last_close.is_none_or(|closed| *at > closed + ENDING))
            .map(|(_, s)| s.private_bytes >> 20);
        let over = r.policy.exceeded(self.live.len(), memory);
        let pages: Vec<_> = self
            .session
            .tabs
            .iter()
            .filter_map(|tab| {
                let p = self.live.get(&tab.id)?;
                Some(Candidate {
                    id: tab.id,
                    active: tab.id == self.session.active,
                    loading: p.loading,
                    // A sidebar favourite reopens at once, so its page stays.
                    protected: tab.protected
                        || !tab.listed()
                        || self.notifies(tab)
                        || self.sources.values().any(|&source| source == tab.id),
                    restorable: p.can_sleep()
                        && !event_pending(tab.id)
                        && p.activity.refused.is_none_or(|at| at.elapsed() >= retry),
                    idle: p.activity.hidden.elapsed(),
                    resident: p.activity.created.elapsed(),
                })
            })
            .collect();
        let candidate = r.policy.candidate(&pages, memory);
        // Without a new measurement, memory may still be over its limit.
        self.resources.over = over || (memory.is_none() && self.resources.over);
        if let Some((id, reason)) = candidate {
            self.resources.working = true;
            self.begin_sleep(
                id,
                match reason {
                    Reason::Budget => "Coeur used more memory than the limit.",
                    Reason::Count => "More tabs were loaded than the limit.",
                    Reason::Idle => "It was unused for longer than the limit.",
                },
            );
            self.paint();
        }
    }
}

impl Live {
    /// As far as the browser knows, a reload would lose nothing. The page is
    /// asked for the rest, see `Shell::ask_page`.
    pub(super) fn can_sleep(&self) -> bool {
        !self.activity.typed
            && !self.loading
            && !self.activity.capture
            && self.failure.is_none()
            && self.request.is_none()
            && !self.submitted()
    }
}
