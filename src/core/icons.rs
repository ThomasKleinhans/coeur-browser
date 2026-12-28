//! Icons of the sites in the tabs, favourites and history. They are kept small
//! and compressed, and are drawn only for what is on screen.
use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::collections::HashMap;
use std::rc::Rc;

const ICONS_FILE: &str = "icons.dat";
/// More than a picture of 32 by 32 pixels takes without compression.
const MAX_BYTES: usize = 6 * 1024;
const MAX_ICONS: usize = 512;
/// Some hosts have one icon for each of their applications.
const MAX_PER_HOST: usize = 4;
const MAX_FILE: u64 = 8 * 1024 * 1024;
/// A longer address, such as a picture inside the address itself, is not kept.
const MAX_ADDRESS: usize = 512;
/// Seconds before a known icon is asked for again.
const FRESH: u64 = 7 * 24 * 3600;

/// One icon, compressed as PNG. The number changes with the picture.
#[derive(Clone)]
pub struct Favicon {
    pub id: Id,
    pub png: Rc<[u8]>,
}

impl PartialEq for Favicon {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Favicon {}

// Names the drawings that can be used again.
impl std::fmt::Debug for Favicon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Favicon({})", self.id)
    }
}

#[derive(Clone, Debug)]
struct Entry {
    icon: Favicon,
    /// Where it came from. Empty when that is not worth keeping.
    address: String,
    /// When it was last downloaded, in seconds since 1970.
    time: u64,
}

#[derive(Deserialize, Serialize)]
struct Stored {
    id: Id,
    host: String,
    address: String,
    time: u64,
    png: String,
}

/// Icons by host, the latest of each host last.
#[derive(Clone, Debug, Default)]
pub struct Icons {
    hosts: HashMap<String, Vec<Entry>>,
    last: Id,
}

/// The same for both schemes and with or without `www`.
fn host_of(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let host = url.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

pub fn same_host(a: &str, b: &str) -> bool {
    host_of(a).is_some_and(|host| host_of(b) == Some(host))
}

impl Icons {
    /// The icon `id` if it belongs to the host of this page, or else the latest
    /// one of that host.
    pub fn find(&self, page: &str, id: Id) -> Option<Favicon> {
        if self.hosts.is_empty() {
            return None;
        }
        let entries = self.hosts.get(&host_of(page)?)?;
        let own = entries.iter().find(|entry| entry.icon.id == id);
        own.or(entries.last()).map(|entry| entry.icon.clone())
    }

    /// The icon downloaded from this address not long ago.
    fn known(&self, page: &str, address: &str, now: u64) -> Option<Id> {
        let entries = self.hosts.get(&host_of(page)?)?;
        let entry = entries.iter().find(|entry| entry.address == address)?;
        (now.saturating_sub(entry.time) < FRESH).then_some(entry.icon.id)
    }

    fn add(&mut self, page: &str, address: &str, png: &[u8], now: u64) -> Option<Id> {
        if png.is_empty() || png.len() > MAX_BYTES {
            return None;
        }
        let entries = self.hosts.entry(host_of(page)?).or_default();
        let address = if address.len() > MAX_ADDRESS || address.starts_with("data:") {
            ""
        } else {
            address
        };
        let same = entries.iter().position(|entry| *entry.icon.png == *png);
        let icon = match same {
            Some(index) => entries.remove(index).icon,
            None => {
                self.last += 1;
                Favicon {
                    id: self.last,
                    png: png.into(),
                }
            }
        };
        // The address now has another picture.
        entries.retain(|entry| address.is_empty() || entry.address != address);
        if entries.len() == MAX_PER_HOST {
            entries.remove(0);
        }
        let id = icon.id;
        entries.push(Entry {
            icon,
            address: address.to_owned(),
            time: now,
        });
        Some(id)
    }

    fn len(&self) -> usize {
        self.hosts.values().map(Vec::len).sum()
    }

    fn keep(&mut self, hosts: &HashSet<String>) {
        self.hosts.retain(|host, _| hosts.contains(host));
    }

    fn drop_oldest(&mut self) {
        let time = |entries: &Vec<Entry>| entries.last().map_or(0, |entry| entry.time);
        let oldest = self.hosts.iter().min_by_key(|(_, entries)| time(entries));
        if let Some(host) = oldest.map(|(host, _)| host.clone()) {
            self.hosts.remove(&host);
        }
    }

    /// A damaged file only costs the icons, which come back with the pages.
    pub(super) fn load(dir: &Path) -> Self {
        let read = || -> Option<Vec<Stored>> {
            let mut bytes = Vec::new();
            let file = File::open(dir.join(ICONS_FILE)).ok()?;
            file.take(MAX_FILE).read_to_end(&mut bytes).ok()?;
            serde_json::from_slice(&crate::storage::unprotect(&bytes).ok()?).ok()
        };
        let mut icons = Self::default();
        let mut ids = HashSet::new();
        for stored in read().unwrap_or_default().into_iter().take(MAX_ICONS) {
            let Ok(png) = STANDARD.decode(&stored.png) else {
                continue;
            };
            let entries = icons.hosts.entry(stored.host).or_default();
            if png.len() > MAX_BYTES
                || entries.len() == MAX_PER_HOST
                || stored.id > u64::MAX / 2
                || !ids.insert(stored.id)
            {
                continue;
            }
            icons.last = icons.last.max(stored.id);
            entries.push(Entry {
                icon: Favicon {
                    id: stored.id,
                    png: png.into(),
                },
                address: stored.address,
                time: stored.time,
            });
        }
        icons
    }

    /// Writes the icons of these hosts. What the file held before is gone even
    /// when they cannot be written.
    pub(super) fn save(&self, dir: &Path, hosts: &HashSet<String>) -> Result<(), String> {
        let stored: Vec<Stored> = self
            .hosts
            .iter()
            .filter(|(host, _)| hosts.contains(*host))
            .flat_map(|(host, entries)| {
                entries.iter().map(|entry| Stored {
                    id: entry.icon.id,
                    host: host.clone(),
                    address: entry.address.clone(),
                    time: entry.time,
                    png: STANDARD.encode(&entry.icon.png),
                })
            })
            .collect();
        let written = !stored.is_empty()
            && serde_json::to_vec(&stored)
                .map_err(|_| "Could not encode icons".to_owned())
                .and_then(|bytes| crate::storage::protect(&bytes))
                .and_then(|bytes| write_file(dir, ICONS_FILE, &bytes))
                .is_ok();
        if written {
            return Ok(());
        }
        match fs::remove_file(dir.join(ICONS_FILE)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(format!("Could not remove icons ({:?})", error.kind()))
            }
            _ => Ok(()),
        }
    }
}

impl Session {
    /// Hosts of everything that may be shown again. Private tabs do not count.
    pub(super) fn icon_hosts(&self) -> HashSet<String> {
        let closed = self.closed.iter().map(|(_, tab)| tab);
        let tabs = self.tabs.iter().chain(closed).filter(|tab| !tab.private);
        let pages = self.favorites.iter().chain(&self.history);
        tabs.map(|tab| &tab.url)
            .chain(pages.map(|page| &page.url))
            .filter_map(|url| host_of(url))
            .collect()
    }

    pub(super) fn forget_unused_icons(&mut self) {
        self.icons.keep(&self.icon_hosts());
    }

    /// Whether an icon announced by the page of a tab is already here. The tab
    /// then takes it.
    pub fn take_known_icon(&mut self, tab: Id, address: &str) -> bool {
        let Some(page) = self.tabs.iter().find(|t| t.id == tab && !t.private) else {
            return false;
        };
        let known = self.icons.known(&page.url, address, now());
        if let Some(icon) = known {
            self.set_icon(tab, icon);
        }
        known.is_some()
    }

    /// Keeps an icon downloaded for the page of a tab. Never for a private one.
    pub fn add_icon(&mut self, tab: Id, address: &str, png: &[u8]) -> bool {
        let Some(page) = self.tabs.iter().find(|t| t.id == tab && !t.private) else {
            return false;
        };
        let url = page.url.clone();
        if self.icons.len() >= MAX_ICONS {
            self.forget_unused_icons();
            while self.icons.len() >= MAX_ICONS {
                self.icons.drop_oldest();
            }
        }
        let added = self.icons.add(&url, address, png, now());
        if let Some(icon) = added {
            self.set_icon(tab, icon);
        }
        added.is_some()
    }

    /// The tab, and what is saved of the same page.
    fn set_icon(&mut self, tab: Id, icon: Id) {
        let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab) else {
            return;
        };
        tab.icon = icon;
        for page in self.favorites.iter_mut().chain(&mut self.history) {
            if page.url == tab.url {
                page.icon = icon;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://www.example.org/a";

    #[test]
    fn pages_of_a_host_share_its_icons_and_other_hosts_do_not() {
        let mut icons = Icons::default();
        let sheets = icons
            .add(PAGE, "https://cdn.test/1.png", b"one", 5)
            .unwrap();
        let slides = icons
            .add(PAGE, "https://cdn.test/2.png", b"two", 6)
            .unwrap();
        let id = |page, icon| icons.find(page, icon).map(|icon| icon.id);
        assert_eq!(id("http://example.org/other", sheets), Some(sheets));
        assert_eq!(id(PAGE, 0), Some(slides));
        for other in [
            "https://example.org:8443/",
            "https://example.net/",
            "about:blank",
            "",
        ] {
            assert_eq!(id(other, sheets), None, "{other}");
        }
        assert!(same_host(PAGE, "http://example.org/"));
        assert!(!same_host(PAGE, "https://evil-example.org/") && !same_host("", ""));
    }

    #[test]
    fn an_icon_is_asked_again_only_after_a_while() {
        let mut icons = Icons::default();
        let address = "https://example.org/icon.png";
        let first = icons.add(PAGE, address, b"one", 100).unwrap();
        assert_eq!(icons.known(PAGE, address, 100 + FRESH - 1), Some(first));
        assert_eq!(icons.known(PAGE, address, 100 + FRESH), None);
        assert_eq!(icons.known("https://example.net/", address, 100), None);
        // The same picture keeps its number, a new one gets another.
        assert_eq!(icons.add(PAGE, address, b"one", 200), Some(first));
        assert_ne!(icons.add(PAGE, address, b"two", 300), Some(first));
        assert_eq!(icons.len(), 1);
    }

    #[test]
    fn a_page_cannot_fill_the_memory() {
        let mut icons = Icons::default();
        assert_eq!(icons.add(PAGE, "", &[0; MAX_BYTES + 1], 1), None);
        assert_eq!(icons.add(PAGE, "", b"", 1), None);
        for index in 0..50_u8 {
            let address = format!("data:image/png;base64,{index}");
            icons.add(PAGE, &address, &[index], 1).unwrap();
            assert_eq!(icons.known(PAGE, &address, 1), None);
        }
        assert_eq!(icons.len(), MAX_PER_HOST);

        let mut session = Session::fresh(PAGE);
        let tab = session.active;
        for index in 0..MAX_ICONS + 9 {
            let page = format!("https://site-{index}.example/");
            session.favorites.push(PageRecord {
                url: page.clone(),
                title: String::new(),
                time: 0,
                tile: false,
                folder: String::new(),
                icon: 0,
            });
            session.tabs[0].url = page;
            assert!(session.add_icon(tab, "https://cdn.test/i.png", b"one"));
        }
        assert_eq!(session.icons.len(), MAX_ICONS);
    }

    #[test]
    fn private_tabs_keep_no_icon() {
        let mut session = Session::fresh(PAGE);
        let private = session.new_private_tab("https://private.example/".to_owned());
        assert!(!session.add_icon(private, "https://private.example/i.png", b"one"));
        assert!(session.icons.hosts.is_empty());
        assert!(!session.icon_hosts().contains("private.example"));
        // Nor does it use up what a normal tab knows.
        assert!(!session.take_known_icon(private, "https://private.example/i.png"));
    }

    #[test]
    fn icons_come_back_with_the_session_and_leave_with_the_history() {
        let dir = std::env::temp_dir().join(format!("coeur-icons-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut session = Session::fresh(PAGE);
        let tab = session.active;
        session.toggle_favorite(tab);
        assert!(session.add_icon(tab, "https://example.org/i.png", b"kept"));
        let visited = session.new_tab("https://visited.example/".to_owned());
        assert!(session.add_icon(visited, "https://visited.example/i.png", b"visited"));
        session.record_visit(visited);
        session.close(visited);
        session.save(&dir).unwrap();

        let mut restored = Session::load(&dir, PAGE).unwrap();
        let icon = restored.icons.find(PAGE, restored.favorites[0].icon);
        assert_eq!(&*icon.unwrap().png, b"kept");
        assert!(restored.icons.find("https://visited.example/", 0).is_some());
        assert!(restored.take_known_icon(tab, "https://example.org/i.png"));
        let next = restored.add_icon(tab, "https://example.org/new.png", b"new");
        assert!(next && restored.tabs[0].icon > session.tabs[0].icon);

        restored.erase_history();
        restored.save(&dir).unwrap();
        let restored = Session::load(&dir, PAGE).unwrap();
        assert!(restored.icons.find("https://visited.example/", 0).is_none());
        assert!(restored.icons.find(PAGE, 0).is_some());

        // A damaged file costs the icons only.
        fs::write(dir.join(ICONS_FILE), b"damaged").unwrap();
        let mut restored = Session::load(&dir, PAGE).unwrap();
        assert!(restored.icons.hosts.is_empty());
        restored.forget_unused_icons();
        restored.save(&dir).unwrap();
        assert!(!dir.join(ICONS_FILE).exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
