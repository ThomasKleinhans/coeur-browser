//! The password module: a small client for a Bitwarden account. Nothing here
//! exists while the module is off. The slow work, which is the network and the
//! master password, runs on a thread that ends with it.
mod account;
mod alias;
mod crypto;
mod desk;
mod items;
mod net;
mod quick;

pub use account::{Folder, Place, Proof, Server, Trouble, Vault};
pub use alias::Service;
pub use crypto::Secret;
pub use desk::{Desk, Offer, Stage, View};
pub use items::{Custom, Detail, Draft, Entry, Fit, Kind, form, generate, secure};
pub use quick::Pin;

#[cfg(any(test, feature = "tab-smoke"))]
pub(crate) use account::samples;
use account::{FILE, SignIn, Waiting};
use std::{
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
};

/// Work for the thread. The vault goes along, and comes back changed.
pub enum Job {
    SignIn {
        server: Server,
        email: String,
        password: Secret,
    },
    Prove(Waiting, Proof, Secret),
    SendCode(Waiting),
    Unlock(Secret),
    /// Asks for the master password again, for one item.
    Check(Arc<Vault>, Secret),
    Sync(Arc<Vault>),
    Save(Arc<Vault>, Option<String>, Draft),
    Bin(Arc<Vault>, String, bool),
    Share(Arc<Vault>, String, Place),
    /// Folder and favourite of an item.
    Mark(Arc<Vault>, String, Option<String>, bool),
    /// Without a name, removes the folder.
    Folder(Arc<Vault>, Option<String>, Option<String>),
    UnlockPin(Pin, Secret),
    UnlockHello,
    SetPin(Arc<Vault>, Option<Secret>),
    SetHello(Arc<Vault>, bool),
    SetAlias(Arc<Vault>, Service, String, Secret),
    /// Makes an address for this site.
    Alias(Arc<Vault>, String),
}

pub enum Done {
    Opened,
    Synced,
    Saved(String),
    /// The item is in the bin, or back from it.
    Binned(String, bool),
    Shared,
    Marked,
    Foldered,
    /// A choice was kept. What to say about it.
    Kept(&'static str),
}

pub enum News {
    Code(Waiting),
    CodeSent,
    Checked(bool),
    /// What the vault holds now, whether the work was done or not.
    Vault(Box<Vault>, Result<Done, Trouble>),
    Failed(Trouble),
    Alias(String),
}

struct Gate {
    /// Changes when the data is erased. Older work must not write it again.
    era: u64,
    closed: bool,
}

static GATE: Mutex<Gate> = Mutex::new(Gate {
    era: 0,
    closed: false,
});

fn gate() -> std::sync::MutexGuard<'static, Gate> {
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Call before Chromium stops. Work that still runs says nothing any more.
pub fn stop() {
    gate().closed = true;
}

/// Whether something secret can be given to this page.
pub fn safe_page(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|url| secure(&url))
}

pub fn has_account(profile: &Path) -> bool {
    profile.join(FILE).is_file()
}

/// Forgets the account on this PC. The one on the server stays.
pub fn erase(profile: &Path) -> io::Result<()> {
    let mut gate = gate();
    gate.era += 1;
    let file = fs::read(profile.join(FILE));
    for name in [FILE, DRAFT] {
        match fs::remove_file(profile.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    if let Ok(file) = file {
        // Windows may take a moment to answer.
        let _ = std::thread::Builder::new()
            .name("passwords-hello".into())
            .spawn(move || account::forget_hello(&file));
    }
    Ok(())
}

const DRAFT: &str = "passwords.tmp";

fn keep(profile: &Path, vault: &Vault, era: u64) -> Result<(), Trouble> {
    let bytes = vault.stored()?;
    let gate = gate();
    if gate.era != era {
        return Ok(());
    }
    let draft = profile.join(DRAFT);
    fs::write(&draft, bytes)
        .and_then(|()| fs::rename(&draft, profile.join(FILE)))
        .map_err(|_| Trouble::Disk)
}

/// Work happens one at a time, so that a token is never used twice.
static TURN: Mutex<()> = Mutex::new(());

fn run(profile: &Path, job: Job, era: u64) -> News {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let change = |vault: Arc<Vault>, work: &dyn Fn(&mut Vault) -> Result<Done, Trouble>| {
        let mut vault = Arc::unwrap_or_clone(vault);
        let done = work(&mut vault);
        // The token of this device may have changed even when the work failed.
        let kept = keep(profile, &vault, era);
        News::Vault(Box::new(vault), done.and_then(|done| kept.map(|()| done)))
    };
    let signed = |result: Result<SignIn, Trouble>| match result {
        Ok(SignIn::Open(vault)) => {
            let kept = keep(profile, &vault, era);
            News::Vault(vault, kept.map(|()| Done::Opened))
        }
        Ok(SignIn::Code(waiting)) => News::Code(waiting),
        Err(trouble) => News::Failed(trouble),
    };
    let unlocked = |result: Result<Vault, Trouble>| match result {
        Ok(vault) => News::Vault(Box::new(vault), Ok(Done::Opened)),
        Err(trouble) => News::Failed(trouble),
    };
    match job {
        Job::SignIn {
            server,
            email,
            password,
        } => signed(account::sign_in(server, &email, &password)),
        Job::Prove(waiting, proof, code) => signed(account::prove(waiting, Some((proof, &code)))),
        Job::SendCode(waiting) => match account::send_code(&waiting) {
            Ok(()) => News::CodeSent,
            Err(trouble) => News::Failed(trouble),
        },
        Job::Unlock(password) => unlocked(account::unlock(profile, &password)),
        Job::UnlockPin(pin, code) => unlocked(account::unlock_with_pin(profile, pin, &code)),
        Job::UnlockHello => unlocked(account::unlock_with_hello(profile)),
        Job::Mark(vault, id, folder, favourite) => change(vault, &|vault| {
            vault.mark(&id, folder.as_deref(), favourite)?;
            Ok(Done::Marked)
        }),
        Job::Folder(vault, id, name) => change(vault, &|vault| {
            match (&id, &name) {
                (id, Some(name)) => vault.save_folder(id.as_deref(), name)?,
                (Some(id), None) => vault.drop_folder(id)?,
                (None, None) => {}
            }
            Ok(Done::Foldered)
        }),
        Job::SetPin(vault, code) => change(vault, &|vault| {
            vault.set_pin(code.as_ref().map(|code| code.as_str()))?;
            Ok(Done::Kept(if code.is_some() {
                "PIN set."
            } else {
                "PIN removed."
            }))
        }),
        Job::SetHello(vault, on) => change(vault, &|vault| {
            vault.set_hello(on)?;
            let (on, off) = ("Windows Hello turned on.", "Windows Hello turned off.");
            Ok(Done::Kept(if vault.quick().1 { on } else { off }))
        }),
        Job::SetAlias(vault, service, domain, key) => change(vault, &|vault| {
            vault.set_alias(service, domain.clone(), &key)?;
            Ok(Done::Kept("Saved."))
        }),
        Job::Alias(vault, site) => match vault.alias(&site) {
            Ok(address) => News::Alias(address),
            Err(trouble) => News::Failed(trouble),
        },
        Job::Check(vault, password) => News::Checked(vault.accepts(&password)),
        Job::Sync(vault) => change(vault, &|vault| vault.sync().map(|()| Done::Synced)),
        Job::Save(vault, id, draft) => change(vault, &|vault| {
            vault.save(id.as_deref(), &draft).map(Done::Saved)
        }),
        Job::Bin(vault, id, back) => change(vault, &|vault| {
            vault.bin(&id, back)?;
            Ok(Done::Binned(id.clone(), back))
        }),
        Job::Share(vault, id, place) => change(vault, &|vault| {
            vault.share(&id, &place).map(|()| Done::Shared)
        }),
    }
}

/// Starts the work and returns at once. `tell` gets the result on that thread.
/// False when Windows gave no thread.
pub fn start(profile: &Path, job: Job, tell: impl FnOnce(News) + Send + 'static) -> bool {
    let profile = profile.to_owned();
    let era = gate().era;
    std::thread::Builder::new()
        .name("passwords".into())
        .spawn(move || {
            let work = std::panic::AssertUnwindSafe(|| run(&profile, job, era));
            let news = std::panic::catch_unwind(work).unwrap_or(News::Failed(
                Trouble::Unsupported("something unexpected happened"),
            ));
            // The lock is held while telling, so that nothing reaches Chromium
            // after `stop`.
            let gate = gate();
            if !gate.closed {
                tell(news);
            }
        })
        .is_ok()
}
