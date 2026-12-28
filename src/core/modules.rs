//! Parts of Coeur that the user can do without. One that is off runs nothing,
//! keeps nothing in memory and shows only its line in the settings.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Module {
    Ads,
    Assistants,
    Passwords,
}

impl Module {
    #[cfg(test)]
    pub const ALL: [Self; 3] = [Self::Ads, Self::Assistants, Self::Passwords];

    pub fn name(self) -> &'static str {
        self.section().name()
    }

    /// Where its own settings are, while it is on.
    pub fn section(self) -> Section {
        match self {
            Self::Ads => Section::Ads,
            Self::Assistants => Section::Assistants,
            Self::Passwords => Section::Passwords,
        }
    }
}

/// A module that is not part of Coeur until the user adds it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Added {
    #[default]
    No,
    Off,
    On,
}

const LOCK: u32 = 60;
const MAX_NEVER: usize = 200;

/// Choices about passwords. The passwords themselves are elsewhere.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Passwords {
    pub added: Added,
    /// Address of the account and its server, to show while it is locked.
    #[serde(default)]
    pub account: String,
    /// Minutes without use before the vault locks. Zero waits for the end.
    #[serde(default = "lock")]
    pub lock_minutes: u32,
    #[serde(default)]
    pub fill_off: bool,
    #[serde(default)]
    pub offer_off: bool,
    /// Windows Hello can open the vault.
    #[serde(default)]
    pub hello: bool,
    /// Origins whose logins are never offered for saving.
    #[serde(default)]
    pub never: Vec<String>,
}

fn lock() -> u32 {
    LOCK
}

impl Default for Passwords {
    fn default() -> Self {
        Self {
            added: Added::No,
            account: String::new(),
            lock_minutes: LOCK,
            fill_off: false,
            offer_off: false,
            hello: false,
            never: Vec::new(),
        }
    }
}

impl Passwords {
    pub const LOCKS: [u32; 4] = [5, 15, 60, 0];

    pub fn on(&self) -> bool {
        self.added == Added::On
    }

    pub fn never_offer(&mut self, origin: String) {
        self.never.retain(|site| *site != origin);
        self.never.insert(0, origin);
        self.never.truncate(MAX_NEVER);
    }

    pub(super) fn valid(&self) -> bool {
        self.never.len() <= MAX_NEVER
            && self
                .never
                .iter()
                .all(|site| origin(site).as_ref() == Some(site))
    }
}

/// What the password module can be asked to do.
#[derive(Clone, Debug, PartialEq)]
pub enum VaultAct {
    SignIn,
    /// Goes on with the code that the server asked for.
    Prove,
    Proof(crate::vault::Proof),
    SendCode,
    Unlock,
    Lock,
    SignOut,
    /// Back to the sign-in, with the data of this PC still there.
    SignInAgain,
    Sync,
    Show(crate::vault::View),
    New,
    /// Starts the new item again, as another kind.
    Kind(crate::vault::Kind),
    /// A new field of this type.
    AddField(u8),
    DropField(usize),
    /// Turns a field on or off.
    Tick(usize),
    /// A new line in the notes, after this one.
    AddLine(usize),
    Favourite(String),
    /// Gives a folder another name, or none to stop.
    Rename(Option<String>),
    SaveFolder,
    /// Asks before the folder is removed.
    AskDrop(String),
    DropFolder(String),
    UnlockPin,
    UnlockHello,
    /// The master password, although a PIN is set.
    UseMaster,
    SetPin,
    DropPin,
    Hello(bool),
    Service(crate::vault::Service),
    SaveAlias,
    /// Makes an address for the login being edited.
    Alias,
    /// Which of the servers the sign-in is for.
    Server(usize),
    Reveal(usize),
    CopyRow(usize),
    CopyPassword(String),
    ShowTyped,
    Generate,
    Save,
    Bin(String),
    Restore(String),
    Share(String, crate::vault::Place),
    /// Fills in the page with one login, or with the only one that fits.
    Fill(Option<String>),
    /// Goes on once the master password was given again.
    Confirm,
    Keep,
    NotNow,
    Never,
    OfferAgain(String),
    ToggleFill,
    ToggleOffers,
    /// Opens the web vault at this place.
    Web(&'static str),
}
