//! Ad and tracker blocking on network requests. Page content is never read or
//! changed. The rules ship with the browser, so nothing is fetched for them.
use super::*;
use adblock::{
    Engine,
    lists::{FilterSet, ParseOptions, RuleTypes},
    request::Request as Check,
};
use std::{
    collections::{HashMap, HashSet},
    sync::RwLock,
};

const LISTS: [&str; 2] = [
    include_str!("../../assets/filters/easylist.txt"),
    include_str!("../../assets/filters/easyprivacy.txt"),
];

/// Written when blocking is switched, read on the IO thread. The rules take
/// memory only while they are in use.
static RULES: RwLock<Rules> = RwLock::new(Rules::Absent);
/// Written on the CEF UI thread, read on the IO thread. Locks are held for a
/// lookup only and never while calling CEF.
static STATE: RwLock<Option<State>> = RwLock::new(None);

enum Rules {
    Absent,
    Loading,
    Ready(Engine),
}

#[derive(Default)]
struct State {
    off: bool,
    allowed: HashSet<String>,
    pages: HashMap<Id, Page>,
}

struct Page {
    url: String,
    allowed: bool,
    blocked: u32,
}

fn rules(lists: &[&str]) -> Engine {
    let options = ParseOptions {
        rule_types: RuleTypes::NetworkOnly,
        ..Default::default()
    };
    let mut set = FilterSet::new(false);
    for list in lists {
        set.add_filter_list(list, options);
    }
    Engine::from_filter_set(set, true)
}

/// Parses the lists away from the UI. Requests pass until it is done, which
/// takes about a tenth of a second while CEF itself starts.
pub fn load_rules() {
    let mut slot = RULES.write().unwrap_or_else(|e| e.into_inner());
    if !matches!(*slot, Rules::Absent) {
        return;
    }
    *slot = Rules::Loading;
    drop(slot);
    std::thread::spawn(|| {
        let ready = rules(&LISTS);
        let mut slot = RULES.write().unwrap_or_else(|e| e.into_inner());
        // Blocking may have been turned off in the meantime.
        let state = STATE.read().unwrap_or_else(|e| e.into_inner());
        *slot = if state.as_ref().is_some_and(|s| s.off) {
            Rules::Absent
        } else {
            Rules::Ready(ready)
        };
    });
}

fn with_state<T>(change: impl FnOnce(&mut State) -> T) -> T {
    // A panic elsewhere must not switch blocking off for good.
    let mut state = STATE.write().unwrap_or_else(|e| e.into_inner());
    change(state.get_or_insert_default())
}

pub fn set_blocking(off: bool, allowed: &[String]) {
    with_state(|state| {
        state.off = off;
        state.allowed = allowed.iter().cloned().collect();
        for page in state.pages.values_mut() {
            page.allowed = is_allowed(&state.allowed, &page.url);
        }
    });
    if off {
        let mut slot = RULES.write().unwrap_or_else(|e| e.into_inner());
        // Rules that are still loading are dropped when they are ready.
        if matches!(*slot, Rules::Ready(_)) {
            *slot = Rules::Absent;
        }
    } else {
        load_rules();
    }
}

/// False while the rules are being read, when requests still pass.
pub fn rules_ready() -> bool {
    let rules = RULES.read().unwrap_or_else(|e| e.into_inner());
    !matches!(*rules, Rules::Loading)
}

pub fn blocked_count(id: Id) -> u32 {
    let state = STATE.read().unwrap_or_else(|e| e.into_inner());
    let page = state.as_ref().and_then(|s| s.pages.get(&id));
    page.map_or(0, |page| page.blocked)
}

fn is_allowed(allowed: &HashSet<String>, url: &str) -> bool {
    crate::core::origin(url).is_some_and(|origin| allowed.contains(&origin))
}

/// The page a tab is moving to. Its requests are judged against this address.
pub(crate) fn page_changed(id: Id, url: String) {
    with_state(|state| {
        let page = Page {
            allowed: is_allowed(&state.allowed, &url),
            blocked: 0,
            url,
        };
        state.pages.insert(id, page);
    });
}

/// Corrects the address after a navigation that did not replace the page, such
/// as a download.
pub(crate) fn page_settled(id: Id, url: String) {
    with_state(|state| {
        let allowed = is_allowed(&state.allowed, &url);
        if let Some(page) = state.pages.get_mut(&id) {
            page.allowed = allowed;
            page.url = url;
        }
    });
}

pub(crate) fn page_closed(id: Id) {
    with_state(|state| state.pages.remove(&id));
}

/// Names used by the filter syntax. None is never blocked.
fn kind(resource: ResourceType) -> Option<&'static str> {
    Some(match resource {
        ResourceType::SUB_FRAME | ResourceType::NAVIGATION_PRELOAD_SUB_FRAME => "sub_frame",
        ResourceType::STYLESHEET => "stylesheet",
        ResourceType::SCRIPT | ResourceType::WORKER | ResourceType::SHARED_WORKER => "script",
        ResourceType::IMAGE => "image",
        ResourceType::FONT_RESOURCE => "font",
        ResourceType::OBJECT | ResourceType::PLUGIN_RESOURCE => "object",
        ResourceType::MEDIA => "media",
        ResourceType::XHR => "xhr",
        ResourceType::PING | ResourceType::CSP_REPORT => "ping",
        ResourceType::SUB_RESOURCE | ResourceType::PREFETCH => "other",
        _ => return None,
    })
}

fn unwanted(rules: &Engine, url: &str, page: &str, kind: &str) -> bool {
    Check::new(url, page, kind).is_ok_and(|check| {
        let result = rules.check_network_request(&check);
        result.matched && (result.important || result.exception.is_none())
    })
}

/// Whether a request of this tab is blocked, which also counts it. IO thread.
pub(crate) fn refuses(id: Id, request: &Request) -> bool {
    let Some(kind) = kind(request.resource_type()) else {
        return false;
    };
    let page = {
        let state = STATE.read().unwrap_or_else(|e| e.into_inner());
        let page = state.as_ref().filter(|s| !s.off);
        page.and_then(|s| s.pages.get(&id))
            .filter(|page| !page.allowed)
            .map(|page| page.url.clone())
    };
    let url = CefString::from(&request.url()).to_string();
    let blocked = page.is_some_and(|page| {
        let rules = RULES.read().unwrap_or_else(|e| e.into_inner());
        matches!(&*rules, Rules::Ready(rules) if unwanted(rules, &url, &page, kind))
    });
    if blocked {
        with_state(|state| {
            if let Some(page) = state.pages.get_mut(&id) {
                page.blocked = page.blocked.saturating_add(1);
            }
        });
    }
    blocked
}

wrap_resource_request_handler! {
    pub struct Filter { id: Id }
    impl ResourceRequestHandler {
        // CEF IO thread.
        fn on_before_resource_load(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            request: Option<&mut Request>, _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            if request.is_some_and(|request| refuses(self.id, request)) {
                ReturnValue::CANCEL
            } else {
                ReturnValue::CONTINUE
            }
        }

        // Links never start another program, inside frames included.
        fn on_protocol_execution(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            _request: Option<&mut Request>, allow: Option<&mut i32>,
        ) {
            if let Some(allow) = allow {
                *allow = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_lists_block_trackers_and_spare_ordinary_files() {
        let rules = rules(&LISTS);
        let page = "https://news.example/story";
        for url in [
            "https://securepubads.g.doubleclick.net/tag/js/gpt.js",
            "https://www.google-analytics.com/analytics.js",
        ] {
            assert!(unwanted(&rules, url, page, "script"), "{url}");
        }
        for (url, kind) in [
            ("https://news.example/app.js", "script"),
            ("https://news.example/logo.png", "image"),
            (
                "https://cdn.jsdelivr.net/npm/vue@3/dist/vue.global.js",
                "script",
            ),
            ("not a url", "script"),
        ] {
            assert!(!unwanted(&rules, url, page, kind), "{url}");
        }
    }

    #[test]
    fn exceptions_win_over_blocking_rules() {
        let rules =
            rules(&["||ads.example^\n@@||ads.example/player.js$script,domain=video.example"]);
        let url = "https://ads.example/player.js";
        assert!(unwanted(&rules, url, "https://news.example/", "script"));
        assert!(!unwanted(&rules, url, "https://video.example/", "script"));
    }

    #[test]
    fn allowed_sites_match_the_whole_origin() {
        let allowed = HashSet::from(["https://news.example".to_owned()]);
        assert!(is_allowed(&allowed, "https://news.example/a?b"));
        for url in [
            "http://news.example/",
            "https://news.example.evil.test/",
            "about:blank",
        ] {
            assert!(!is_allowed(&allowed, url), "{url}");
        }
    }
}
