use super::*;

pub const MAX_WORKSPACES: usize = 6;
const MAX_ENTRIES: usize = 160;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Workspace {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub selected: Id,
}

pub(super) fn initial_workspaces() -> Vec<Workspace> {
    vec![Workspace {
        id: 0,
        name: "Personal".into(),
        selected: 0,
    }]
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PageRecord {
    pub url: String,
    pub title: String,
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

    pub fn add_workspace(&mut self, start: &str) -> bool {
        if self.workspaces.len() == MAX_WORKSPACES {
            return false;
        }
        let id = self.workspaces.iter().map(|w| w.id).max().unwrap_or(0) + 1;
        self.workspaces.push(Workspace {
            id,
            name: format!("Workspace {}", self.workspaces.len() + 1),
            selected: 0,
        });
        self.open_workspace(id, start)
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

    pub fn move_active(&mut self, workspace: Id) {
        let id = self.active;
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
            tab.workspace = workspace;
        }
        self.select(id);
    }

    pub fn rename_workspace(&mut self, name: &str) {
        let name = clean_label(name, 32);
        if !name.is_empty() {
            let id = self.current_workspace();
            if let Some(workspace) = self.workspaces.iter_mut().find(|w| w.id == id) {
                workspace.name = name;
            }
        }
    }

    pub fn reorder_workspace(&mut self, offset: isize) {
        let id = self.current_workspace();
        if let Some(index) = self.workspaces.iter().position(|w| w.id == id)
            && let Some(other) = index.checked_add_signed(offset)
            && other < self.workspaces.len()
        {
            self.workspaces.swap(index, other);
        }
    }

    pub fn reorder_tab(&mut self, offset: isize) {
        let Some(index) = self.tabs.iter().position(|t| t.id == self.active) else {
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

    pub fn toggle_pin(&mut self) {
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == self.active) {
            tab.pinned = !tab.pinned;
        }
    }

    pub fn toggle_favorite(&mut self) {
        let tab = self.active();
        if let Some(index) = self.favorites.iter().position(|entry| entry.url == tab.url) {
            self.favorites.remove(index);
        } else {
            let entry = PageRecord {
                url: tab.url.clone(),
                title: tab.title.clone(),
            };
            self.favorites.insert(0, entry);
            self.favorites.truncate(MAX_ENTRIES);
        }
    }

    pub fn favorite(&self, url: &str) -> bool {
        self.favorites.iter().any(|entry| entry.url == url)
    }

    pub fn record_visit(&mut self, tab: Id) {
        let Some(tab) = self.tabs.iter().find(|t| t.id == tab && !t.private) else {
            return;
        };
        let entry = PageRecord {
            url: tab.url.clone(),
            title: tab.title.clone(),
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
            && self.favorites.len() <= MAX_ENTRIES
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
        session.toggle_pin();
        assert_eq!(
            session.workspace_tabs().map(|t| t.id).collect::<Vec<_>>(),
            [reading, personal]
        );

        assert!(session.add_workspace(start));
        let work = session.active;
        let notes = session.new_tab("https://example.org/".to_owned());
        session.rename_workspace("  Project  ");
        assert_eq!(session.workspaces[1].name, "Project");
        session.reorder_workspace(-1);
        assert_eq!(session.workspaces[0].id, 1);
        session.cycle(1);
        assert_eq!(session.active, work);
        assert!(session.open_workspace(0, start));
        assert_eq!(session.active, reading);

        session.move_active(1);
        assert_eq!(session.current_workspace(), 1);
        session.close(reading);
        assert_eq!(session.reopen(), Some(reading));
        assert_eq!(session.active().workspace, 1);
        assert!(session.active().pinned);
        assert!(session.tabs.iter().any(|t| t.id == notes));
        assert!(session.valid());
    }

    #[test]
    fn protected_snapshot_restores_new_metadata_and_accepts_v4_data() {
        let start = "https://example.com/";
        let legacy = r#"{"tabs":[{"id":1,"url":"https://example.com/","title":"Home"}],"active":1,"next_id":2}"#;
        let mut session: Session = serde_json::from_str(legacy).unwrap();
        assert!(session.valid());
        assert_eq!(session.current_workspace(), 0);
        let work = session.add_workspace(start);
        assert!(work);
        session.rename_workspace("Office");
        session.compact = true;
        session.toggle_favorite();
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
        assert_eq!(restored.reopen(), Some(closed));
        assert_eq!(restored.active().workspace, 1);
    }
}
