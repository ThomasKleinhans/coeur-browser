//! Pure policy for the UI thread. The caller owns all CEF handles and timers.
use crate::core::Id;
use serde::{Deserialize, Serialize};
use std::{env, time::Duration};

/// When eligible tabs go to sleep by themselves. Zero turns a limit off.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Limits {
    pub idle_minutes: u32,
    pub memory_gb: u32,
    pub loaded: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle_minutes: 30,
            memory_gb: 2,
            loaded: 12,
        }
    }
}

impl Limits {
    pub const IDLE: [u32; 4] = [10, 30, 60, 0];
    pub const MEMORY: [u32; 4] = [1, 2, 4, 0];
    pub const LOADED: [u32; 4] = [6, 12, 24, 0];
}

#[derive(Clone, Copy, Debug)]
pub struct Policy {
    pub budget_mib: u64,
    pub max_live: usize,
    pub idle: Duration,
    pub cooldown: Duration,
}

#[derive(Clone, Copy, Debug)]
pub struct Candidate {
    pub id: Id,
    pub active: bool,
    pub loading: bool,
    pub protected: bool,
    /// Nothing seen so far would be lost by a reload.
    pub restorable: bool,
    /// Time since this page last left the foreground.
    pub idle: Duration,
    /// Time since creation or restoration of this live view.
    pub resident: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    Budget,
    Count,
    Idle,
}

impl Policy {
    /// The environment overrides the settings, for the checks.
    pub fn new(limits: &Limits) -> Self {
        let value = |name, default: u64| {
            env::var(name)
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(default)
        };
        Self {
            budget_mib: value(
                "COEUR_BROWSER_BUDGET_MIB",
                u64::from(limits.memory_gb) * 1024,
            ),
            max_live: value("COEUR_BROWSER_MAX_LIVE", limits.loaded.into())
                .try_into()
                .unwrap_or(12),
            idle: Duration::from_secs(value(
                "COEUR_BROWSER_IDLE_SECS",
                u64::from(limits.idle_minutes) * 60,
            )),
            cooldown: Duration::from_secs(value("COEUR_BROWSER_COOLDOWN_SECS", 60).max(1)),
        }
    }

    /// Whether the memory or the number of loaded tabs is over its limit.
    pub fn exceeded(&self, live: usize, private_mib: Option<u64>) -> bool {
        self.over_budget(private_mib) || (self.max_live > 0 && live > self.max_live)
    }

    fn over_budget(&self, private_mib: Option<u64>) -> bool {
        self.budget_mib > 0 && private_mib.is_some_and(|m| m > self.budget_mib)
    }

    /// Include every live view in `pages`. Pass None for stale or incomplete
    /// group measurements. Zero disables each individual pressure trigger.
    /// Retire at most one view, then re-evaluate after closure and a new sample.
    pub fn candidate(&self, pages: &[Candidate], private_mib: Option<u64>) -> Option<(Id, Reason)> {
        let oldest = pages
            .iter()
            .filter(|page| {
                !page.active
                    && !page.loading
                    && !page.protected
                    && page.restorable
                    && page.idle >= self.cooldown
                    && page.resident >= self.cooldown
            })
            .max_by_key(|page| page.idle)?;
        let reason = if self.over_budget(private_mib) {
            Reason::Budget
        } else if self.max_live > 0 && pages.len() > self.max_live {
            Reason::Count
        } else if !self.idle.is_zero() && oldest.idle >= self.idle {
            Reason::Idle
        } else {
            return None;
        };
        Some((oldest.id, reason))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    fn policy() -> Policy {
        Policy {
            budget_mib: 512,
            max_live: 0,
            idle: Duration::ZERO,
            cooldown: seconds(10),
        }
    }

    fn page(id: Id, idle: u64) -> Candidate {
        Candidate {
            id,
            active: false,
            loading: false,
            protected: false,
            restorable: true,
            idle: seconds(idle),
            resident: seconds(90),
        }
    }

    #[test]
    fn requiring_memory_pressure_prefers_least_recently_used_tab() {
        let pages = [page(1, 25), page(2, 60), page(3, 40)];
        assert_eq!(policy().candidate(&pages, None), None);
        assert_eq!(policy().candidate(&pages, Some(512)), None);
        assert_eq!(
            policy().candidate(&pages, Some(513)),
            Some((2, Reason::Budget))
        );
    }

    #[test]
    fn limits_are_exceeded_even_when_no_tab_can_sleep() {
        let policy = Policy {
            max_live: 2,
            ..policy()
        };
        assert!(!policy.exceeded(2, None));
        assert!(policy.exceeded(3, None));
        assert!(!policy.exceeded(1, Some(512)));
        assert!(policy.exceeded(1, Some(513)));
        let off = Policy {
            budget_mib: 0,
            max_live: 0,
            ..policy
        };
        assert!(!off.exceeded(99, Some(u64::MAX)));
    }

    #[test]
    fn count_and_idle_remain_available_without_memory_readings() {
        let pages = [page(1, 10), page(2, 20)];
        let mut policy = Policy {
            max_live: 1,
            idle: seconds(20),
            ..policy()
        };
        assert_eq!(policy.candidate(&pages, None), Some((2, Reason::Count)));
        policy.max_live = pages.len();
        assert_eq!(policy.candidate(&pages, None), Some((2, Reason::Idle)));
        policy.idle = seconds(21);
        assert_eq!(policy.candidate(&pages, None), None);
        policy.budget_mib = 0;
        assert_eq!(policy.candidate(&pages, Some(u64::MAX)), None);
    }

    #[test]
    fn every_protection_overrides_pressure() {
        let protected = page(1, 80);
        let ineligible = [
            Candidate {
                active: true,
                ..protected
            },
            Candidate {
                loading: true,
                ..protected
            },
            Candidate {
                protected: true,
                ..protected
            },
            Candidate {
                restorable: false,
                ..protected
            },
            Candidate {
                idle: seconds(9),
                ..protected
            },
            Candidate {
                resident: seconds(9),
                ..protected
            },
        ];
        let policy = Policy {
            max_live: 1,
            idle: seconds(1),
            ..policy()
        };
        for unsafe_page in ineligible {
            // Count pressure includes protected pages, but they never win LRU.
            assert_eq!(
                policy.candidate(&[unsafe_page, page(2, 10)], None),
                Some((2, Reason::Count)),
                "{unsafe_page:?}"
            );
            assert_eq!(policy.candidate(&[unsafe_page], Some(1024)), None);
        }
    }
}
