//! All state except the sampler belongs to the CEF UI thread. A queued tick
//! holds no browser or window references and stops rescheduling on exit.
use super::*;
use crate::{
    controls::{TabState, Usage},
    core::{Limits, Tab},
    monitor::Monitor,
    policy::{Candidate, Policy, Reason},
};
use std::time::{Duration, Instant};

/// Pending reason of a page closed for good with its window.
pub(super) const WINDOW_CLOSE: &str = "window close";

/// Reason of a sleep asked by the user.
pub(super) const MANUAL: &str = "You asked for it.";

pub(super) struct Activity {
    pub(super) interacted: bool,
    /// Text may have been typed, which a reload would lose.
    pub(super) typed: bool,
    pub(super) capture: bool,
    created: Instant,
    hidden: Instant,
}

impl Activity {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            interacted: false,
            typed: false,
            capture: false,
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
    /// What the settings say about the last tab put to sleep.
    pub(super) last: Option<String>,
    last_close: Option<Instant>,
    pub(super) probes: HashMap<Id, wake::Probe>,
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
            last: None,
            last_close: None,
            probes: HashMap::new(),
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
    struct Poll {}
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|state| {
                if let Some(shell) = state && !EXIT.get() && !shell.destroyed {
                    shell.resource_tick();
                    schedule();
                }
            });
        }
    }
}

pub(super) fn schedule() {
    post_delayed_task(ThreadId::UI, Some(&mut Poll::new()), 2000);
}

impl Shell {
    pub(super) fn selection_changed(&mut self) {
        let active = self.session.active;
        let old = self.resources.selected.replace(active);
        if old != Some(active) {
            if let Some(page) = old.and_then(|id| self.live.get_mut(&id)) {
                page.activity.hidden = Instant::now();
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
            site,
            state,
            pinned: tab.pinned,
            private: tab.private,
            awake: tab.protected,
            auto_sleep: tab.auto_sleep,
        }
    }

    pub(super) fn usage(&self) -> Option<Usage> {
        let sample = self.resources.monitor.latest().filter(|s| s.complete)?;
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
                    || !page.can_reload() =>
            {
                Some("This page is busy and cannot sleep now.")
            }
            _ if id == self.session.active && self.session.workspace_tabs().count() < 2 => {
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
        let manual = reason == MANUAL;
        if let Some(page) = self.live.get(&id)
            && (page.can_sleep() || (manual && page.can_reload() && !page.activity.typed))
            && page.view.browser().is_some_and(|b| b.is_loading() == 0)
        {
            if let Some(host) = page.view.browser().and_then(|b| b.host()) {
                self.resources.pending.insert(id, reason);
                if !self.probe_position(id, &host) {
                    host.close_browser(0);
                }
            } else {
                self.say("This page is busy and cannot sleep now.");
            }
        }
    }

    pub(super) fn resource_tick(&mut self) {
        if EXIT.get() || self.destroyed || self.shutdown_request.is_some() {
            return;
        }
        // Figures on screen follow the measurements.
        if self.shows_usage() {
            self.paint();
        }
        let r = &self.resources;
        if !r.pending.is_empty()
            || !self.retiring.is_empty()
            || !self.session.tabs.iter().any(|t| t.auto_sleep)
        {
            return;
        }
        // A sample stays valid for six seconds. Don't apply pre-close memory
        // pressure twice, even if the worker has stopped updating.
        let memory = r
            .monitor
            .latest()
            .filter(|s| {
                s.complete
                    && r.last_close
                        .is_none_or(|at| at.elapsed() >= Duration::from_secs(6))
            })
            .map(|s| s.private_bytes >> 20);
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
                    protected: tab.protected
                        || self.sources.values().any(|&source| source == tab.id),
                    consented: tab.auto_sleep && p.can_sleep() && !event_pending(tab.id),
                    media: p.activity.capture,
                    idle: p.activity.hidden.elapsed(),
                    resident: p.activity.created.elapsed(),
                })
            })
            .collect();
        if let Some((id, reason)) = r.policy.candidate(&pages, memory) {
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
    /// Nothing running or typed would be lost by a reload.
    pub(super) fn can_reload(&self) -> bool {
        !self.loading
            && !self.activity.capture
            && self.failure.is_none()
            && self.request.is_none()
            && !self.submitted()
    }

    /// Automatic sleep also spares pages that were clicked, as a click can
    /// change what a page shows.
    pub(super) fn can_sleep(&self) -> bool {
        self.can_reload() && !self.activity.interacted
    }
}
