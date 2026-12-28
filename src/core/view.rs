//! What the browser can show around the page, and how each part is addressed.
use super::{Id, Permission};

/// A panel above the shell. Only one is open at a time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Popup {
    Menu,
    Address,
    Palette,
    Site,
    Downloads,
    NewSpace,
    EditSpace(Id),
    Erase,
    Import,
    Quit,
    /// Logins for the page.
    Passwords,
    /// The master password again, for one item.
    Confirm,
    SignOut,
    RemovePasswords,
}

/// A page drawn by the browser itself, without a renderer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Page {
    Favourites,
    History,
    Passwords,
    Settings(Section),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Section {
    #[default]
    General,
    Appearance,
    Privacy,
    Memory,
    Modules,
    Shortcuts,
    /// The settings of each module open from its line in `Modules`.
    Ads,
    Assistants,
    Passwords,
}

impl Section {
    pub const ALL: [Self; 6] = [
        Self::General,
        Self::Appearance,
        Self::Privacy,
        Self::Memory,
        Self::Modules,
        Self::Shortcuts,
    ];

    /// The entry of the list that leads to this section.
    pub fn parent(self) -> Self {
        match self {
            Self::Ads | Self::Assistants | Self::Passwords => Self::Modules,
            other => other,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Privacy => "Privacy",
            Self::Memory => "Sleep and memory",
            Self::Modules => "Modules",
            Self::Shortcuts => "Shortcuts",
            Self::Ads => "Ad blocker",
            Self::Assistants => "AI assistants",
            Self::Passwords => "Passwords",
        }
    }
}

/// Text fields that report what is typed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Field {
    Address,
    Palette,
    Find,
    SpaceName,
    Favourites,
    History,
    SearchUrl,
    Vault(VaultField),
}

/// Fields of the password module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultField {
    Server,
    Email,
    /// These three report nothing while they are typed. They are read when used.
    Master,
    Code,
    Password,
    Filter,
    Name,
    User,
    Site,
    /// Of a card or an identity, in the order of `Kind::parts`.
    Part(usize),
    FieldName(usize),
    FieldValue(usize),
    /// One line of the notes.
    Note(usize),
    Folder,
    /// Where a service makes email addresses.
    Domain,
    /// Read when used, like the first three.
    Pin,
    AliasKey,
}

impl Field {
    /// Never leaves its view before it is used.
    pub fn secret(self) -> bool {
        matches!(
            self,
            Self::Vault(
                VaultField::Master
                    | VaultField::Code
                    | VaultField::Password
                    | VaultField::Pin
                    | VaultField::AliasKey
            )
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Escape,
    Up,
    Down,
}

/// A setting chosen from a short list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    Search,
    Idle,
    Memory,
    Loaded,
    Permission(Permission),
    /// When the vault locks.
    Lock,
    /// Which items the list shows.
    Shelf,
    /// The folder of the open item.
    Folder,
}

/// What can be done to one tab, selected or not.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TabAct {
    Pin,
    Favourite,
    Up,
    Down,
    To(Id),
    ToNew,
    Sleep,
    KeepAwake,
    Close,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureKind {
    NotFound,
    Offline,
    Refused,
    Slow,
    Insecure,
    Crashed,
    Other,
}

/// Why the selected page is not shown.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Failure {
    pub kind: FailureKind,
    pub code: String,
}

const ZOOM_LIMITS: (i32, i32) = (30, 300);

/// Chromium stores zoom as a power of 1.2.
pub fn zoom_percent(level: f64) -> i32 {
    (1.2_f64.powf(level) * 100.0).round() as i32
}

pub fn zoom_level(percent: i32) -> f64 {
    (f64::from(percent) / 100.0).ln() / 1.2_f64.ln()
}

impl Zoom {
    /// The next multiple of ten in that direction.
    pub fn apply(self, percent: i32) -> i32 {
        let next = match self {
            Self::In => (percent / 10 + 1) * 10,
            Self::Out => (percent - 1).div_euclid(10) * 10,
            Self::Reset => 100,
        };
        next.clamp(ZOOM_LIMITS.0, ZOOM_LIMITS.1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_moves_by_tens_and_survives_the_engine_scale() {
        assert_eq!(Zoom::In.apply(100), 110);
        assert_eq!(Zoom::Out.apply(100), 90);
        assert_eq!(Zoom::In.apply(67), 70);
        assert_eq!(Zoom::Out.apply(67), 60);
        assert_eq!(Zoom::Out.apply(30), 30);
        assert_eq!(Zoom::In.apply(300), 300);
        assert_eq!(Zoom::Reset.apply(250), 100);
        for percent in (30..=300).step_by(10) {
            assert_eq!(zoom_percent(zoom_level(percent)), percent);
        }
    }
}
