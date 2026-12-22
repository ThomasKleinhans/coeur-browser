//! Sleep keeps the browser-side page and releases only its renderer. Chromium
//! then still holds the tab history and session storage. The page is first asked
//! whether it has something to lose, then the reading position is measured,
//! because a reload starts at the top. Typed text is never collected: edited
//! pages do not sleep.
use super::*;
use engine::Verdict;

const PROBE_TIMEOUT_MS: i64 = 3000;
/// A reload is answered at once. Without an answer it was not started.
const RELOAD_TIMEOUT_MS: i64 = 3000;

/// What is being waited for before a page sleeps.
enum Step {
    Frames {
        left: usize,
        /// The page was told it is about to be left.
        leaving: bool,
        /// A frame has a player that is paused.
        paused: bool,
    },
    /// Dropping the registration detaches the observer.
    Position {
        message: i32,
        _registration: Registration,
    },
}

pub(super) struct Probe {
    token: i32,
    step: Step,
}

/// Reading position to apply once `url` has loaded again.
pub(super) struct Restore {
    url: String,
    position: [i32; 2],
}

wrap_task! {
    struct Expire { id: Id, token: i32 }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|slot| {
                if let Some(shell) = slot
                    && shell.resources.probes.get(&self.id).is_some_and(|p| p.token == self.token)
                {
                    shell.refuse_sleep(self.id, Verdict::Unknown);
                }
            });
        }
    }
}

wrap_task! {
    struct Reloaded { id: Id, token: i32 }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|slot| {
                if let Some(shell) = slot && !EXIT.get() {
                    shell.reload_unanswered(self.id, self.token);
                }
            });
        }
    }
}

/// Renderer process IDs used by a page, including its embedded frames. None
/// when the engine's identifier format is not the expected `process-frame`.
fn renderers(browser: &Browser) -> Option<HashSet<String>> {
    let mut list = CefStringList::new();
    browser.frame_identifiers(Some(&mut list));
    let ids: Option<HashSet<_>> = list
        .into_iter()
        .map(|id| {
            let (process, frame) = id.split_once('-')?;
            (!process.is_empty() && !frame.is_empty()).then(|| process.to_owned())
        })
        .collect();
    ids.filter(|ids| !ids.is_empty())
}

fn restore_script([x, y]: [i32; 2]) -> String {
    // Content can grow after the load event. Retry briefly, and give way as
    // soon as the reader moves. No page data leaves the renderer.
    format!(
        "(()=>{{let n=20,stop=false;const types=['wheel','pointerdown','keydown','touchstart'];\
         const end=()=>{{stop=true;types.forEach(t=>removeEventListener(t,end,true))}};\
         types.forEach(t=>addEventListener(t,end,{{capture:true,passive:true}}));\
         const go=()=>{{if(stop)return;scrollTo({{left:{x},top:{y},behavior:'instant'}});\
         if(Math.abs(scrollY-{y})<2||!--n)end();else setTimeout(go,100)}};go()}})()"
    )
}

impl Shell {
    /// Another live page may use the same renderer. Releasing it would take
    /// that page down too. Embedded sites have their own renderers, which
    /// Chromium ends when no page needs them.
    fn owns_renderer(&self, id: Id) -> bool {
        let Some(own) = self
            .live
            .get(&id)
            .and_then(|page| page.view.browser()?.main_frame())
            .and_then(|frame| {
                let id = CefString::from(&frame.identifier()).to_string();
                Some(id.split_once('-')?.0.to_owned())
            })
        else {
            return false;
        };
        self.live
            .iter()
            .filter(|(other, _)| **other != id)
            .all(|(_, page)| {
                let used = page.view.browser().and_then(|b| renderers(&b));
                used.is_some_and(|used| !used.contains(&own))
            })
    }

    fn next_token(&mut self) -> i32 {
        self.resources.token = self.resources.token.wrapping_add(1);
        self.resources.token
    }

    fn wait_for(&mut self, id: Id, token: i32, step: Step) {
        self.resources.probes.insert(id, Probe { token, step });
        post_delayed_task(
            ThreadId::UI,
            Some(&mut Expire::new(id, token)),
            PROBE_TIMEOUT_MS,
        );
    }

    fn manual(&self, id: Id) -> bool {
        self.resources.pending.get(&id) == Some(&resources::MANUAL)
    }

    /// Asks every frame whether a reload would lose something. The second
    /// question, `leaving`, runs the page's own protection of unsaved work.
    pub(super) fn ask_page(&mut self, id: Id, leaving: bool) {
        let token = self.next_token();
        let browser = self.live.get(&id).and_then(|page| page.view.browser());
        match browser.and_then(|b| engine::ask_frames(&b, token, leaving)) {
            Some(left) => {
                let step = Step::Frames {
                    left,
                    leaving,
                    paused: false,
                };
                self.wait_for(id, token, step);
            }
            None => self.refuse_sleep(id, Verdict::Unknown),
        }
    }

    pub(super) fn frame_checked(&mut self, id: Id, token: i32, verdict: Verdict) {
        let manual = self.manual(id);
        let Some(Probe {
            token: expected,
            step:
                Step::Frames {
                    left,
                    leaving,
                    paused,
                },
        }) = self.resources.probes.get_mut(&id)
        else {
            return;
        };
        if *expected != token {
            return;
        }
        // Somebody who asks for sleep knows what the page is playing or showing.
        let accepted = matches!(verdict, Verdict::Free | Verdict::Paused)
            || (manual && matches!(verdict, Verdict::Playing | Verdict::Stateful));
        if !accepted {
            return self.refuse_sleep(id, verdict);
        }
        *paused |= verdict == Verdict::Paused;
        *left = left.saturating_sub(1);
        if *left > 0 {
            return;
        }
        let (leaving, paused) = (*leaving, *paused);
        if leaving {
            self.probe_position(id);
        } else if !manual && !paused && self.live.get(&id).is_none_or(|page| page.activity.sounded)
        {
            // It made sound with no player to be seen, so it may still do.
            self.refuse_sleep(id, Verdict::Playing);
        } else {
            self.ask_page(id, true);
        }
    }

    /// The page stays loaded. Automatic sleep leaves it alone for a while.
    pub(super) fn refuse_sleep(&mut self, id: Id, verdict: Verdict) {
        if let Some(page) = self.live.get_mut(&id) {
            page.activity.refused = Some(std::time::Instant::now());
        }
        if self.manual(id) {
            self.say(match verdict {
                Verdict::Edited => "This page has text or choices you entered. It stays loaded.",
                Verdict::Unsaved => "This page has unsaved changes. It stays loaded.",
                Verdict::Offline => {
                    "You are offline. The page stays loaded so you can still read it."
                }
                _ => "This page is busy and cannot sleep now.",
            });
        }
        self.cancel_sleep(id);
    }

    fn probe_position(&mut self, id: Id) {
        let host = self
            .live
            .get(&id)
            .and_then(|page| page.view.browser()?.host());
        let Some(host) = host else {
            return self.refuse_sleep(id, Verdict::Unknown);
        };
        let Some(registration) =
            host.add_dev_tools_message_observer(Some(&mut engine::position_observer(id)))
        else {
            return self.refuse_sleep(id, Verdict::Unknown);
        };
        let message = host.execute_dev_tools_method(0, Some(&"Page.getLayoutMetrics".into()), None);
        if message == 0 {
            return self.refuse_sleep(id, Verdict::Unknown);
        }
        let token = self.next_token();
        let step = Step::Position {
            message,
            _registration: registration,
        };
        self.wait_for(id, token, step);
    }

    pub(super) fn cancel_sleep(&mut self, id: Id) {
        self.resources.probes.remove(&id);
        if self.asked_to_sleep == Some(id) {
            self.asked_to_sleep = None;
        }
        // A window close in progress owns the pending mark until it finishes.
        if self.resources.pending.get(&id) != Some(&WINDOW_CLOSE) {
            self.resources.pending.remove(&id);
        }
        self.paint();
    }

    pub(super) fn position_measured(&mut self, id: Id, message: i32, position: Option<[i32; 2]>) {
        if self.resources.probes.get(&id).is_none_or(
            |probe| !matches!(probe.step, Step::Position { message: m, .. } if m == message),
        ) {
            return;
        }
        // The page may have been selected, edited or navigated since the request.
        if event_pending(id)
            || id == self.session.active
            || self.shutdown_request.is_some()
            || self.live.get(&id).is_none_or(|page| !page.can_sleep())
        {
            self.cancel_sleep(id);
            return;
        }
        let release = self.owns_renderer(id);
        // Closing the view loses the history. Only the user may accept that.
        if !release && !self.manual(id) {
            return self.refuse_sleep(id, Verdict::Stateful);
        }
        if let Some(tab) = self.session.tabs.iter_mut().find(|t| t.id == id) {
            tab.position = position;
        }
        let host = self
            .live
            .get(&id)
            .and_then(|page| page.view.browser())
            .and_then(|b| b.host());
        if let Some(host) = host {
            if release && host.execute_dev_tools_method(0, Some(&"Page.crash".into()), None) != 0 {
                self.resources.releasing.insert(id);
            } else {
                // Shared renderer: close the view. Only the position survives.
                host.close_browser(0);
            }
        }
        self.resources.probes.remove(&id);
    }

    /// The renderer requested by `position_measured` has gone.
    pub(super) fn renderer_released(&mut self, id: Id) {
        self.resources.releasing.remove(&id);
        // The tab or the window was closed meanwhile. That close continues.
        let Some(reason) = self
            .resources
            .pending
            .get(&id)
            .copied()
            .filter(|reason| *reason != WINDOW_CLOSE)
        else {
            return;
        };
        if let Some(mut page) = self.live.remove(&id) {
            page.loading = false;
            self.asleep.insert(id, page);
        }
        self.resources.closed(id);
        self.fell_asleep(id, reason);
        if self.shutdown_request.is_none() && id == self.session.active {
            self.show();
        } else {
            self.paint();
        }
    }

    /// Reload a page whose view was kept. Returns false when there is none.
    pub(super) fn wake(&mut self, id: Id) -> bool {
        let Some(mut page) = self.asleep.remove(&id) else {
            return false;
        };
        self.resources.sleeping.remove(&id);
        page.activity = Activity::new();
        page.loading = true;
        page.restore = self.take_restore(id);
        self.live.insert(id, page);
        self.reload_page(id);
        true
    }

    /// Reloads, and makes sure that Chromium started to. A renderer that has
    /// just ended may leave a reload without effect.
    pub(super) fn reload_page(&mut self, id: Id) {
        let token = self.next_token();
        if let Some(page) = self.live.get_mut(&id)
            && let Some(browser) = page.view.browser()
        {
            page.reloading = Some(token);
            browser.reload();
            post_delayed_task(
                ThreadId::UI,
                Some(&mut Reloaded::new(id, token)),
                RELOAD_TIMEOUT_MS,
            );
        }
    }

    fn reload_unanswered(&mut self, id: Id, token: i32) {
        let url = self.session.tabs.iter().find(|t| t.id == id);
        let url = url.map(|t| CefString::from(t.url.as_str()));
        if let Some(page) = self.live.get_mut(&id)
            && page.reloading == Some(token)
        {
            page.reloading = None;
            #[cfg(feature = "tab-smoke")]
            eprintln!("reload unanswered: tab {id}");
            if let Some(frame) = page.view.browser().and_then(|b| b.main_frame()) {
                frame.load_url(url.as_ref());
            }
        }
    }

    pub(super) fn take_restore(&mut self, id: Id) -> Option<Restore> {
        let tab = self.session.tabs.iter_mut().find(|t| t.id == id)?;
        let position = tab.position.take()?;
        (position != [0, 0]).then(|| Restore {
            url: tab.url.clone(),
            position,
        })
    }
}

impl Live {
    /// Call when loading ends. A page that moved elsewhere starts at its top.
    pub(super) fn restore_position(&mut self, url: &str) {
        if let Some(restore) = self.restore.take()
            && restore.url == url
            && self.failure.is_none()
            && let Some(frame) = self.view.browser().and_then(|b| b.main_frame())
        {
            let script = restore_script(restore.position);
            frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
        }
    }

    /// Reloading a submitted form would send it again.
    pub(super) fn submitted(&self) -> bool {
        self.view
            .browser()
            .and_then(|b| b.host())
            .and_then(|h| h.visible_navigation_entry())
            .is_none_or(|entry| entry.has_post_data() != 0)
    }
}
