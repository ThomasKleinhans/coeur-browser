//! Sleep keeps the browser-side page and releases only its renderer. Chromium
//! then still holds the tab history and session storage. The reading position is
//! measured first, because a reload starts at the top. Typed text is never
//! collected: edited pages do not sleep.
use super::*;

const PROBE_TIMEOUT_MS: i64 = 3000;

/// One measurement in progress. Dropping it detaches the observer.
pub(super) struct Probe {
    message: i32,
    _registration: Registration,
}

/// Reading position to apply once `url` has loaded again.
pub(super) struct Restore {
    url: String,
    position: [i32; 2],
}

wrap_task! {
    struct Expire { id: Id, message: i32 }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|slot| {
                if let Some(shell) = slot
                    && shell.resources.probes.get(&self.id).is_some_and(|p| p.message == self.message)
                {
                    shell.cancel_sleep(self.id);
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
    /// Another live or sleeping page may use the same renderer. Releasing it
    /// would take that page down too.
    fn owns_renderers(&self, id: Id) -> bool {
        let ids = |page: &Live| page.view.browser().and_then(|b| renderers(&b));
        let Some(own) = self.live.get(&id).and_then(ids) else {
            return false;
        };
        self.live
            .iter()
            .filter(|(other, _)| **other != id)
            .all(|(_, page)| ids(page).is_some_and(|other| own.is_disjoint(&other)))
    }

    pub(super) fn probe_position(&mut self, id: Id, host: &BrowserHost) -> bool {
        let Some(registration) =
            host.add_dev_tools_message_observer(Some(&mut engine::position_observer(id)))
        else {
            return false;
        };
        let message = host.execute_dev_tools_method(0, Some(&"Page.getLayoutMetrics".into()), None);
        if message == 0 {
            return false;
        }
        self.resources.probes.insert(
            id,
            Probe {
                message,
                _registration: registration,
            },
        );
        post_delayed_task(
            ThreadId::UI,
            Some(&mut Expire::new(id, message)),
            PROBE_TIMEOUT_MS,
        );
        true
    }

    pub(super) fn cancel_sleep(&mut self, id: Id) {
        self.resources.probes.remove(&id);
        // A window close in progress owns the pending mark until it finishes.
        if self.resources.pending.get(&id) != Some(&WINDOW_CLOSE) {
            self.resources.pending.remove(&id);
        }
        self.paint();
    }

    pub(super) fn position_measured(&mut self, id: Id, message: i32, position: Option<[i32; 2]>) {
        if self
            .resources
            .probes
            .get(&id)
            .is_none_or(|probe| probe.message != message)
        {
            return;
        }
        // The page may have been selected, edited or navigated since the request.
        if event_pending(id)
            || id == self.session.active
            || self.shutdown_request.is_some()
            || self.live.get(&id).is_none_or(|page| {
                let manual = self.resources.pending.get(&id) == Some(&resources::MANUAL);
                !(page.can_sleep() || (manual && page.can_reload() && !page.activity.typed))
            })
        {
            self.cancel_sleep(id);
            return;
        }
        if let Some(tab) = self.session.tabs.iter_mut().find(|t| t.id == id) {
            tab.position = position;
        }
        let release = self.owns_renderers(id);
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
        if let Some(browser) = page.view.browser() {
            browser.reload();
        }
        self.live.insert(id, page);
        true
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
