use crate::assistant::Setup;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use url::Url;

mod clock;
mod downloads;
mod icons;
mod modules;
mod permissions;
mod productivity;
mod search;
mod view;
pub use crate::policy::Limits;
pub use clock::{Moment, now};
pub use downloads::{Download, Downloads, Progress, file_name};
pub use icons::{Favicon, Icons, same_host};
pub use modules::{Added, Module, Passwords, VaultAct};
pub use permissions::{Answer, Permission, SiteRule, origin, permission_question};
pub use productivity::{
    Bookmark, MAX_TILES, MAX_WORKSPACES, PageRecord, TINTS, Workspace, clean_label,
};
pub use search::{Engine, Hit, HitKind, find, suggest};
pub use view::{
    Choice, Failure, FailureKind, Field, Key, Page, Popup, Section, TabAct, VaultField, Zoom,
    zoom_level, zoom_percent,
};

pub type Id = u64;

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    New,
    NewPrivate,
    Select(Id),
    Close,
    Reopen,
    ReopenClosed(Id),
    Next,
    Previous,
    Back,
    Forward,
    Reload,
    Print,
    Stop,
    Go(String),
    Zoom(Zoom),
    OpenSaved(String),
    OpenFavorite(String),
    /// Acts on the selected tab.
    Active(TabAct),
    Tab(Id, TabAct),
    CloseTab(Id),

    Show(Popup),
    Dismiss,
    OpenPage(Page),
    ClosePage,
    Find,
    FindStep(bool),
    CloseFind,
    Typed(Field, String),
    /// Enter in a field, with Shift.
    Enter(Field, bool),
    Key(Key),
    /// Opens the list of a setting.
    Choose(Choice),
    /// Picks one of its entries.
    Chosen(Choice, usize),
    /// A right click, in screen coordinates.
    Context(i32, i32),
    /// The wheel turned at a point of the screen, by a number of pixels.
    Wheel(i32, i32, i32),
    /// A mouse button went down at a point of the screen, while the address
    /// field was open.
    Pressed(i32, i32),
    /// The middle button went down, or up again when false.
    Middle(i32, i32, bool),
    /// A page took the keyboard while a panel was open.
    KeepKeyboard,
    /// A control received the focus.
    Focused,
    /// Moves the keyboard to the next part of the window, or to the previous one.
    NextArea(bool),
    CloseToast(u64),

    Workspace(Id),
    CycleWorkspace(isize),
    CreateWorkspace,
    EditWorkspace,
    Tint(usize),
    ShiftWorkspace(Id, isize),
    DeleteWorkspace(Id),

    SetTheme(Theme),
    ToggleTheme,
    ToggleSidebar,
    DeleteFavorite(String),
    /// Takes the favourites of another browser, by its place in the list.
    Import(usize),
    ToggleTile(String),
    DeleteVisit(String),
    DeleteClosed(Id),
    /// Lengthens the history shown.
    ShowOlder,

    CancelDownload(u32),
    ShowDownload(u32),
    ClearDownloads,
    DiscardDownloads,

    Permission(Answer),
    ResetSite,
    ForgetSite(String),
    ToggleAds,
    BlockAdsAgain(String),
    /// Turns a module on or off.
    ToggleModule(Module),
    AddPasswords,
    /// Forgets the account on this PC too.
    RemovePasswords,
    Vault(VaultAct),
    ToggleSleep,
    ToggleUpdates,
    /// Copies what one assistant needs to start Coeur.
    CopySetup(Setup),
    NewAssistantKey,
    StopAssistant,
    EraseAssistant,
    /// Looks for a new version, and downloads it when asked to.
    CheckUpdates(bool),
    RestartToUpdate,
    /// Chooses what the dialog erases: everything, or only the history.
    EraseAll(bool),
    Erase,

    OpenLicences,
    MinimizeWindow,
    MaximizeWindow,
    CloseWindow,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Tab {
    pub id: Id,
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub protected: bool,
    #[serde(default)]
    pub workspace: Id,
    #[serde(default)]
    pub pinned: bool,
    /// Reading position in CSS pixels, kept while the page sleeps.
    #[serde(default)]
    pub position: Option<[i32; 2]>,
    /// When the tab was closed, in seconds since 1970.
    #[serde(default)]
    pub closed_at: u64,
    /// Icon of its page among those of the same host. Zero when unknown.
    #[serde(default)]
    pub icon: Id,
    /// Address of the sidebar favourite whose page this is. Such a page belongs
    /// to no workspace: `workspace` is the last one it was shown in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub favorite: String,
    /// Lives in memory only. `Session::stored` leaves these tabs out.
    #[serde(skip)]
    pub private: bool,
}

impl Tab {
    /// Whether the tab is in the list of its workspace.
    pub fn listed(&self) -> bool {
        self.favorite.is_empty()
    }

    pub fn shown_title(&self) -> std::borrow::Cow<'_, str> {
        match (self.private, self.title.as_str()) {
            (false, title) => title.into(),
            (true, "") => "Private".into(),
            (true, title) => format!("Private · {title}").into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Light,
    #[default]
    Dark,
}

impl Theme {
    pub fn toggled(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Session {
    pub tabs: Vec<Tab>,
    /// The empty session uses 0 to represent the absence of an active tab.
    pub active: Id,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default = "productivity::initial_workspaces")]
    pub workspaces: Vec<Workspace>,
    #[serde(default)]
    pub favorites: Vec<PageRecord>,
    #[serde(default)]
    pub history: Vec<PageRecord>,
    #[serde(default)]
    pub permissions: Vec<SiteRule>,
    /// Origins where ads and trackers are not blocked.
    #[serde(default)]
    pub ads_allowed: Vec<String>,
    #[serde(default)]
    pub blocking_off: bool,
    #[serde(default)]
    pub passwords: Passwords,
    #[serde(default)]
    pub compact: bool,
    #[serde(default)]
    pub engine: Engine,
    #[serde(default)]
    pub limits: crate::policy::Limits,
    /// Unused tabs stay loaded.
    #[serde(default)]
    pub sleep_off: bool,
    /// New versions are neither looked for nor installed unasked.
    #[serde(default)]
    pub updates_off: bool,
    /// When GitHub last answered, in seconds since 1970.
    #[serde(default)]
    pub updates_checked: u64,
    /// False in sessions saved before favourites had a place in the sidebar.
    #[serde(default)]
    pub(super) tiles_chosen: bool,
    /// In a file of their own.
    #[serde(skip)]
    pub icons: Icons,
    next_id: Id,
    #[serde(default)]
    closed: VecDeque<(usize, Tab)>,
}

const SESSION_FILE: &str = "tabs.dat";
const MAX_SESSION_BYTES: u64 = 8 * 1024 * 1024;
const MAX_RECENTLY_CLOSED: usize = 32;
static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl Session {
    pub fn fresh(start: &str) -> Self {
        let mut session = Self {
            tabs: Vec::new(),
            active: 0,
            theme: Theme::default(),
            workspaces: productivity::initial_workspaces(),
            favorites: Vec::new(),
            history: Vec::new(),
            permissions: Vec::new(),
            ads_allowed: Vec::new(),
            blocking_off: false,
            passwords: Passwords::default(),
            compact: false,
            engine: Engine::default(),
            limits: Default::default(),
            sleep_off: false,
            updates_off: false,
            updates_checked: 0,
            tiles_chosen: true,
            icons: Icons::default(),
            next_id: 1,
            closed: VecDeque::new(),
        };
        session.new_tab(start.to_owned());
        session
    }

    pub fn load(dir: &Path, start: &str) -> Result<Self, String> {
        let file = match File::open(dir.join(SESSION_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::fresh(start)),
            Err(error) => return Err(format!("Could not open session ({:?})", error.kind())),
        };
        let mut bytes = Vec::new();
        file.take(MAX_SESSION_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| format!("Could not read session ({:?})", error.kind()))?;
        if bytes.len() as u64 > MAX_SESSION_BYTES {
            return Err("Session exceeds the storage size limit".to_owned());
        }
        let bytes = crate::storage::unprotect(&bytes)?;
        let mut session: Self =
            serde_json::from_slice(&bytes).map_err(|_| "Session data is unreadable".to_owned())?;
        if !session.valid() {
            return Err("Session contains invalid tab data".to_owned());
        }
        session.choose_tiles();
        session.settle_favorite_pages();
        session.select(session.active);
        session.icons = Icons::load(dir);
        Ok(session)
    }

    pub fn save(&self, dir: &Path) -> Result<(), String> {
        if !self.valid() {
            return Err("Session contains invalid tab data".to_owned());
        }
        let bytes = serde_json::to_vec(&self.stored())
            .map_err(|_| "Could not encode session".to_owned())?;
        if bytes.len() as u64 > MAX_SESSION_BYTES {
            return Err("Session exceeds the storage size limit".to_owned());
        }
        let bytes = crate::storage::protect(&bytes)?;
        if bytes.len() as u64 > MAX_SESSION_BYTES {
            return Err("Protected session exceeds the storage size limit".to_owned());
        }
        write_file(dir, SESSION_FILE, &bytes)?;
        self.icons.save(dir, &self.icon_hosts())
    }

    /// What may be written to disk.
    fn stored(&self) -> Self {
        let mut stored = self.clone();
        stored.tabs.retain(|tab| !tab.private);
        if !stored.tabs.iter().any(|tab| tab.id == stored.active) {
            let selected = |tab: &&Tab| stored.workspaces.iter().any(|w| w.selected == tab.id);
            let next = stored.tabs.iter().find(selected).or(stored.tabs.first());
            stored.active = next.map_or(0, |tab| tab.id);
        }
        stored
    }

    fn valid(&self) -> bool {
        let mut ids = HashSet::with_capacity(self.tabs.len());
        self.next_id > 0
            && self.next_id <= u64::MAX / 2
            && self.valid_productivity()
            && self.valid_permissions()
            && self.passwords.valid()
            && self.tabs.iter().all(|tab| {
                tab.id > 0 && tab.id < self.next_id && ids.insert(tab.id)
                    // A private tab has no address before its first page.
                    && (safe_url(&tab.url) || (tab.private && tab.url.is_empty()))
            })
            && self.closed.iter().all(|(_, tab)| ids.insert(tab.id))
            && if self.tabs.is_empty() {
                self.active == 0
            } else {
                ids.contains(&self.active)
            }
    }

    pub fn new_tab(&mut self, url: String) -> Id {
        self.add_tab(url, self.current_workspace(), String::new())
    }

    /// An empty address opens the start page of private tabs.
    pub fn new_private_tab(&mut self, url: String) -> Id {
        let id = self.new_tab(url);
        if let Some(tab) = self.tabs.last_mut() {
            tab.private = true;
        }
        id
    }

    pub fn has_private_tabs(&self) -> bool {
        self.tabs.iter().any(|tab| tab.private)
    }

    fn add_tab(&mut self, url: String, workspace: Id, favorite: String) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab {
            id,
            url,
            title: String::new(),
            protected: false,
            workspace,
            pinned: false,
            position: None,
            closed_at: 0,
            icon: 0,
            favorite,
            private: false,
        });
        self.select(id);
        id
    }

    pub fn select(&mut self, id: Id) -> bool {
        let current = self.tabs.iter().find(|tab| tab.id == self.active);
        let current = current.map(|tab| tab.workspace);
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id) else {
            return false;
        };
        if !tab.listed() {
            // It opens where the user is. The workspace keeps its own tab.
            tab.workspace = current.unwrap_or(tab.workspace);
        } else if let Some(w) = self.workspaces.iter_mut().find(|w| w.id == tab.workspace) {
            w.selected = id;
        }
        self.active = id;
        true
    }

    pub fn close(&mut self, id: Id) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        let mut removed = self.tabs.remove(index);
        removed.closed_at = now();
        let workspace = removed.workspace;
        let favorite = !removed.listed();
        if !removed.private {
            self.closed.push_back((index, removed));
        }
        if self.closed.len() > MAX_RECENTLY_CLOSED {
            self.closed.pop_front();
        }
        if self.active == id {
            let here = |t: &&Tab| t.listed() && t.workspace == workspace;
            // The page of a favourite gives way to the tab it was opened over.
            let next = favorite
                .then(|| self.tab_of(workspace))
                .flatten()
                .or_else(|| self.tabs[index..].iter().find(here).map(|t| t.id))
                .or_else(|| self.tabs[..index].iter().rev().find(here).map(|t| t.id))
                .or_else(|| self.workspaces.iter().find_map(|w| self.tab_of(w.id)))
                .or_else(|| self.tabs.first().map(|t| t.id));
            if let Some(next) = next {
                // Only favourites are left: the workspace stays the same.
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == next && !t.listed()) {
                    tab.workspace = workspace;
                }
                self.select(next);
            } else {
                self.active = 0;
            }
        }
    }

    pub fn reopen(&mut self) -> Option<Id> {
        let (index, mut tab) = self.closed.pop_back()?;
        if self.tabs.iter().any(|t| t.favorite == tab.favorite) {
            // Its favourite was opened again since.
            tab.favorite.clear();
        }
        let id = tab.id;
        self.tabs.insert(index.min(self.tabs.len()), tab);
        self.settle_favorite_pages();
        self.select(id);
        Some(id)
    }

    /// Tabs that can be reopened, most recent first.
    pub fn recently_closed(&self) -> impl Iterator<Item = &Tab> {
        self.closed.iter().rev().map(|(_, tab)| tab)
    }

    pub fn reopen_closed(&mut self, id: Id) -> Option<Id> {
        let index = self.closed.iter().position(|(_, tab)| tab.id == id)?;
        let entry = self.closed.remove(index)?;
        self.closed.push_back(entry);
        self.reopen()
    }

    pub fn forget_closed(&mut self, id: Id) {
        self.closed.retain(|(_, tab)| tab.id != id);
    }

    pub fn cycle(&mut self, delta: isize) {
        let order: Vec<_> = self.workspace_tabs().map(|t| t.id).collect();
        if let Some(index) = order.iter().position(|id| *id == self.active) {
            let position = (index as isize + delta).rem_euclid(order.len() as isize);
            self.select(order[position as usize]);
        } else if let Some(tab) = self.tab_of(self.current_workspace()) {
            // Back from the page of a favourite.
            self.select(tab);
        }
    }

    /// The caller must handle an empty session before requesting its active tab.
    pub fn active(&self) -> &Tab {
        self.tabs
            .iter()
            .find(|tab| tab.id == self.active)
            .expect("non-empty session has an active tab")
    }
}

/// Replaces a file of the profile in one step.
fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    let (temp, mut file) = loop {
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = dir.join(format!(".{name}-{}-{sequence}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => break (temp, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("Could not write {name} ({:?})", error.kind())),
        }
    };
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let committed = written.and_then(|()| fs::rename(&temp, dir.join(name)));
    if let Err(error) = committed {
        let _ = fs::remove_file(temp);
        return Err(format!("Could not save {name} ({:?})", error.kind()));
    }
    Ok(())
}

fn parse_web_url(value: &str) -> Option<Url> {
    if value.contains(['\\', ' ']) || value.chars().any(char::is_control) {
        return None;
    }
    let (scheme, address) = value.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
        return None;
    }
    let authority = address.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let url = Url::parse(value).ok()?;
    (url.host().is_some() && url.username().is_empty() && url.password().is_none()).then_some(url)
}

pub fn safe_url(value: &str) -> bool {
    parse_web_url(value).is_some()
}

pub fn resolve(input: &str, engine: &Engine) -> Result<String, String> {
    resolve_with_search(input, || match std::env::var("COEUR_BROWSER_SEARCH") {
        Ok(template) => Ok(template),
        Err(std::env::VarError::NotPresent) => Ok(engine.template().to_owned()),
        Err(_) => Err("Search URL is unreadable".to_owned()),
    })
}

/// Whether the text names a web address and would not start a search.
pub fn is_address(input: &str) -> bool {
    resolve_with_search(input, || Err(String::new())).is_ok()
}

/// Whether `template` can be used as a search address.
pub fn valid_search(template: &str) -> bool {
    resolve_with_search("two words", || Ok(template.to_owned())).is_ok()
}

fn resolve_with_search(
    input: &str,
    search_template: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    let value = input.trim();
    if value.is_empty() || input.chars().any(char::is_control) {
        return Err("Enter a web address or a search".to_owned());
    }
    if let Some(url) = parse_web_url(value) {
        return Ok(url.into());
    }
    if !value.chars().any(char::is_whitespace) {
        let authority = value.split(['/', '?', '#']).next().unwrap_or_default();
        let host = authority
            .rsplit_once(':')
            .map_or(authority, |(host, _)| host);
        if (host.contains('.') || host.eq_ignore_ascii_case("localhost"))
            && let Some(url) = parse_web_url(&format!("https://{value}"))
        {
            return Ok(url.into());
        }
    }
    let first_word = value.split_whitespace().next().unwrap_or_default();
    if value.starts_with(['/', '\\']) || first_word.contains([':', '\\']) {
        return Err("Only HTTP and HTTPS addresses are supported".to_owned());
    }
    let template = search_template()?;
    let Some((before, after)) = template.split_once("{query}") else {
        return Err("Search URL must include a {query} placeholder".to_owned());
    };
    if !before.contains('?') || before.contains('#') || after.contains("{query}") {
        return Err("Search URL must contain one {query} placeholder in its query".to_owned());
    }
    let encoded = url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>();
    let target = format!("{before}{encoded}{after}");
    let url = parse_web_url(&target)
        .filter(|url| url.scheme() == "https")
        .ok_or_else(|| "Search URL must use HTTPS".to_owned())?;
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: &str = "https://example.com/";

    #[test]
    fn tab_transitions_and_last_tab() {
        let mut session = Session::fresh(START);
        let first = session.active;
        let second = session.new_tab("https://www.iana.org/".to_owned());
        let third = session.new_tab(START.to_owned());
        assert_eq!(session.active().id, third);
        session.cycle(1);
        assert_eq!(session.active, first);
        session.cycle(-1);
        assert_eq!(session.active, third);
        assert!(!session.select(0));
        assert!(session.select(second));
        session.close(first);
        assert_eq!(session.active, second);
        session.close(second);
        assert_eq!(session.active, third);
        session.close(third);
        assert_eq!(session.active, 0);
        assert!(session.tabs.is_empty());
        session.cycle(1);
        assert_eq!(session.reopen(), Some(third));
        assert_eq!(session.reopen(), Some(second));
        assert_eq!(session.reopen(), Some(first));
        assert_eq!(session.reopen(), None);
        assert_eq!(
            session.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>(),
            [first, second, third]
        );
    }

    #[test]
    fn session_round_trip_updates_atomically_and_rejects_bad_state() {
        let dir = std::env::temp_dir().join(format!(
            "coeur-browser-unit-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        struct TempDir(std::path::PathBuf);
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir = TempDir(dir);
        let mut session = Session::load(&dir.0, START).unwrap();
        let first = session.active;
        session.new_tab("https://www.iana.org/?q=synthetic-secret".to_owned());
        session.save(&dir.0).unwrap();
        session.tabs[0].protected = true;
        assert_eq!(session.theme, Theme::Dark);
        session.theme = session.theme.toggled();
        for index in 3..=101 {
            session.new_tab(format!("https://example.org/{index}"));
        }
        session.tabs[0].title = "Title with é".to_owned();
        session.tabs[1].position = Some([0, 1200]);
        session.select(first);
        session.save(&dir.0).unwrap();
        let mut restored = Session::load(&dir.0, START).unwrap();
        assert_eq!(restored.tabs, session.tabs);
        assert_eq!(restored.theme, Theme::Light);
        assert_eq!(restored.active, first);
        assert_eq!(restored.new_tab(START.to_owned()), 102);
        let path = dir.0.join(SESSION_FILE);
        let original = fs::read(&path).unwrap();
        let marker = b"synthetic-secret";
        assert!(!original.windows(marker.len()).any(|part| part == marker));
        let mut tampered = original.clone();
        *tampered.last_mut().unwrap() ^= 1;
        let invalid = crate::storage::protect(
            br#"{"tabs":[{"id":1,"title":"","url":"file:///test"}],"active":1,"next_id":2}"#,
        )
        .unwrap();
        for bad in [tampered, original[..original.len() / 2].to_vec(), invalid] {
            fs::write(&path, &bad).unwrap();
            assert!(Session::load(&dir.0, START).is_err());
            assert_eq!(fs::read(&path).unwrap(), bad);
        }
    }

    #[test]
    fn private_tabs_are_never_stored_or_recorded() {
        let mut session = Session::fresh(START);
        let normal = session.active;
        let private = session.new_private_tab("https://private.example/".to_owned());
        session.record_visit(private);
        assert!(session.history.is_empty());
        let stored = session.stored();
        assert!(stored.valid());
        assert_eq!((stored.tabs.len(), stored.active), (1, normal));
        session.close(normal);
        let stored = session.stored();
        assert!(stored.valid());
        assert_eq!((stored.tabs.len(), stored.active), (0, 0));
        session.close(private);
        assert!(!session.has_private_tabs());
        let empty = session.new_private_tab(String::new());
        assert!(session.valid());
        session.tabs[0].private = false;
        assert!(!session.valid());
        session.tabs[0].private = true;
        session.close(empty);
        assert_eq!(session.reopen(), Some(normal));
        assert_eq!(session.reopen(), None);
    }

    #[test]
    fn resolves_web_addresses_and_escapes_search_queries() {
        let configured = || Ok("https://search.example/?query={query}&fixed=1".to_owned());
        assert_eq!(
            resolve_with_search("example.org", configured).unwrap(),
            "https://example.org/"
        );
        assert_eq!(
            resolve_with_search("http://127.0.0.1:8000/test", configured).unwrap(),
            "http://127.0.0.1:8000/test"
        );
        assert_eq!(
            resolve_with_search("a & b", configured).unwrap(),
            "https://search.example/?query=a+%26+b&fixed=1"
        );
        for blocked in [
            "javascript:alert(1)",
            "file:///C:/",
            "C:\\Windows",
            "data:text/html,hi",
            "https://user:pass@example.org",
            "https://@example.org",
            "https:///example.org",
            "https://exam\nple.org",
        ] {
            assert!(
                resolve_with_search(blocked, configured).is_err(),
                "{blocked:?}"
            );
        }
        assert!(
            resolve_with_search("search words", || Ok(
                "http://example.org/?q={query}".to_owned()
            ))
            .is_err()
        );
        assert!(
            resolve_with_search("search words", || Ok(
                "https://{query}.example.org/".to_owned()
            ))
            .is_err()
        );
        assert!(
            resolve_with_search("example.org", || Err(
                "Invalid search configuration".to_owned()
            ))
            .is_ok()
        );
    }
}
