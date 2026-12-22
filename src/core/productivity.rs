use super::*;

pub const MAX_WORKSPACES: usize = 6;
/// Colors a workspace can have.
pub const TINTS: usize = 6;
/// Favourites shown at the top of the sidebar.
pub const MAX_TILES: usize = 4;
/// Visited pages that are remembered.
const MAX_ENTRIES: usize = 160;
/// Enough for an import. The session file stays well below its size limit.
const MAX_FAVOURITES: usize = 2000;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Workspace {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub selected: Id,
    /// None keeps the color that comes with the ID.
    #[serde(default)]
    pub color: Option<u8>,
}

impl Workspace {
    pub fn tint(&self) -> usize {
        self.color.map_or(self.id as usize, usize::from) % TINTS
    }
}

pub(super) fn initial_workspaces() -> Vec<Workspace> {
    vec![Workspace {
        id: 0,
        name: "Personal".into(),
        selected: 0,
        color: None,
    }]
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PageRecord {
    pub url: String,
    pub title: String,
    /// Last visit in seconds since 1970. Zero when unknown.
    #[serde(default)]
    pub time: u64,
    /// A favourite shown at the top of the sidebar.
    #[serde(default)]
    pub tile: bool,
    /// Folder of an imported favourite, such as "Work / Rust".
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
}

/// A favourite of another browser.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub folder: String,
}

pub fn clean_label(input: &str, limit: usize) -> String {
    input
        .trim()
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(c as u32, 0x061c | 0x200e..=0x200f | 0x202a..=0x202e | 0x2066..=0x2069)
        })
        .take(limit)
        .collect()
}

impl Session {
    pub fn current_workspace(&self) -> Id {
        self.tabs
            .iter()
            .find(|t| t.id == self.active)
            .map_or(0, |t| t.workspace)
    }

    pub fn workspace_tabs(&self) -> impl Iterator<Item = &Tab> {
        let workspace = self.current_workspace();
        self.tabs
            .iter()
            .filter(move |t| t.workspace == workspace && t.pinned)
            .chain(
                self.tabs
                    .iter()
                    .filter(move |t| t.workspace == workspace && !t.pinned),
            )
    }

    pub fn open_workspace(&mut self, id: Id, start: &str) -> bool {
        let Some(workspace) = self.workspaces.iter().find(|w| w.id == id) else {
            return false;
        };
        let existing = self
            .tabs
            .iter()
            .find(|t| t.workspace == id && t.id == workspace.selected)
            .or_else(|| self.tabs.iter().find(|t| t.workspace == id))
            .map(|t| t.id);
        if let Some(tab) = existing {
            self.select(tab);
        } else {
            self.new_in_workspace(start.to_owned(), id);
        }
        true
    }

    /// Color of the shell for the selected tab's workspace.
    pub fn tint(&self) -> usize {
        let id = self.current_workspace();
        self.workspaces
            .iter()
            .find(|w| w.id == id)
            .map_or(0, Workspace::tint)
    }

    /// The first color no workspace uses yet.
    pub fn free_tint(&self) -> usize {
        (0..TINTS)
            .find(|tint| self.workspaces.iter().all(|w| w.tint() != *tint))
            .unwrap_or(0)
    }

    pub fn workspace_name(&self, id: Id) -> &str {
        self.workspaces
            .iter()
            .find(|w| w.id == id)
            .map_or("", |w| &w.name)
    }

    pub fn default_workspace_name(&self) -> String {
        format!("Workspace {}", self.workspaces.len() + 1)
    }

    /// Adds a workspace without opening it. None when there are six already.
    pub fn add_workspace(&mut self, name: &str, tint: usize) -> Option<Id> {
        if self.workspaces.len() == MAX_WORKSPACES {
            return None;
        }
        let id = self.workspaces.iter().map(|w| w.id).max().unwrap_or(0) + 1;
        let name = Some(clean_label(name, 32)).filter(|name| !name.is_empty());
        self.workspaces.push(Workspace {
            id,
            name: name.unwrap_or_else(|| self.default_workspace_name()),
            selected: 0,
            color: Some((tint % TINTS) as u8),
        });
        Some(id)
    }

    /// Moves the tabs, open or recently closed, to a neighbour and removes the
    /// workspace. Returns that neighbour. The last workspace stays.
    pub fn delete_workspace(&mut self, id: Id) -> Option<Id> {
        let index = self.workspaces.iter().position(|w| w.id == id)?;
        let neighbour = if index > 0 { index - 1 } else { 1 };
        let target = self.workspaces.get(neighbour)?.id;
        let closed = self.closed.iter_mut().map(|(_, tab)| tab);
        for tab in self.tabs.iter_mut().chain(closed) {
            if tab.workspace == id {
                tab.workspace = target;
            }
        }
        self.workspaces.remove(index);
        self.select(self.active);
        Some(target)
    }

    pub fn next_workspace(&self, step: isize) -> Id {
        let current = self
            .workspaces
            .iter()
            .position(|w| w.id == self.current_workspace())
            .unwrap_or(0);
        self.workspaces
            [(current as isize + step).rem_euclid(self.workspaces.len() as isize) as usize]
            .id
    }

    /// The selected tab stays selected, so its workspace opens with it.
    pub fn move_tab(&mut self, id: Id, workspace: Id) {
        if !self.workspaces.iter().any(|w| w.id == workspace) {
            return;
        }
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.workspace = workspace;
        }
        self.select(self.active);
    }

    pub fn rename_workspace(&mut self, id: Id, name: &str) {
        let name = clean_label(name, 32);
        if !name.is_empty()
            && let Some(workspace) = self.workspaces.iter_mut().find(|w| w.id == id)
        {
            workspace.name = name;
        }
    }

    pub fn reorder_workspace(&mut self, id: Id, offset: isize) {
        if let Some(index) = self.workspaces.iter().position(|w| w.id == id)
            && let Some(other) = index.checked_add_signed(offset)
            && other < self.workspaces.len()
        {
            self.workspaces.swap(index, other);
        }
    }

    pub fn reorder_tab(&mut self, id: Id, offset: isize) {
        let Some(index) = self.tabs.iter().position(|t| t.id == id) else {
            return;
        };
        let tab = &self.tabs[index];
        let candidates = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, other)| other.workspace == tab.workspace && other.pinned == tab.pinned)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let current = candidates.iter().position(|&i| i == index).unwrap_or(0);
        if let Some(other) = current
            .checked_add_signed(offset)
            .and_then(|i| candidates.get(i))
        {
            self.tabs.swap(index, *other);
        }
    }

    pub fn toggle_pin(&mut self, id: Id) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.pinned = !tab.pinned;
        }
    }

    /// Adds or removes the page of a tab. A new favourite takes a free place in
    /// the sidebar.
    pub fn toggle_favorite(&mut self, id: Id) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == id) else {
            return;
        };
        if let Some(index) = self.favorites.iter().position(|entry| entry.url == tab.url) {
            self.favorites.remove(index);
        } else if safe_url(&tab.url) {
            let entry = PageRecord {
                url: tab.url.clone(),
                title: tab.title.clone(),
                time: 0,
                tile: self.tiles().count() < MAX_TILES,
                folder: String::new(),
            };
            self.favorites.insert(0, entry);
            self.favorites.truncate(MAX_FAVOURITES);
        }
    }

    /// Adds favourites after the present ones, in their order. Returns how many
    /// were added, and how many had no room. Pages already saved are skipped.
    pub fn import_favorites(&mut self, found: Vec<Bookmark>) -> (usize, usize) {
        let mut known: HashSet<String> = self.favorites.iter().map(|p| p.url.clone()).collect();
        let (mut added, mut left) = (0, 0);
        for page in found {
            if !safe_url(&page.url) || !known.insert(page.url.clone()) {
                continue;
            }
            if self.favorites.len() == MAX_FAVOURITES {
                left += 1;
                continue;
            }
            self.favorites.push(PageRecord {
                url: page.url,
                title: page.title,
                time: 0,
                tile: false,
                folder: page.folder,
            });
            added += 1;
        }
        (added, left)
    }

    pub fn favorite(&self, url: &str) -> bool {
        self.favorites.iter().any(|entry| entry.url == url)
    }

    pub fn tiles(&self) -> impl Iterator<Item = &PageRecord> {
        self.favorites.iter().filter(|page| page.tile)
    }

    pub fn toggle_tile(&mut self, url: &str) {
        let full = self.tiles().count() >= MAX_TILES;
        if let Some(page) = self.favorites.iter_mut().find(|page| page.url == url) {
            page.tile = !page.tile && !full;
        }
    }

    /// Earlier versions showed the four most recent favourites.
    pub(super) fn choose_tiles(&mut self) {
        if !std::mem::replace(&mut self.tiles_chosen, true) {
            for page in self.favorites.iter_mut().take(MAX_TILES) {
                page.tile = true;
            }
        }
    }

    pub fn record_visit(&mut self, tab: Id) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab && !t.private) else {
            return;
        };
        let entry = PageRecord {
            url: tab.url.clone(),
            title: tab.title.clone(),
            time: now(),
            tile: false,
            folder: String::new(),
        };
        self.history.retain(|old| old.url != entry.url);
        self.history.insert(0, entry);
        self.history.truncate(MAX_ENTRIES);
    }

    pub(super) fn valid_productivity(&self) -> bool {
        let mut ids = HashSet::new();
        !self.workspaces.is_empty()
            && self.workspaces.len() <= MAX_WORKSPACES
            && self.workspaces.iter().all(|w| {
                w.id <= 1_000_000
                    && ids.insert(w.id)
                    && !w.name.is_empty()
                    && w.name == clean_label(&w.name, 32)
            })
            && self.tabs.iter().all(|t| ids.contains(&t.workspace))
            && self.closed.len() <= MAX_RECENTLY_CLOSED
            && self.closed.iter().all(|(_, t)| {
                t.id > 0 && t.id < self.next_id && ids.contains(&t.workspace) && safe_url(&t.url)
            })
            && self.history.len() <= MAX_ENTRIES
            && self.favorites.len() <= MAX_FAVOURITES
            && self.tiles().count() <= MAX_TILES
            && self.engine.valid()
            && self
                .history
                .iter()
                .chain(&self.favorites)
                .all(|p| safe_url(&p.url))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_moving_and_reopening_keep_workspace_membership() {
        let start = "https://example.com/";
        let mut session = Session::fresh(start);
        let personal = session.active;
        let reading = session.new_tab(start.to_owned());
        session.toggle_pin(reading);
        assert_eq!(
            session.workspace_tabs().map(|t| t.id).collect::<Vec<_>>(),
            [reading, personal]
        );

        let added = session.add_workspace("", 3).unwrap();
        assert!(session.open_workspace(added, start));
        assert_eq!(session.tint(), 3);
        let work = session.active;
        let notes = session.new_tab("https://example.org/".to_owned());
        session.rename_workspace(added, "  Project  ");
        assert_eq!(session.workspaces[1].name, "Project");
        session.reorder_workspace(added, -1);
        assert_eq!(session.workspaces[0].id, 1);
        session.cycle(1);
        assert_eq!(session.active, work);
        assert!(session.open_workspace(0, start));
        assert_eq!(session.active, reading);

        session.move_tab(reading, 1);
        assert_eq!(session.current_workspace(), 1);
        session.close(reading);
        assert_eq!(session.reopen(), Some(reading));
        assert_eq!(session.active().workspace, 1);
        assert!(session.active().pinned);
        assert!(session.tabs.iter().any(|t| t.id == notes));
        session.move_tab(notes, 0);
        assert_eq!(session.active, reading);
        session.move_tab(notes, 99);
        assert!(session.valid());
    }

    #[test]
    fn deleting_a_workspace_keeps_its_tabs() {
        let start = "https://example.com/";
        let mut session = Session::fresh(start);
        assert_eq!(session.delete_workspace(0), None);
        let work = session.add_workspace("Work", session.free_tint()).unwrap();
        session.open_workspace(work, start);
        let kept = session.active;
        let closed = session.new_tab(start.to_owned());
        session.close(closed);
        assert_eq!(session.delete_workspace(work), Some(0));
        assert_eq!((session.active, session.current_workspace()), (kept, 0));
        assert_eq!(session.tabs.len(), 2);
        assert!(session.valid());
        assert_eq!(session.reopen(), Some(closed));
        assert_eq!(session.current_workspace(), 0);
        for _ in 1..MAX_WORKSPACES {
            assert!(session.add_workspace("", session.free_tint()).is_some());
        }
        assert_eq!(session.add_workspace("", 0), None);
        let mut tints: Vec<_> = session.workspaces.iter().map(Workspace::tint).collect();
        tints.sort_unstable();
        assert_eq!(tints, [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn four_favourites_at_most_stay_in_the_sidebar() {
        let mut session = Session::fresh("https://example.com/");
        for index in 0..6 {
            let tab = session.new_tab(format!("https://example.org/{index}"));
            session.toggle_favorite(tab);
        }
        assert_eq!(session.tiles().count(), MAX_TILES);
        session.toggle_tile("https://example.org/5");
        assert_eq!(session.tiles().count(), MAX_TILES);
        session.toggle_tile("https://example.org/0");
        session.toggle_tile("https://example.org/5");
        assert!(session.tiles().any(|p| p.url.ends_with("/5")));
        // A session from an earlier version keeps the tiles it showed.
        for page in &mut session.favorites {
            page.tile = false;
        }
        session.tiles_chosen = false;
        session.choose_tiles();
        assert_eq!(session.tiles().count(), MAX_TILES);
        assert!(session.valid());
    }

    #[test]
    fn an_import_adds_new_pages_once_and_stops_when_full() {
        let page = |index: usize| Bookmark {
            url: format!("https://example.org/{index}"),
            title: String::new(),
            folder: "Work".into(),
        };
        let mut session = Session::fresh("https://example.org/1");
        session.toggle_favorite(session.active);
        assert_eq!(
            session.import_favorites(vec![page(1), page(2), page(2), page(3)]),
            (2, 0)
        );
        let urls: Vec<_> = session.favorites.iter().map(|p| p.url.as_str()).collect();
        assert_eq!(
            urls[1..],
            ["https://example.org/2", "https://example.org/3"]
        );
        assert_eq!(session.tiles().count(), 1);
        let many = (0..MAX_FAVOURITES + 5).map(page).collect();
        assert_eq!(session.import_favorites(many), (MAX_FAVOURITES - 3, 5));
        assert!(session.valid());
    }

    #[test]
    fn protected_snapshot_restores_new_metadata_and_accepts_v4_data() {
        let start = "https://example.com/";
        let legacy = r#"{"tabs":[{"id":1,"url":"https://example.com/","title":"Home"}],"active":1,"next_id":2}"#;
        let mut session: Session = serde_json::from_str(legacy).unwrap();
        assert!(session.valid());
        assert_eq!(session.current_workspace(), 0);
        let work = session.add_workspace("Office", 4).unwrap();
        assert!(session.open_workspace(work, start));
        session.compact = true;
        session.toggle_favorite(session.active);
        session.record_visit(session.active);
        let closed = session.new_tab("https://example.org/".to_owned());
        session.close(closed);
        let bytes = serde_json::to_vec(&session).unwrap();
        let mut restored: Session = serde_json::from_slice(&bytes).unwrap();
        assert!(restored.valid());
        assert_eq!(restored.workspaces, session.workspaces);
        assert!(restored.compact);
        assert!(restored.favorite(start));
        assert_eq!(restored.history[0].url, start);
        assert!(restored.history[0].time > 0);
        assert_eq!(restored.reopen(), Some(closed));
        assert_eq!(restored.active().workspace, 1);
    }
}
