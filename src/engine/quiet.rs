//! Keeps Chromium from contacting its maker's services on its own, and from
//! keeping records of browsing that this browser neither shows nor uses.
use super::*;

const SWITCHES: [&str; 5] = [
    "disable-background-networking",
    "disable-component-update",
    "disable-domain-reliability",
    "disable-sync",
    "no-pings",
];

/// Names change between Chromium versions. `qa/network-check.py` tells.
const FEATURES: [&str; 7] = [
    "OptimizationHints",
    // Keeps visited addresses in a file of its own.
    "SegmentationPlatform",
    "NetworkTimeServiceQuerying",
    // Asks Google whether to offer its AI search, on every start.
    "AimEnabled",
    "AimServerEligibilityEnabled",
    "AimServerRequestOnStartupEnabled",
    "AimServerRequestOnIdentityChangeEnabled",
];

const PREFERENCES: [(&str, bool); 7] = [
    ("history.saving_disabled", true),
    ("credentials_enable_service", false),
    ("autofill.profile_enabled", false),
    ("autofill.credit_card_enabled", false),
    ("search.suggest_enabled", false),
    ("alternate_error_pages.enabled", false),
    ("url_keyed_anonymized_data_collection.enabled", false),
];

wrap_app! {
    struct Startup { more: &'static [&'static str] }
    impl App {
        fn on_before_command_line_processing(
            &self, _process: Option<&CefString>, line: Option<&mut CommandLine>,
        ) {
            let Some(line) = line else { return };
            for name in SWITCHES.iter().chain(self.more) {
                line.append_switch(Some(&CefString::from(*name)));
            }
            // CEF turns some features off itself. Keep its list.
            let key = CefString::from("disable-features");
            let mut list = CefString::from(&line.switch_value(Some(&key))).to_string();
            for name in FEATURES {
                if !list.is_empty() {
                    list.push(',');
                }
                list.push_str(name);
            }
            line.append_switch_with_value(Some(&key), Some(&CefString::from(list.as_str())));
            #[cfg(feature = "tab-smoke")]
            if let Ok(path) = std::env::var("COEUR_BROWSER_NETLOG") {
                let key = CefString::from("log-net-log");
                line.append_switch_with_value(Some(&key), Some(&CefString::from(path.as_str())));
            }
        }
    }
}

pub fn app() -> App {
    Startup::new(&[])
}

/// For pages that nobody sees. They need no help from the graphics card.
pub fn app_without_window() -> App {
    Startup::new(&["disable-gpu", "disable-gpu-compositing", "mute-audio"])
}

/// Call from the first task, before any page opens. Private tabs inherit these
/// settings. Returns false when Chromium refused one.
pub fn set_preferences() -> bool {
    let Some(context) = request_context_get_global_context() else {
        return false;
    };
    PREFERENCES.iter().all(|(name, on)| {
        let Some(mut value) = value_create() else {
            return false;
        };
        value.set_bool(i32::from(*on));
        // CEF ignores the call without a valid place for the error text.
        let mut error = CefString::from("");
        let name = CefString::from(*name);
        context.set_preference(Some(&name), Some(&mut value), Some(&mut error)) != 0
    })
}
