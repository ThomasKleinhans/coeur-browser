//! The password module in the window. All of it waits behind `Shell::desk`,
//! which is None while the module is off.
use super::*;
use crate::{
    clipboard,
    core::{Added, Field, Module, Page, Section, VaultAct, VaultField},
    engine::Form,
    vault::{self, Desk, Done, Draft, Job, News, Secret, Stage, Trouble, View},
};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// The clipboard forgets a copied secret after this many milliseconds.
const CLIPBOARD: i64 = 30_000;
/// A page may build its form after a click or after it has loaded.
const SOON: i64 = 700;
const LATER: i64 = 2500;
/// A sign-in that takes longer than this is not offered for saving.
const PATIENCE: Duration = Duration::from_secs(60);
const STALE: u64 = 5 * 60;

/// What is known of the login form of a page.
#[derive(Default)]
pub(super) struct Forms {
    form: Option<Form>,
    /// The page reports the logins sent from it.
    listening: bool,
    /// Name typed on a page before the one with the password.
    name: String,
    sent: Option<Sent>,
    /// Coeur filled the form in, and does not try again.
    filled: bool,
    /// A question for the page is on its way.
    asked: bool,
    /// The user asked for the fill that is under way.
    wanted: bool,
}

struct Sent {
    url: String,
    name: String,
    password: Secret,
    at: Instant,
}

impl Forms {
    /// A new document. What was sent from the last one stays.
    pub(super) fn renew(&mut self) {
        let name = std::mem::take(&mut self.name);
        let sent = self.sent.take();
        *self = Self {
            name,
            sent,
            ..Self::default()
        };
    }
}

wrap_task! {
    struct Tell { turn: u64, news: Arc<Mutex<Option<News>>> }
    impl Task {
        fn execute(&self) {
            let news = self.news.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(news) = news {
                post(Message::Vault(self.turn, news));
            }
        }
    }
}

wrap_task! {
    struct Look { id: Id }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|slot| {
                if let Some(shell) = slot && !EXIT.get() {
                    shell.look(self.id);
                }
            });
        }
    }
}

impl Shell {
    /// Turns a module on or off.
    pub(super) fn toggle_module(&mut self, module: Module) {
        match module {
            Module::Ads => {
                self.session.blocking_off = !self.session.blocking_off;
                self.blocking_changed();
            }
            Module::Assistants => self.toggle_assistants(),
            Module::Passwords => {
                let on = !self.session.passwords.on();
                self.session.passwords.added = if on { Added::On } else { Added::Off };
                self.set_desk();
            }
        }
    }

    pub(super) fn add_passwords(&mut self) {
        self.session.passwords.added = Added::On;
        self.set_desk();
        self.open.page = Some(Page::Passwords);
        self.to_page.set(true);
    }

    pub(super) fn remove_passwords(&mut self) {
        if self.forget_account() {
            self.session.passwords = core::Passwords::default();
            self.set_desk();
            self.say("Password module removed.");
        }
    }

    /// Makes or drops everything the module needs, as the settings say.
    pub(super) fn set_desk(&mut self) {
        self.forget_copy();
        self.desk = self
            .session
            .passwords
            .on()
            .then(|| Desk::new(self.has_account()));
        for page in self.live.values_mut() {
            page.forms.sent = None;
        }
        if self.desk.is_none() {
            for page in self.live.values_mut() {
                page.forms = Forms::default();
            }
            if self.open.page == Some(Page::Passwords) {
                self.open.page = None;
            }
        }
    }

    fn has_account(&self) -> bool {
        crate::profile_path().is_some_and(|profile| vault::has_account(&profile))
    }

    fn forget_account(&mut self) -> bool {
        let erased = crate::profile_path().is_some_and(|profile| vault::erase(&profile).is_ok());
        if erased {
            self.session.passwords.account.clear();
        } else {
            self.say("The account could not be removed. Check access to the profile folder.");
        }
        erased
    }

    fn start(&mut self, job: Job) {
        let Some(desk) = &mut self.desk else { return };
        let turn = desk.turn;
        desk.busy = true;
        desk.trouble = None;
        let started = crate::profile_path().is_some_and(|profile| {
            vault::start(&profile, job, move |news| {
                let news = Arc::new(Mutex::new(Some(news)));
                post_task(ThreadId::UI, Some(&mut Tell::new(turn, news)));
            })
        });
        if !started {
            desk.busy = false;
            desk.trouble = Some("Windows is short of resources. Try again.".to_owned());
        }
    }

    fn read_field(&self, field: VaultField, takes: bool) -> Secret {
        self.controls
            .read(Field::Vault(field), takes)
            .unwrap_or_default()
    }

    pub(super) fn vault_act(&mut self, act: VaultAct) {
        use VaultAct::*;
        // Choices, which do not need the vault.
        let choices = &mut self.session.passwords;
        match &act {
            ToggleFill => return choices.fill_off = !choices.fill_off,
            ToggleOffers => return choices.offer_off = !choices.offer_off,
            OfferAgain(site) => return choices.never.retain(|known| known != site),
            _ => {}
        }
        let Some(desk) = &mut self.desk else { return };
        let works = matches!(
            act,
            SignIn
                | Prove
                | SendCode
                | Unlock
                | Sync
                | Save
                | Bin(_)
                | Restore(_)
                | Share(..)
                | Confirm
                | Keep
        );
        if works && desk.busy {
            // A synchronisation is short. What was asked comes right after.
            desk.waiting = Some(act);
            return;
        }
        let vault = desk.vault().cloned();
        match act {
            ToggleFill | ToggleOffers | OfferAgain(_) => {}
            Server(index) => {
                desk.server = index;
                desk.trouble = None;
            }
            SignIn => {
                let problem = if desk.server_choice().is_none() {
                    Some("Enter the HTTPS address of your server.")
                } else if !desk.email.contains('@') {
                    Some("Enter the email address of your account.")
                } else {
                    None
                };
                if let Some(problem) = problem {
                    desk.trouble = Some(problem.to_owned());
                    return;
                }
                let (server, email) = (desk.server_choice(), desk.email.clone());
                let password = self.read_field(VaultField::Master, true);
                match server {
                    Some(server) if !password.is_empty() => self.start(Job::SignIn {
                        server,
                        email,
                        password,
                    }),
                    _ => self.complain("Enter your master password."),
                }
            }
            Prove => {
                let code = self.read_field(VaultField::Code, true);
                let code = Zeroizing::new(code.split_whitespace().collect::<String>());
                let Some(desk) = &self.desk else { return };
                if let (Stage::Code(waiting), Some(proof), false) =
                    (&desk.stage, desk.proof, code.is_empty())
                {
                    self.start(Job::Prove(waiting.clone(), proof, code));
                }
            }
            Proof(proof) => {
                desk.proof = Some(proof);
                desk.trouble = None;
                desk.fresh += 1;
            }
            SendCode => {
                if let Stage::Code(waiting) = &desk.stage {
                    let job = Job::SendCode(waiting.clone());
                    self.start(job);
                }
            }
            Unlock => {
                let password = self.read_field(VaultField::Master, true);
                if password.is_empty() {
                    self.complain("Enter your master password.");
                } else {
                    self.start(Job::Unlock(password));
                }
            }
            Confirm => {
                let password = self.read_field(VaultField::Master, true);
                if let Some(vault) = vault.filter(|_| !password.is_empty()) {
                    self.start(Job::Check(vault, password));
                }
            }
            Lock => {
                if vault.is_some() {
                    self.say("Passwords locked.");
                }
                self.set_desk();
            }
            SignOut => {
                if self.forget_account() {
                    self.set_desk();
                }
            }
            SignInAgain => {
                let account = &self.session.passwords.account;
                let email = account.split(',').next().unwrap_or_default().to_owned();
                let mut new = Desk::new(false);
                new.email = email;
                // The usual server is chosen again when it is one of the two.
                if let Some(vault) = &vault {
                    match &vault.account.server {
                        vault::Server::World => {}
                        vault::Server::Europe => new.server = 1,
                        vault::Server::Own(url) => {
                            new.server = 2;
                            new.address.clone_from(url);
                        }
                    }
                } else {
                    new.server = desk.server;
                    new.address.clone_from(&desk.address);
                }
                *desk = new;
                self.open.page = Some(Page::Passwords);
                self.to_page.set(true);
            }
            Sync => {
                if let Some(vault) = vault {
                    self.start(Job::Sync(vault));
                }
            }
            Show(View::Edit(Some(id))) => {
                if self.confirmed(&id, Show(View::Edit(Some(id.clone()))))
                    && let Some(vault) = vault
                    && let Some(desk) = &mut self.desk
                    && let (Some(entry), Some(raw)) = (vault.entry(&id), vault.raw(&id))
                    && let Some(draft) = Draft::of(entry, raw, &vault.keys)
                {
                    desk.show(View::Edit(Some(id)));
                    desk.draft = draft;
                    self.to_page.set(true);
                }
            }
            Show(view) => {
                desk.show(view);
                self.open.page = Some(Page::Passwords);
                self.to_page.set(true);
            }
            New => {
                desk.show(View::Edit(None));
                // From the page being read, unless the list was open.
                let url = &self.session.active().url;
                if self.open.page.is_none()
                    && let Some(origin) = core::origin(url)
                {
                    desk.draft.name = Zeroizing::new(site(url));
                    desk.draft.site = Zeroizing::new(origin);
                }
                self.close_find();
                self.open.page = Some(Page::Passwords);
                self.to_page.set(true);
            }
            Reveal(index) => {
                let View::Item(id) = desk.view.clone() else {
                    return;
                };
                if self.confirmed(&id, Reveal(index))
                    && let Some(desk) = &mut self.desk
                    && index != usize::MAX
                {
                    if desk.shown.contains(&index) {
                        desk.shown.retain(|shown| *shown != index);
                    } else {
                        desk.shown.push(index);
                    }
                }
            }
            CopyRow(index) => {
                let View::Item(id) = desk.view.clone() else {
                    return;
                };
                if self.confirmed(&id, CopyRow(index)) {
                    let row = self
                        .desk
                        .as_ref()
                        .and_then(|desk| desk.detail.as_ref()?.rows.get(index));
                    if let Some((value, hidden)) = row.map(|r| (r.value.clone(), r.hidden)) {
                        self.copy_secret(&value, hidden);
                    }
                }
            }
            CopyPassword(id) => {
                if self.confirmed(&id, CopyPassword(id.clone())) {
                    if let Some(password) = self.desk.as_ref().and_then(|d| d.password(&id)) {
                        self.copy_secret(&password, true);
                    }
                    self.ask_again();
                }
            }
            ShowTyped => desk.clear = !desk.clear,
            Generate => {
                if let Some(password) = vault::generate() {
                    desk.draft.password = password;
                    desk.fresh += 1;
                    desk.clear = true;
                }
            }
            Save => {
                let password = self.read_field(VaultField::Password, false);
                let Some(desk) = &mut self.desk else { return };
                let (View::Edit(id), Some(vault)) = (desk.view.clone(), vault) else {
                    return;
                };
                desk.draft.password = password;
                if desk.draft.name.trim().is_empty() {
                    let name = site(&desk.draft.site);
                    desk.draft.name = if name.is_empty() {
                        desk.draft.site.clone()
                    } else {
                        Zeroizing::new(name)
                    };
                }
                if desk.draft.name.trim().is_empty() {
                    return self.complain("Give this login a name or a website.");
                }
                let draft = desk.draft.clone();
                self.start(Job::Save(vault, id, draft));
            }
            Bin(id) => {
                if let Some(vault) = vault {
                    self.start(Job::Bin(vault, id, false));
                }
            }
            Restore(id) => {
                if let Some(vault) = vault {
                    self.start(Job::Bin(vault, id, true));
                }
            }
            Share(id, place) => {
                if let Some(vault) = vault {
                    self.start(Job::Share(vault, id, place));
                }
            }
            Fill(Some(id)) => {
                if self.confirmed(&id, Fill(Some(id.clone()))) {
                    self.fill(&id, true);
                    self.ask_again();
                }
            }
            Fill(None) => {
                let found = desk.matches(&self.session.active().url);
                let only = match found.as_slice() {
                    [(entry, _)] => Some(entry.id.clone()),
                    _ => desk
                        .automatic(&self.session.active().url)
                        .map(|entry| entry.id.clone()),
                };
                match only {
                    Some(id) => self.vault_act(Fill(Some(id))),
                    None => self.open.popup = Some(Popup::Passwords),
                }
            }
            Keep => {
                let Some((_, offer)) = desk.offer.take() else {
                    return;
                };
                let Some(vault) = vault else { return };
                let known = offer
                    .update
                    .as_deref()
                    .and_then(|id| Draft::of(vault.entry(id)?, vault.raw(id)?, &vault.keys));
                let draft = match known {
                    Some(draft) => Draft {
                        password: offer.password,
                        ..draft
                    },
                    None => Draft {
                        name: Zeroizing::new(site(&offer.site)),
                        user: Zeroizing::new(offer.user),
                        password: offer.password,
                        site: Zeroizing::new(offer.site),
                        notes: Secret::default(),
                    },
                };
                self.start(Job::Save(vault, offer.update, draft));
            }
            NotNow => desk.offer = None,
            Never => {
                if let Some((_, offer)) = desk.offer.take() {
                    self.session.passwords.never_offer(offer.site);
                }
            }
            Web(path) => {
                let server = match (&vault, desk.server_choice()) {
                    (Some(vault), _) => vault.account.server.clone(),
                    (None, Some(server)) => server,
                    _ => return,
                };
                let url = format!("{}{path}", server.web());
                self.apply(Command::OpenSaved(url));
            }
        }
    }

    fn complain(&mut self, text: &str) {
        if let Some(desk) = &mut self.desk {
            desk.trouble = Some(text.to_owned());
        }
    }

    /// Whether an item can be used now. If it asks for the master password, the
    /// question opens and `act` goes on after the answer.
    fn confirmed(&mut self, id: &str, act: VaultAct) -> bool {
        let Some(desk) = &mut self.desk else {
            return false;
        };
        let asks = desk
            .vault()
            .and_then(|vault| vault.entry(id))
            .is_none_or(|entry| entry.ask);
        if !asks || desk.cleared.as_deref() == Some(id) {
            return true;
        }
        desk.trouble = None;
        desk.fresh += 1;
        desk.after = Some((id.to_owned(), act));
        self.open.popup = Some(Popup::Confirm);
        false
    }

    /// The master password was given for one use only.
    fn ask_again(&mut self) {
        if let Some(desk) = &mut self.desk
            && !matches!(&desk.view, View::Item(id) | View::Edit(Some(id)) if Some(id) == desk.cleared.as_ref())
        {
            desk.cleared = None;
        }
    }

    fn copy_secret(&mut self, text: &str, secret: bool) {
        let owner = self.window.window_handle().0.cast();
        if !clipboard::copy(owner, text) {
            return self.say("This could not be copied. Try again.");
        }
        if !secret {
            return self.say("Copied.");
        }
        let number = clipboard::number();
        self.copied = Some(number);
        let payload = std::rc::Rc::new(RefCell::new(Some(Message::ForgetCopy(number))));
        post_delayed_task(ThreadId::UI, Some(&mut Dispatch::new(payload)), CLIPBOARD);
        self.say("Copied. The clipboard forgets it in 30 seconds.");
    }

    /// Takes a copied password back from the clipboard, if it is still there.
    pub(super) fn forget_copy(&mut self) {
        if let Some(number) = self.copied.take() {
            clipboard::clear(self.window.window_handle().0.cast(), number);
        }
    }

    pub(super) fn copy_expired(&mut self, number: u32) {
        if self.copied == Some(number) {
            self.forget_copy();
        }
    }

    pub(super) fn vault_news(&mut self, turn: u64, news: News) {
        let Some(desk) = self.desk.as_mut().filter(|desk| desk.turn == turn) else {
            return;
        };
        desk.busy = false;
        match news {
            News::Code(waiting) => {
                desk.proof = waiting.proofs.first().copied();
                desk.stage = Stage::Code(waiting);
                self.to_page.set(true);
            }
            News::CodeSent => self.say("Code sent. Look in your mailbox."),
            News::Checked(right) => {
                desk.fresh += 1;
                match desk.after.take_if(|_| right) {
                    Some((id, act)) => {
                        desk.cleared = Some(id);
                        if self.open.popup == Some(Popup::Confirm) {
                            self.open.popup = None;
                            self.to_page.set(true);
                            self.vault_act(act);
                        }
                    }
                    None => desk.trouble = Some(Trouble::WrongPassword.words()),
                }
            }
            News::Failed(trouble) => {
                desk.fresh += 1;
                desk.trouble = Some(trouble.words());
            }
            News::Vault(new, done) => self.vault_changed(Arc::from(new), done),
        }
        let waiting = self.desk.as_mut().and_then(|desk| {
            // Without a vault there is nothing left to do for it.
            let act = desk.waiting.take()?;
            (!desk.busy && desk.trouble.is_none()).then_some(act)
        });
        if let Some(act) = waiting {
            self.vault_act(act);
        }
        self.paint();
    }

    fn vault_changed(&mut self, new: Arc<vault::Vault>, done: Result<Done, Trouble>) {
        let Some(desk) = &mut self.desk else { return };
        let first = desk.vault().is_none();
        self.session.passwords.account =
            format!("{}, {}", new.account.email, new.account.server.name());
        desk.open(new);
        match done {
            Ok(Done::Opened) => {
                desk.again = false;
                desk.fresh += 1;
                self.to_page.set(true);
                // The page may be waiting for its password.
                let url = &self.session.active().url;
                if self.open.popup == Some(Popup::Passwords) && desk.automatic(url).is_some() {
                    self.open.popup = None;
                }
                self.look_soon(self.session.active);
                let fresh = self.desk.as_ref().and_then(|desk| {
                    let vault = desk.vault()?;
                    let age = core::now().saturating_sub(vault.account.synced);
                    (age > 10).then(|| vault.clone())
                });
                if let Some(vault) = fresh {
                    self.start(Job::Sync(vault));
                }
            }
            Ok(Done::Synced) => desk.again = false,
            Ok(Done::Saved(id)) => {
                if matches!(desk.view, View::Edit(_)) {
                    desk.show(View::Item(id));
                    self.to_page.set(true);
                    self.say("Saved.");
                } else {
                    let show = Command::Vault(VaultAct::Show(View::Item(id)));
                    self.message("Password saved.".to_owned(), Some(("Show", show)));
                }
            }
            Ok(Done::Binned(id, false)) => {
                desk.show(View::List);
                let back = Command::Vault(VaultAct::Restore(id));
                self.message("Moved to the bin.".to_owned(), Some(("Undo", back)));
            }
            Ok(Done::Binned(id, true)) => desk.show(View::Item(id)),
            Ok(Done::Shared) => {
                if let View::Share(id) = desk.view.clone() {
                    desk.show(View::Item(id));
                }
                self.say("Shared.");
            }
            Err(trouble) => {
                desk.again = trouble == Trouble::SignInAgain;
                desk.trouble = Some(trouble.words());
                // A panel would hide it, and nothing else shows the save offered
                // by a page.
                if self.open.page != Some(Page::Passwords) && !first {
                    self.message(
                        trouble.words(),
                        Some(("Passwords", Command::OpenPage(Page::Passwords))),
                    );
                }
                if trouble == Trouble::Outdated
                    && let Some(vault) = self.desk.as_ref().and_then(|d| d.vault().cloned())
                {
                    self.start(Job::Sync(vault));
                    self.complain(&trouble.words());
                }
            }
        }
    }

    /// The page of the module opens with recent data.
    pub(super) fn passwords_opened(&mut self) {
        let Some(desk) = &mut self.desk else { return };
        desk.show(View::List);
        let stale = desk
            .vault()
            .filter(|vault| core::now().saturating_sub(vault.account.synced) > STALE)
            .cloned();
        if let Some(vault) = stale.filter(|_| !desk.busy) {
            self.start(Job::Sync(vault));
        }
    }

    /// Called at each tick, whether the module is on or not.
    pub(super) fn lock_if_idle(&mut self) {
        let minutes = self.session.passwords.lock_minutes;
        if self.desk.as_ref().is_some_and(|desk| desk.idle(minutes)) {
            self.set_desk();
            self.paint();
        }
    }

    pub(super) fn vault_typed(&mut self, field: VaultField, text: String) {
        if field == VaultField::Filter {
            self.open.filter = text;
            self.open.older = 0;
            return;
        }
        let Some(desk) = &mut self.desk else { return };
        let text = Zeroizing::new(text);
        match field {
            VaultField::Server => desk.address = text.to_string(),
            VaultField::Email => desk.email = text.trim().to_owned(),
            VaultField::Name => desk.draft.name = text,
            VaultField::User => desk.draft.user = text,
            VaultField::Site => desk.draft.site = text,
            VaultField::Notes => desk.draft.notes = text,
            VaultField::Filter | VaultField::Master | VaultField::Code | VaultField::Password => {}
        }
    }

    /// What Enter does in a field.
    pub(super) fn vault_enter(&self, field: VaultField) -> Option<Command> {
        let desk = self.desk.as_ref()?;
        let act = match (field, &desk.stage) {
            (VaultField::Filter, _) => return None,
            (_, Stage::SignedOut) => VaultAct::SignIn,
            (_, Stage::Code(_)) => VaultAct::Prove,
            (_, Stage::Locked) => VaultAct::Unlock,
            (VaultField::Master, _) => VaultAct::Confirm,
            _ => VaultAct::Save,
        };
        Some(Command::Vault(act))
    }

    /// The page changed, and may show a login form now or a little later.
    pub(super) fn look_soon(&mut self, id: Id) {
        if self.desk.is_none() || id != self.session.active {
            return;
        }
        let Some(page) = self.live.get_mut(&id) else {
            return;
        };
        if !std::mem::replace(&mut page.forms.asked, true) {
            post_delayed_task(ThreadId::UI, Some(&mut Look::new(id)), SOON);
        }
    }

    /// The page has loaded.
    pub(super) fn look_now(&mut self, id: Id) {
        if self.desk.is_some() && id == self.session.active {
            self.look(id);
            post_delayed_task(ThreadId::UI, Some(&mut Look::new(id)), LATER);
        }
    }

    fn look(&mut self, id: Id) {
        let Some(desk) = &self.desk else { return };
        let choices = &self.session.passwords;
        let Some(tab) = self.session.tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        let Some(page) = self.live.get_mut(&id) else {
            return;
        };
        page.forms.asked = false;
        page.forms
            .sent
            .take_if(|sent| sent.at.elapsed() >= PATIENCE);
        let Some(origin) = core::origin(&tab.url).filter(|_| page.failure.is_none()) else {
            return;
        };
        let listen = !page.forms.listening
            && desk.vault().is_some()
            && !choices.offer_off
            && !tab.private
            && !choices.never.contains(&origin);
        if let Some(browser) = page.view.browser() {
            page.forms.listening |= listen;
            engine::look_for_login(&browser, listen);
        }
    }

    pub(super) fn form_seen(&mut self, id: Id, form: Form) {
        let active = id == self.session.active;
        let (Some(desk), Some(page)) = (&mut self.desk, self.live.get_mut(&id)) else {
            return;
        };
        let Some(tab) = self.session.tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        if matches!(form, Form::Filled | Form::Unfilled) {
            let wanted = std::mem::take(&mut page.forms.wanted);
            page.activity.typed |= form == Form::Filled;
            if wanted && form == Form::Unfilled {
                self.say("No sign-in form was found on this page. You can copy the password from the key in the top bar.");
                self.paint();
            }
            return;
        }
        page.forms.form = Some(form);
        // The form is gone, so the site has most likely accepted the login.
        if page.forms.sent.is_some() && !form.has_password() && !page.loading {
            let sent = page.forms.sent.take();
            if let Some(sent) = sent.filter(|sent| sent.at.elapsed() < PATIENCE)
                && let Some(offer) = desk.offer(&sent.url, &sent.name, sent.password)
            {
                desk.offer = Some((id, offer));
                self.paint();
            }
            return;
        }
        if !active || !matches!(form, Form::Login | Form::Name) || page.forms.sent.is_some() {
            return;
        }
        if matches!(desk.stage, Stage::Locked) && form == Form::Login {
            let known = core::origin(&tab.url).is_some_and(|site| desk.told.insert(site));
            if known && self.open.popup.is_none() && self.open.page.is_none() {
                self.message(
                    "Unlock your passwords to sign in here.".to_owned(),
                    Some(("Unlock", Command::Show(Popup::Passwords))),
                );
                self.paint();
            }
            return;
        }
        let fills = !self.session.passwords.fill_off && !tab.private && !page.forms.filled;
        let found = desk.automatic(&tab.url).filter(|_| fills);
        if let Some(entry) = found.map(|entry| entry.id.clone()) {
            // A name alone is followed by the password on the next form.
            page.forms.filled = form == Form::Login;
            self.fill(&entry, false);
        }
    }

    pub(super) fn login_sent(&mut self, id: Id, url: String, name: String, password: Secret) {
        let Some(desk) = &self.desk else { return };
        let Some(page) = self.live.get_mut(&id) else {
            return;
        };
        if desk.vault().is_none() || !page.forms.listening {
            return;
        }
        if password.is_empty() {
            page.forms.name = name;
        } else {
            let name = if name.is_empty() {
                page.forms.name.clone()
            } else {
                name
            };
            page.forms.sent = Some(Sent {
                url,
                name,
                password,
                at: Instant::now(),
            });
        }
        self.look_soon(id);
    }

    /// Fills in the page on screen, if the login is for it.
    fn fill(&mut self, id: &str, wanted: bool) {
        let url = self.session.active().url.clone();
        let Some(desk) = &self.desk else { return };
        let entry = desk
            .matches(&url)
            .into_iter()
            .map(|(entry, _)| entry)
            .find(|entry| entry.id == id);
        let (Some(entry), Some(password), Some(origin)) =
            (entry, desk.password(id), core::origin(&url))
        else {
            return;
        };
        let user = Zeroizing::new(entry.user.clone());
        if let Some(page) = self.live.get_mut(&self.session.active)
            && let Some(browser) = page.view.browser()
        {
            page.forms.wanted = wanted;
            engine::fill_login(&browser, &origin, &user, &password, wanted);
        }
    }

    pub(super) fn shows_modules(&self) -> bool {
        self.open.page == Some(Page::Settings(Section::Modules))
    }
}
