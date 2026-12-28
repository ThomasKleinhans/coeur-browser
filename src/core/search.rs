//! Finds pages among the tabs, favourites and history. Nothing typed leaves
//! the PC before the user confirms a search.
use super::*;

const LONGEST_TEMPLATE: usize = 500;

/// Receives what is typed when it is not an address.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Engine {
    #[default]
    DuckDuckGo,
    Google,
    Custom(String),
}

impl Engine {
    pub const NAMES: [&str; 3] = ["DuckDuckGo", "Google", "Custom"];

    pub fn from_index(index: usize) -> Self {
        match index {
            0 => Self::DuckDuckGo,
            1 => Self::Google,
            _ => Self::Custom("https://".to_owned()),
        }
    }

    pub fn index(&self) -> usize {
        match self {
            Self::DuckDuckGo => 0,
            Self::Google => 1,
            Self::Custom(_) => 2,
        }
    }

    pub fn template(&self) -> &str {
        match self {
            Self::DuckDuckGo => "https://duckduckgo.com/?q={query}",
            Self::Google => "https://www.google.com/search?q={query}",
            Self::Custom(template) => template,
        }
    }

    pub fn action(&self) -> &'static str {
        match self {
            Self::DuckDuckGo => "Search DuckDuckGo",
            Self::Google => "Search Google",
            Self::Custom(_) => "Search the web",
        }
    }

    pub(super) fn valid(&self) -> bool {
        self.template().len() <= LONGEST_TEMPLATE
    }

    pub fn set_template(&mut self, text: &str) {
        if let Self::Custom(template) = self {
            *template = text.trim().chars().take(LONGEST_TEMPLATE / 4).collect();
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HitKind {
    /// Goes to the search engine or to the typed address.
    Typed,
    Tab(Id),
    Favourite,
    History,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hit {
    pub kind: HitKind,
    pub title: String,
    pub url: String,
    pub time: u64,
    pub icon: Id,
}

impl Hit {
    fn page(kind: HitKind, page: &PageRecord) -> Self {
        Self {
            kind,
            title: page.title.clone(),
            url: page.url.clone(),
            time: page.time,
            icon: page.icon,
        }
    }
}

/// Every word must appear in the title or the address.
fn matcher(query: &str) -> impl Fn(&str, &str) -> bool {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    move |title, url| {
        let (title, url) = (title.to_lowercase(), url.to_lowercase());
        words
            .iter()
            .all(|word| title.contains(word) || url.contains(word))
    }
}

/// Matches in tabs, favourites and history, with at most that many of each. A
/// page appears once, in the first group that has it.
pub fn find(session: &Session, query: &str, limits: [usize; 3]) -> Vec<Hit> {
    let matches = matcher(query);
    let mut hits: Vec<Hit> = session
        .tabs
        .iter()
        .filter(|t| t.id != session.active && !t.url.is_empty() && matches(&t.title, &t.url))
        .take(limits[0])
        .map(|t| Hit {
            kind: HitKind::Tab(t.id),
            title: t.title.clone(),
            url: t.url.clone(),
            time: 0,
            icon: t.icon,
        })
        .collect();
    let groups = [
        (HitKind::Favourite, &session.favorites, limits[1]),
        (HitKind::History, &session.history, limits[2]),
    ];
    for (kind, pages, limit) in groups {
        let new: Vec<_> = pages
            .iter()
            .filter(|p| matches(&p.title, &p.url) && hits.iter().all(|h| h.url != p.url))
            .take(limit)
            .map(|p| Hit::page(kind, p))
            .collect();
        hits.extend(new);
    }
    hits
}

/// Lines under the address field. The first one is what Enter does.
pub fn suggest(session: &Session, query: &str) -> Vec<Hit> {
    let query = query.trim();
    if query.is_empty() {
        return session
            .favorites
            .iter()
            .take(6)
            .map(|page| Hit::page(HitKind::Favourite, page))
            .collect();
    }
    let mut hits = vec![Hit {
        kind: HitKind::Typed,
        title: query.to_owned(),
        url: String::new(),
        time: 0,
        icon: 0,
    }];
    hits.extend(find(session, query, [3, 2, 2]));
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut session = Session::fresh("https://example.com/");
        for (url, title) in [
            ("https://garden.example/roses", "Pruning roses"),
            ("https://kitchen.example/", "Slow bread"),
        ] {
            let tab = session.new_tab(url.to_owned());
            session.tabs.last_mut().unwrap().title = title.to_owned();
            session.record_visit(tab);
            session.toggle_favorite(tab);
        }
        session
    }

    #[test]
    fn suggestions_start_with_the_typed_text_and_name_each_page_once() {
        let session = session();
        let hits = suggest(&session, " Garden ROSES ");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].kind, HitKind::Typed);
        assert_eq!(hits[0].title, "Garden ROSES");
        assert!(matches!(hits[1].kind, HitKind::Tab(_)));
        // The selected tab is not a destination, its favourite is.
        let hits = suggest(&session, "bread");
        assert_eq!(hits[1].kind, HitKind::Favourite);
        assert_eq!(hits.len(), 2);
        assert_eq!(suggest(&session, "").len(), 2);
        assert_eq!(suggest(&session, "nothing here").len(), 1);
    }

    #[test]
    fn search_engines_keep_one_query_placeholder() {
        for index in 0..2 {
            let engine = Engine::from_index(index);
            assert_eq!(engine.index(), index);
            assert!(valid_search(engine.template()));
        }
        let mut custom = Engine::from_index(2);
        assert!(!valid_search(custom.template()));
        custom.set_template(" https://search.example/?q={query} ");
        assert!(valid_search(custom.template()) && custom.valid());
        custom.set_template(&"é".repeat(4000));
        assert!(custom.valid());
        assert!(!valid_search("http://search.example/?q={query}"));
    }
}
