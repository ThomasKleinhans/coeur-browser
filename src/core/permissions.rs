//! Decisions the user made for a site. Only an explicit choice creates one.
use super::*;

const MAX_RULES: usize = 200;
const MAX_SHOWN_ORIGIN: usize = 60;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Camera,
    Microphone,
    Location,
    Notifications,
    Clipboard,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answer {
    Allow,
    Block,
    Dismiss,
}

impl Permission {
    pub const ALL: [Self; 5] = [
        Self::Camera,
        Self::Microphone,
        Self::Location,
        Self::Notifications,
        Self::Clipboard,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Camera => "Camera",
            Self::Microphone => "Microphone",
            Self::Location => "Location",
            Self::Notifications => "Notifications",
            Self::Clipboard => "Clipboard",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::Notifications => "notifications",
            Self::Clipboard => "clipboard",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct SiteRule {
    pub origin: String,
    pub permission: Permission,
    pub allow: bool,
}

/// Scheme, host and port of a web address. None for anything else.
pub fn origin(url: &str) -> Option<String> {
    Some(parse_web_url(url)?.origin().ascii_serialization())
}

/// Text of the question shown above the page.
pub fn permission_question(origin: &str, wanted: &[Permission]) -> String {
    let names: Vec<_> = wanted.iter().map(|p| p.name()).collect();
    let site = origin.strip_prefix("https://").unwrap_or(origin);
    // The end of a host identifies its owner. Origins are ASCII.
    let site = match site.len().checked_sub(MAX_SHOWN_ORIGIN) {
        Some(extra @ 1..) => format!("…{}", site.get(extra..).unwrap_or_default()),
        _ => site.to_owned(),
    };
    let names = names.join(" and ");
    match wanted {
        [Permission::Notifications] => format!("{site} wants to show notifications"),
        [Permission::Clipboard] => format!("{site} wants to read your clipboard"),
        _ => format!("{site} wants to use your {names}"),
    }
}

impl Session {
    /// Some only when every requested permission has the same stored answer,
    /// or when one of them is blocked.
    pub fn stored_answer(&self, origin: &str, wanted: &[Permission]) -> Option<bool> {
        let rule = |permission: &Permission| {
            self.permissions
                .iter()
                .find(|r| r.origin == origin && r.permission == *permission)
                .map(|r| r.allow)
        };
        let answers: Vec<_> = wanted.iter().map(rule).collect();
        if answers.contains(&Some(false)) {
            Some(false)
        } else {
            (!answers.is_empty() && answers.iter().all(|a| *a == Some(true))).then_some(true)
        }
    }

    pub fn remember(&mut self, origin: &str, wanted: &[Permission], allow: bool) {
        for &permission in wanted {
            self.permissions
                .retain(|r| r.origin != origin || r.permission != permission);
            self.permissions.insert(
                0,
                SiteRule {
                    origin: origin.to_owned(),
                    permission,
                    allow,
                },
            );
        }
        self.permissions.truncate(MAX_RULES);
    }

    /// None restores the question.
    pub fn set_permission(&mut self, origin: &str, permission: Permission, allow: Option<bool>) {
        match allow {
            Some(allow) => self.remember(origin, &[permission], allow),
            None => self
                .permissions
                .retain(|r| r.origin != origin || r.permission != permission),
        }
    }

    pub fn permission(&self, origin: &str, permission: Permission) -> Option<bool> {
        self.stored_answer(origin, &[permission])
    }

    /// Each site with an answer and what was answered, most recent first.
    pub fn answered_sites(&self) -> Vec<(&str, String)> {
        let mut sites: Vec<&str> = Vec::new();
        for rule in &self.permissions {
            if !sites.contains(&rule.origin.as_str()) {
                sites.push(&rule.origin);
            }
        }
        let summary = |origin: &str| {
            let list = |allow| {
                let names: Vec<_> = Permission::ALL
                    .into_iter()
                    .filter(|p| self.permission(origin, *p) == Some(allow))
                    .map(Permission::name)
                    .collect();
                match names.as_slice() {
                    [] => String::new(),
                    [one] => (*one).to_owned(),
                    [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
                }
            };
            let text = match (list(true), list(false)) {
                (allowed, blocked) if blocked.is_empty() => format!("{allowed} allowed"),
                (allowed, blocked) if allowed.is_empty() => format!("{blocked} blocked"),
                (allowed, blocked) => format!("{allowed} allowed, {blocked} blocked"),
            };
            let mut letters = text.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        };
        sites
            .into_iter()
            .map(|site| (site, summary(site)))
            .collect()
    }

    /// Forgets where the user went. Open tabs, favourites, workspaces and
    /// preferences stay.
    pub fn erase_history(&mut self) {
        self.history.clear();
        self.closed.clear();
        self.forget_unused_icons();
    }

    /// Returns false when the page has no site of its own.
    pub fn toggle_ads(&mut self, url: &str) -> bool {
        let Some(origin) = origin(url) else {
            return false;
        };
        if self.ads_allowed.contains(&origin) {
            self.ads_allowed.retain(|site| *site != origin);
        } else {
            self.ads_allowed.insert(0, origin);
            self.ads_allowed.truncate(MAX_RULES);
        }
        true
    }

    pub fn ads_allowed_on(&self, url: &str) -> bool {
        origin(url).is_some_and(|origin| self.ads_allowed.contains(&origin))
    }

    pub(super) fn valid_permissions(&self) -> bool {
        self.permissions.len() <= MAX_RULES
            && self.ads_allowed.len() <= MAX_RULES
            && self
                .ads_allowed
                .iter()
                .all(|site| origin(site).as_ref() == Some(site))
            && self
                .permissions
                .iter()
                .all(|r| origin(&r.origin).as_ref() == Some(&r.origin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Permission::*;

    #[test]
    fn only_a_complete_allow_grants_and_any_block_denies() {
        let mut session = Session::fresh("https://example.com/");
        let site = origin("https://example.com:443/call?id=1").unwrap();
        assert_eq!(site, "https://example.com");
        assert_eq!(session.stored_answer(&site, &[Camera]), None);
        session.remember(&site, &[Camera], true);
        assert_eq!(session.stored_answer(&site, &[Camera]), Some(true));
        assert_eq!(session.stored_answer(&site, &[Camera, Microphone]), None);
        assert_eq!(session.stored_answer("http://example.com", &[Camera]), None);
        assert_eq!(session.stored_answer(&site, &[]), None);
        session.remember(&site, &[Microphone], false);
        assert_eq!(
            session.stored_answer(&site, &[Camera, Microphone]),
            Some(false)
        );
        assert_eq!(
            session.answered_sites(),
            [(
                site.as_str(),
                "Camera allowed, microphone blocked".to_owned()
            )]
        );
        session.remember(&site, &[Camera], false);
        assert_eq!(session.permissions.len(), 2);
        assert_eq!(
            session.answered_sites()[0].1,
            "Camera and microphone blocked"
        );
        session.set_permission(&site, Location, Some(true));
        assert_eq!(session.permission(&site, Location), Some(true));
        session.set_permission(&site, Location, None);
        assert_eq!(session.permission(&site, Location), None);
        assert!(session.valid());
        session.permissions[0].origin = "https://example.com/path".into();
        assert!(!session.valid());
    }

    #[test]
    fn question_keeps_the_end_of_a_long_host() {
        let host = format!("https://bank.example.{}.evil.test", "a".repeat(50));
        let question = permission_question(&host, &[Camera, Microphone]);
        assert!(question.starts_with('…') && !question.contains("bank"));
        assert!(question.ends_with(".evil.test wants to use your camera and microphone"));
        assert_eq!(
            permission_question("http://localhost:80", &[Location]),
            "http://localhost:80 wants to use your location"
        );
    }

    #[test]
    fn ads_are_allowed_one_site_at_a_time() {
        let mut session = Session::fresh("https://example.com/");
        assert!(session.toggle_ads("https://example.com/a"));
        assert!(session.ads_allowed_on("https://example.com/b"));
        assert!(!session.ads_allowed_on("https://www.example.com/"));
        assert!(session.valid());
        assert!(session.toggle_ads("https://example.com/"));
        assert!(session.ads_allowed.is_empty());
        assert!(!session.toggle_ads("about:blank"));
    }

    #[test]
    fn erasing_history_keeps_tabs_and_favourites() {
        let mut session = Session::fresh("https://example.com/");
        session.toggle_favorite(session.active);
        session.record_visit(session.active);
        let closed = session.new_tab("https://example.org/".into());
        session.close(closed);
        session.erase_history();
        assert!(session.history.is_empty());
        assert_eq!(session.reopen(), None);
        assert_eq!((session.tabs.len(), session.favorites.len()), (1, 1));
    }
}
