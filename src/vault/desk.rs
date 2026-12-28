//! What the password module shows: its state, without any native view.
use super::*;
use crate::core::{Id, VaultAct, VaultField};
use std::{
    cell::RefCell,
    collections::HashSet,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use url::Url;

#[derive(Default)]
pub enum Stage {
    #[default]
    SignedOut,
    /// The server asks for a code.
    Code(Waiting),
    Locked,
    Open(Arc<Vault>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum View {
    #[default]
    List,
    Item(String),
    /// None for a new item.
    Edit(Option<String>),
    Share(String),
    Folders,
    Pin,
    Alias,
}

/// What the list shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Only {
    #[default]
    All,
    Favourites,
    Kind(Kind),
    /// None for the items without a folder.
    Folder(Option<String>),
}

/// A login just used in a page, that could be saved.
pub struct Offer {
    pub site: String,
    pub user: String,
    pub password: Secret,
    /// The login whose password would change.
    pub update: Option<String>,
}

#[derive(Default)]
pub struct Desk {
    pub stage: Stage,
    pub view: View,
    /// Work is under way.
    pub busy: bool,
    /// Why the last work did not succeed.
    pub trouble: Option<String>,
    /// The server has to see the master password again.
    pub again: bool,
    /// Fields of the sign-in.
    pub server: usize,
    pub address: String,
    pub email: String,
    pub proof: Option<Proof>,
    /// The open item, and its hidden lines on show.
    pub detail: Option<Detail>,
    pub shown: Vec<usize>,
    pub draft: Draft,
    pub only: Only,
    /// Name of a folder, or domain of the email addresses, as it is typed.
    pub text: String,
    /// The folder that gets another name.
    pub folder: Option<String>,
    /// The folder about to be removed.
    pub sure: Option<String>,
    pub service: Service,
    /// Takes the focus when it appears.
    pub focus: Option<VaultField>,
    /// Opens the locked vault with a short code.
    pub pin: Option<Pin>,
    pub tries: u32,
    /// The user prefers the master password this time.
    pub master: bool,
    /// Changes when the secret fields take another text than the one typed.
    pub fresh: u32,
    /// The password of the editor is on show.
    pub clear: bool,
    /// Item for which the master password was given again.
    pub cleared: Option<String>,
    /// What goes on once the master password was given again, and its item.
    pub after: Option<(String, VaultAct)>,
    /// Asked while other work was under way.
    pub waiting: Option<VaultAct>,
    /// A login sent in a tab, that could be saved.
    pub offer: Option<(Id, Offer)>,
    /// Sites where the user was told that the vault is locked.
    pub told: HashSet<String>,
    /// Number of the current state. News for an older one are dropped.
    pub turn: u64,
    used: Option<Instant>,
    /// Logins for the last page asked about.
    count: RefCell<(String, usize)>,
}

static TURN: AtomicU64 = AtomicU64::new(1);

impl Desk {
    pub fn new(account: bool) -> Self {
        Self {
            stage: if account {
                Stage::Locked
            } else {
                Stage::SignedOut
            },
            turn: TURN.fetch_add(1, Ordering::Relaxed),
            ..Self::default()
        }
    }

    pub fn vault(&self) -> Option<&Arc<Vault>> {
        match &self.stage {
            Stage::Open(vault) => Some(vault),
            _ => None,
        }
    }

    pub fn open(&mut self, vault: Arc<Vault>) {
        let first = !matches!(self.stage, Stage::Open(_));
        if first {
            self.used = Some(Instant::now());
            self.tries = 0;
        }
        self.stage = Stage::Open(vault);
        if first {
            self.prepare();
        }
        if let (Only::Folder(Some(id)), Some(vault)) = (&self.only, self.vault())
            && !vault.folders.iter().any(|folder| folder.id == *id)
        {
            self.only = Only::All;
        }
        self.count.take();
        self.refresh();
    }

    /// The lock keeps only what opens the vault again.
    pub fn locked(&self) -> (Option<Pin>, u32) {
        let pin = self.vault().map_or(&self.pin, |vault| &vault.pin);
        (pin.clone(), self.tries)
    }

    /// Whether the locked vault asks for the short code.
    pub fn asks_pin(&self) -> bool {
        self.pin.is_some() && !self.master
    }

    /// One more wrong code. The last one leaves only the master password.
    pub fn wrong_pin(&mut self) {
        self.tries += 1;
        if self.tries >= Pin::TRIES {
            self.pin = None;
            self.trouble = Some("Too many wrong PINs. Use your master password.".to_owned());
        }
    }

    /// Fills in the fields of the settings of the vault.
    fn prepare(&mut self) {
        self.text.clear();
        if let (View::Alias, Stage::Open(vault)) = (&self.view, &self.stage) {
            self.service = vault.account.alias.service;
            self.text.clone_from(&vault.account.alias.domain);
        }
    }

    /// What the list can be narrowed to.
    pub fn shelves(&self) -> Vec<(String, Only)> {
        let mut shelves = vec![
            ("All items".to_owned(), Only::All),
            ("Favourites".to_owned(), Only::Favourites),
            ("Logins".to_owned(), Only::Kind(Kind::Login)),
            ("Cards".to_owned(), Only::Kind(Kind::Card)),
            ("Identities".to_owned(), Only::Kind(Kind::Identity)),
            ("Notes".to_owned(), Only::Kind(Kind::Note)),
        ];
        let folders = self.vault().map_or(&[][..], |vault| &vault.folders);
        for folder in folders {
            shelves.push((
                format!("Folder: {}", folder.name),
                Only::Folder(Some(folder.id.clone())),
            ));
        }
        if !folders.is_empty() {
            shelves.push(("Without a folder".to_owned(), Only::Folder(None)));
        }
        shelves
    }

    pub fn on_shelf(&self, entry: &Entry) -> bool {
        match &self.only {
            Only::All => true,
            Only::Favourites => entry.favourite,
            Only::Kind(kind) => entry.kind == *kind,
            Only::Folder(folder) => entry.folder == *folder,
        }
    }

    /// The folders an item can go to, by identifier and name.
    pub fn folders(&self) -> Vec<(Option<String>, String)> {
        let mut folders = vec![(None, "No folder".to_owned())];
        if let Some(vault) = self.vault() {
            let named = |folder: &Folder| (Some(folder.id.clone()), folder.name.clone());
            folders.extend(vault.folders.iter().map(named));
        }
        folders
    }

    /// Reads the open item again. One that is gone closes.
    pub fn refresh(&mut self) {
        let View::Item(id) = &self.view else { return };
        let detail = self.vault().and_then(|vault| {
            vault.entry(id)?;
            items::detail(vault.raw(id)?, &vault.keys)
        });
        if detail.is_none() {
            self.view = View::List;
        }
        self.detail = detail;
    }

    pub fn show(&mut self, view: View) {
        self.trouble = None;
        self.shown.clear();
        self.detail = None;
        self.clear = false;
        self.fresh += 1;
        self.draft = Draft::new(Kind::Login);
        if let Only::Folder(folder) = &self.only {
            self.draft.folder.clone_from(folder);
        }
        self.focus = None;
        self.folder = None;
        self.sure = None;
        if !matches!(&view, View::Item(id) | View::Edit(Some(id)) if Some(id) == self.cleared.as_ref())
        {
            self.cleared = None;
        }
        self.view = view;
        self.prepare();
        self.refresh();
    }

    pub fn touch(&mut self) {
        if self.used.is_some() {
            self.used = Some(Instant::now());
        }
    }

    /// Whether Coeur was left alone for longer than the user wants.
    pub fn idle(&self, minutes: u32) -> bool {
        let limit = Duration::from_secs(u64::from(minutes) * 60);
        minutes > 0
            && self.vault().is_some()
            && self.used.is_some_and(|used| used.elapsed() >= limit)
    }

    pub fn matches(&self, page: &str) -> Vec<(&Entry, Fit)> {
        self.vault()
            .map_or_else(Vec::new, |vault| items::matches(&vault.entries, page))
    }

    /// Asked at each repaint, so the last answer is kept.
    pub fn count(&self, page: &str) -> usize {
        let mut last = self.count.borrow_mut();
        if last.0 != page {
            *last = (page.to_owned(), self.matches(page).len());
        }
        last.1
    }

    /// The login to fill in without being asked: the only one of this very
    /// host, and nothing that needs the master password again.
    pub fn automatic(&self, page: &str) -> Option<&Entry> {
        let safe = Url::parse(page).is_ok_and(|page| secure(&page));
        match self.matches(page).as_slice() {
            [(entry, Fit::Host)] if safe && !entry.ask => Some(entry),
            [(entry, Fit::Host), (_, Fit::Domain), ..] if safe && !entry.ask => Some(entry),
            _ => None,
        }
    }

    pub fn password(&self, id: &str) -> Option<Secret> {
        let vault = self.vault()?;
        items::password(vault.raw(id)?, &vault.keys)
    }

    /// What to offer after a sign-in, if the vault does not hold it yet.
    pub fn offer(&self, page: &str, user: &str, password: Secret) -> Option<Offer> {
        self.vault()?;
        let known: Vec<&Entry> = self.matches(page).into_iter().map(|(e, _)| e).collect();
        let same =
            |entry: &&Entry| user.is_empty() || entry.user.trim().eq_ignore_ascii_case(user.trim());
        let mine: Vec<&Entry> = known.into_iter().filter(same).collect();
        let kept = |entry: &&Entry| self.password(&entry.id).is_some_and(|p| *p == *password);
        if password.is_empty() || mine.iter().any(kept) {
            return None;
        }
        let update = match mine.as_slice() {
            [one] if one.edit && one.reveal => Some(one.id.clone()),
            // A login that cannot be changed is not offered a second time.
            [_] => return None,
            _ => None,
        };
        let user = match (&update, mine.first()) {
            (Some(_), Some(entry)) => entry.user.clone(),
            _ => user.to_owned(),
        };
        Some(Offer {
            site: crate::core::origin(page)?,
            user,
            password,
            update,
        })
    }

    pub fn server_choice(&self) -> Option<Server> {
        match self.server {
            0 => Some(Server::World),
            1 => Some(Server::Europe),
            _ => Server::own(&self.address),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn desk() -> Desk {
        let mut desk = Desk::new(true);
        desk.open(Arc::new(samples::some().unwrap()));
        desk
    }

    fn secret(text: &str) -> Secret {
        Secret::new(text.to_owned())
    }

    #[test]
    fn a_page_is_filled_only_when_one_login_is_for_that_very_host() {
        let desk = desk();
        let filled = |page| desk.automatic(page).map(|entry| entry.id.clone());
        assert_eq!(filled("https://shop.example/in").as_deref(), Some("item-0"));
        assert_eq!(filled("http://127.0.0.1:8080/").as_deref(), Some("item-3"));
        for page in [
            "https://other.shop.example/",
            "http://shop.example/",
            // Asks for the master password each time.
            "https://library.example/",
            "about:blank",
            "",
        ] {
            assert_eq!(filled(page), None, "{page}");
        }
        assert_eq!(desk.count("https://other.shop.example/"), 1);
        assert_eq!(Desk::new(true).count("https://shop.example/"), 0);
    }

    #[test]
    fn only_what_the_vault_does_not_hold_is_offered() {
        let desk = desk();
        let offer = |user: &str, password: &str| {
            desk.offer("https://shop.example/x", user, secret(password))
        };
        assert!(offer("Jo@example.com", "made-up-password").is_none());
        assert!(offer("", "made-up-password").is_none());
        assert!(offer("ana@example.com", "").is_none());
        let changed = offer("jo@example.com", "new").unwrap();
        assert_eq!(changed.update.as_deref(), Some("item-0"));
        let new = offer("ana@example.com", "new").unwrap();
        assert_eq!(
            (new.update, new.site.as_str()),
            (None, "https://shop.example")
        );
        // Someone else decides about this one.
        let shared = desk.offer("https://trains.example/", "jo@example.com", secret("new"));
        assert!(shared.is_none());
        let locked = Desk::new(true).offer("https://a.example/", "jo", secret("new"));
        assert!(locked.is_none());
    }

    #[test]
    fn a_vault_left_alone_locks() {
        let mut desk = desk();
        assert!(!desk.idle(5));
        desk.used = Instant::now().checked_sub(Duration::from_secs(301));
        assert!(desk.idle(5) && !desk.idle(15) && !desk.idle(0));
        desk.touch();
        assert!(!desk.idle(5));
        assert!(!Desk::new(true).idle(5));
    }

    #[test]
    fn the_list_is_narrowed_to_a_folder_a_kind_or_the_favourites() {
        let mut desk = desk();
        let mut shown = |only| {
            desk.only = only;
            let vault = desk.vault().unwrap();
            let ids = vault.entries.iter().filter(|entry| desk.on_shelf(entry));
            ids.map(|entry| entry.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(shown(Only::All).len(), 7);
        assert_eq!(shown(Only::Favourites), ["item-3"]);
        assert_eq!(shown(Only::Kind(Kind::Card)), ["item-6"]);
        assert_eq!(shown(Only::Folder(Some("folder-0".into()))), ["item-0"]);
        assert_eq!(shown(Only::Folder(None)).len(), 6);
        let shelves = desk.shelves();
        assert_eq!(shelves.len(), 6 + 2 + 1);
        // A folder that is gone shows everything again.
        desk.only = Only::Folder(Some("gone".into()));
        desk.open(Arc::new(samples::some().unwrap()));
        assert_eq!(desk.only, Only::All);
    }

    #[test]
    fn a_few_wrong_codes_leave_only_the_master_password() {
        let mut desk = Desk::new(true);
        let mut vault = samples::some().unwrap();
        vault.set_pin(Some("2580")).unwrap();
        desk.open(Arc::new(vault));
        let mut locked = Desk::new(true);
        (locked.pin, locked.tries) = desk.locked();
        assert!(locked.asks_pin());
        for _ in 1..Pin::TRIES {
            locked.wrong_pin();
            assert!(locked.asks_pin());
        }
        // Locking again gives no new tries.
        assert_eq!(locked.locked().1, Pin::TRIES - 1);
        locked.wrong_pin();
        assert!(!locked.asks_pin() && locked.locked().0.is_none());
    }

    #[test]
    fn an_open_item_follows_the_vault() {
        let mut desk = desk();
        desk.show(View::Item("item-0".into()));
        assert_eq!(desk.detail.as_ref().unwrap().rows.len(), 5);
        desk.cleared = Some("item-0".into());
        desk.show(View::Edit(Some("item-0".into())));
        assert!(desk.cleared.is_some());
        desk.show(View::Item("gone".into()));
        assert_eq!(desk.view, View::List);
        assert!(desk.cleared.is_none());
    }
}
