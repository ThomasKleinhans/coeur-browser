//! Opt-in loopback workload. All state and Views stay on the CEF UI thread.
use super::*;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
enum Phase {
    Load,
    Drain,
    Restore(Instant),
    RetainState(Instant, u128),
    Rediscard(u128),
}

wrap_task! {
    struct Batch { count: usize, phase: Phase }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|slot| {
                let Some(shell) = slot else { return };
                if !EXIT.get() && shell.shutdown_request.is_none() && !shell.destroyed
                    && let Some(next) = advance(shell, self.count, self.phase)
                {
                    schedule(self.count, next);
                }
            });
        }
    }
}

fn schedule(count: usize, phase: Phase) {
    let delay = if matches!(phase, Phase::Restore(_)) {
        5
    } else {
        40
    };
    post_delayed_task(ThreadId::UI, Some(&mut Batch::new(count, phase)), delay);
}

pub(super) fn start() {
    if let Some(n) = std::env::var("COEUR_BROWSER_BENCH")
        .ok()
        .and_then(|n| n.parse::<usize>().ok())
        && (1..=100).contains(&n)
        && std::env::var_os("COEUR_BROWSER_PROFILE").is_some()
        && SHELL.with_borrow(|slot| {
            slot.as_ref().is_some_and(|s| {
                s.session.tabs.len() == 1
                    && s.session.active == 1
                    && s.start.ends_with("/workload?tab=1")
            })
        })
    {
        schedule(n, Phase::Load);
    }
}

fn kept(id: Id) -> bool {
    matches!(id % 10, 0 | 8 | 9)
}

fn advance(shell: &mut Shell, count: usize, phase: Phase) -> Option<Phase> {
    let base = shell.start.strip_suffix("?tab=1")?.to_owned();
    let n = shell.session.tabs.len();
    let active = shell.session.active;
    let mixed = std::env::var("COEUR_BROWSER_KEEP_INTERACTIVE").as_deref() == Ok("1");
    let state_probe = std::env::var("COEUR_BROWSER_STATE_PROBE").as_deref() == Ok("1");
    let retained = if mixed {
        (1..=count as Id)
            .filter(|&id| id == count as Id || kept(id))
            .count()
    } else {
        1
    };
    if n == 0
        || n > count
        || !shell.live.contains_key(&active)
        || shell
            .live
            .values()
            .any(|page| page.activity.interacted || !page.notice.is_empty())
    {
        return None;
    }
    // Never auto-consent to a redirect, an edited page or an unknown tab.
    if shell.live.values().any(|p| p.loading)
        || !shell.retiring.is_empty()
        || !shell.session.tabs.iter().enumerate().all(|(i, tab)| {
            let index = i + 1;
            tab.id == index as Id
                && tab.url == format!("{base}?tab={index}")
                && tab.title == format!("Memory fixture {index}")
        })
    {
        return Some(phase);
    }
    match phase {
        Phase::Load if n < count && shell.live.len() == n => {
            shell.session.new_tab(format!("{base}?tab={}", n + 1));
            shell.show();
            Some(phase)
        }
        Phase::Load if n == count && shell.live.len() == count && active == count as Id => {
            if std::env::var("COEUR_BROWSER_MANAGED").as_deref() != Ok("1") {
                shell
                    .window
                    .set_title(Some(&CefString::from("Loaded ready")));
                return None;
            }
            shell.resources.policy = crate::policy::Policy {
                max_live: retained,
                budget_mib: 0,
                idle: Duration::ZERO,
                cooldown: Duration::from_secs(1),
            };
            for (&id, page) in &mut shell.live {
                page.activity.allowed = id != active && !(mixed && kept(id));
            }
            Some(Phase::Drain)
        }
        Phase::Drain | Phase::Rediscard(_) if active == count as Id && n == count => {
            if shell.live.len() > retained {
                shell.resource_tick();
                return Some(phase);
            }
            if shell.resources.sleeping.len() != count - retained
                || (mixed && (1..=count as Id).any(|id| kept(id) && !shell.live.contains_key(&id)))
            {
                return None;
            }
            let elapsed = match phase {
                Phase::Rediscard(ms) => ms,
                _ if count == 1 => 0,
                _ => {
                    // Append only synthetic records and remove them synchronously.
                    // No other UI task can insert a user tab during this check.
                    for total in [51, 101].into_iter().filter(|_| !state_probe) {
                        if total < count {
                            continue;
                        }
                        for index in shell.session.tabs.len() + 1..=total {
                            shell.session.new_tab(format!("{base}?tab={index}"));
                        }
                        shell.session.select(active);
                        shell.show();
                        if shell.session.tabs.len() != total
                            || shell.live.len() != retained
                            || !shell.live.contains_key(&active)
                        {
                            return None;
                        }
                    }
                    shell.session.tabs.truncate(count);
                    // A cached title must not be enough to finish the timing.
                    shell.session.tabs.first_mut()?.title.clear();
                    let start = Instant::now();
                    shell.apply(Command::Select(1));
                    return Some(Phase::Restore(start));
                }
            };
            let title = format!("Managed ready {elapsed}");
            shell
                .window
                .set_title(Some(&CefString::from(title.as_str())));
            None
        }
        Phase::Restore(start) if active == 1 && shell.live.len() == retained + 1 && n == count => {
            let ms = start.elapsed().as_millis();
            if state_probe {
                return Some(Phase::RetainState(Instant::now(), ms));
            }
            rediscard(shell, count, ms)
        }
        Phase::RetainState(start, ms) if active == 1 => {
            if start.elapsed() < Duration::from_millis(750) {
                Some(phase)
            } else {
                rediscard(shell, count, ms)
            }
        }
        _ => None,
    }
}

fn rediscard(shell: &mut Shell, count: usize, ms: u128) -> Option<Phase> {
    shell.apply(Command::AllowSleep);
    shell.apply(Command::AllowSleep);
    if !shell.live.get(&1)?.activity.allowed {
        return None;
    }
    shell.apply(Command::Select(count as Id));
    Some(Phase::Rediscard(ms))
}
