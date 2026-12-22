//! All state except the sampler belongs to the CEF UI thread. A queued tick
//! holds no browser or window references and stops rescheduling on exit.
use super::*;
use crate::{
    core::Tab,
    monitor::Monitor,
    policy::{Candidate, Policy, Reason},
};
use std::time::{Duration, Instant};

/// Pending reason of a page closed for good with its window.
pub(super) const WINDOW_CLOSE: &str = "window close";

pub(super) struct Activity {
    pub(super) allowed: bool,
    pub(super) interacted: bool,
    pub(super) capture: bool,
    created: Instant,
    hidden: Instant,
}

impl Activity {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Self {
            allowed: false,
            interacted: false,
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
    pub(super) confirm: Option<(Id, bool)>,
    // A beforeunload veto has no completion notification. Keep the intent
    // until the host actually closes so a late Ready can never delete a tab.
    pub(super) pending: HashMap<Id, &'static str>,
    pub(super) sleeping: HashMap<Id, &'static str>,
    pub(super) last_reason: Option<&'static str>,
    last_close: Option<Instant>,
    pub(super) probes: HashMap<Id, wake::Probe>,
    /// Renderers this shell asked Chromium to end. Other exits are crashes.
    pub(super) releasing: HashSet<Id>,
}

impl Manager {
    pub(super) fn new() -> Self {
        Self {
            policy: Policy::from_env(),
            monitor: Monitor::start(),
            selected: None,
            confirm: None,
            pending: HashMap::new(),
            sleeping: HashMap::new(),
            last_reason: None,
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
            self.resources.confirm = None;
            if let Some(page) = old.and_then(|id| self.live.get_mut(&id)) {
                page.activity.hidden = Instant::now();
            }
            if let Some(page) = self.live.get_mut(&active) {
                page.activity.allowed = false;
                if let Some(request) = &mut page.request {
                    request.shown = Instant::now();
                }
            }
        }
    }

    pub(super) fn tab_label(&self, tab: &Tab) -> String {
        let prefix = if self.resources.pending.contains_key(&tab.id) {
            "[?] "
        } else if self.resources.sleeping.contains_key(&tab.id) {
            "[Z] "
        } else if !self.live.contains_key(&tab.id) {
            "[-] "
        } else if tab.pinned {
            "[•] "
        } else if tab.protected {
            "[P] "
        } else if self.live[&tab.id].loading {
            "[…] "
        } else if !self.live[&tab.id].notice.is_empty() {
            "[!] "
        } else if self.live[&tab.id].activity.allowed {
            "[A] "
        } else {
            "[L] "
        };
        let title = match tab.shown_title() {
            title if title.is_empty() => "Untitled".into(),
            title => title,
        };
        let title: String = title
            .chars()
            .filter(|c| {
                !matches!(*c as u32,
            0x061c | 0x200e..=0x200f | 0x202a..=0x202e | 0x2066..=0x2069)
            })
            .collect();
        format!("{prefix}{title}")
    }

    pub(super) fn resource_summary(&self) -> Option<&'static str> {
        let r = &self.resources;
        let active = self.session.active();
        let allowed = self
            .live
            .get(&active.id)
            .is_some_and(|p| p.activity.allowed);
        let confirm = r
            .confirm
            .filter(|(id, _)| *id == active.id)
            .map(|(_, manual)| manual);
        let metrics = r.monitor.latest().filter(|s| s.complete).map_or_else(
            || "Measurement unavailable".to_owned(),
            |s| {
                format!(
                    "{} MiB private · {:.1}% CPU · {} processes",
                    s.private_bytes >> 20,
                    s.cpu_percent,
                    s.processes
                )
            },
        );
        let detail = if !r.pending.is_empty() {
            " · closing"
        } else {
            ""
        };
        let summary = format!(
            "{metrics} · {} live · {} asleep · {}{detail}",
            self.live.len(),
            r.sleeping.len(),
            r.last_reason.unwrap_or("no tab put to sleep")
        );
        self.controls
            .resources(&summary, active.protected, allowed, confirm);
        confirm.map(
            |_| "The page reloads later at the same place, with its history. Unsaved input can be lost and media stops.",
        )
    }

    pub(super) fn toggle_protection(&mut self) {
        let id = self.session.active;
        if let Some(tab) = self.session.tabs.iter_mut().find(|t| t.id == id) {
            tab.protected = !tab.protected;
        }
        if let Some(page) = self.live.get_mut(&id) {
            page.activity.allowed = false;
        }
        self.error.clear();
        if self.resources.pending.contains_key(&id) {
            self.error = "Another tab is already going to sleep. This tab stays loaded.".into();
        }
        self.paint();
    }

    pub(super) fn request_sleep(&mut self, manual: bool) {
        let id = self.session.active;
        let confirmed = self.resources.confirm.take() == Some((id, manual));
        self.error.clear();
        if !manual && self.live.get(&id).is_some_and(|p| p.activity.allowed) {
            if let Some(p) = self.live.get_mut(&id) {
                p.activity.allowed = false;
            }
        } else if event_pending(id)
            || (self.session.active().protected || self.session.active().pinned)
            || self.resources.pending.contains_key(&id)
            || self.sources.values().any(|&tab| tab == id)
            || self.live.get(&id).is_none_or(|p| !p.can_sleep())
        {
            self.error =
                "This page cannot sleep: it is protected, busy, edited or unavailable.".into();
        } else if manual && self.session.workspace_tabs().count() < 2 {
            self.error = "Open another tab before putting this one to sleep.".into();
        } else if !confirmed {
            self.resources.confirm = Some((id, manual));
        } else if manual {
            self.session.cycle(1);
            self.show();
            if self.live.contains_key(&self.session.active) {
                self.begin_sleep(id, "manual");
            } else {
                self.session.select(id);
                self.show();
                self.error = "Could not switch to another tab. Sleep cancelled.".into();
            }
        } else if let Some(p) = self.live.get_mut(&id) {
            p.activity.allowed = true;
        }
        self.paint();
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
                .is_none_or(|t| t.protected || t.pinned)
        {
            return;
        }
        if let Some(page) = self.live.get_mut(&id)
            && page.can_sleep()
            && page.view.browser().is_some_and(|b| b.is_loading() == 0)
        {
            page.activity.allowed = false;
            if let Some(host) = page.view.browser().and_then(|b| b.host()) {
                self.resources.pending.insert(id, reason);
                if !self.probe_position(id, &host) {
                    host.close_browser(0);
                }
            } else {
                self.error = "Page unavailable. Sleep cancelled.".into();
            }
        }
    }

    pub(super) fn resource_tick(&mut self) {
        if EXIT.get() || self.destroyed || self.shutdown_request.is_some() {
            return;
        }
        let _ = self.resource_summary();
        let r = &self.resources;
        if !r.pending.is_empty()
            || !self.retiring.is_empty()
            || !self.live.values().any(|p| p.activity.allowed)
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
                        || tab.pinned
                        || self.sources.values().any(|&source| source == tab.id),
                    consented: p.activity.allowed && p.can_sleep(),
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
                    Reason::Budget => "memory budget",
                    Reason::Count => "live tab limit",
                    Reason::Idle => "idle timeout",
                },
            );
            self.paint();
        }
    }
}

impl Live {
    pub(super) fn can_sleep(&self) -> bool {
        !self.loading
            && !self.activity.capture
            && !self.activity.interacted
            && self.notice.is_empty()
            && self.request.is_none()
            && !self.submitted()
    }
}
