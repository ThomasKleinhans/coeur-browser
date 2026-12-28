//! Content of every panel and page. These functions only read the state, so
//! what they show can be tested without a window.
use super::scene::*;
use super::*;
use crate::core::{
    Download, Downloads, Failure, FailureKind, Field, Moment, Page, Permission, Popup, Progress,
    Section, Session, TabAct, VaultAct, VaultField,
};
use crate::update::Version;
use crate::vault::Desk;

mod bars;
mod dialogs;
mod lists;
mod pages;
mod panels;
mod settings;
mod vault;
pub(super) use bars::{address_bar, footer, tiles};
pub(crate) use dialogs::found_position;
pub(super) use dialogs::{erase, find_bar, import, permission, quit, toast};
pub(crate) use lists::choice;
pub(super) use lists::{address, palette, results};
pub(super) use pages::{failure, favourites, history, private_start};
pub(super) use panels::{downloads, menu, site_panel, workspace};
pub(super) use settings::{choices, settings};
pub(super) use vault::{confirm, forget, key_panel, offer, passwords};

/// A short message with an optional action.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Toast {
    pub id: u64,
    pub text: String,
    pub action: Option<(&'static str, Command)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Search {
    pub text: String,
    pub active: i32,
    pub count: i32,
    /// The first match has been reached.
    pub started: bool,
}

/// What is open around the page.
#[derive(Default)]
pub(crate) struct Open {
    pub popup: Option<Popup>,
    pub page: Option<Page>,
    /// Text of the field in the panel, and of the one in the page.
    pub query: String,
    pub filter: String,
    /// What the panel's field held when it opened, until it is edited.
    pub initial: Option<String>,
    /// Highlighted result.
    pub chosen: Option<usize>,
    /// Name and color of the workspace being created or edited.
    pub name: String,
    pub tint: usize,
    pub erase_all: bool,
    /// Browsers whose favourites can be imported.
    pub sources: Vec<crate::import::Source>,
    /// How many times more lines were asked for.
    pub older: usize,
    pub toast: Option<Toast>,
    pub find: Option<Search>,
}

/// Memory and processor use of the browser.
#[derive(Clone, Copy)]
pub(crate) struct Usage {
    pub megabytes: u64,
    pub cpu: f64,
}

impl Usage {
    fn memory(self) -> String {
        if self.megabytes < 1024 {
            format!("{} MB", self.megabytes)
        } else {
            format!("{:.1} GB", self.megabytes as f64 / 1024.0)
        }
    }
}

/// State of the selected tab and of the browser.
pub(crate) struct Status<'a> {
    pub session: &'a Session,
    pub downloads: &'a Downloads,
    pub open: &'a Open,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub zoom: i32,
    pub blocked: u32,
    pub usage: Option<Usage>,
    pub loaded: usize,
    pub asleep: usize,
    pub last_sleep: Option<&'a str>,
    pub request: Option<(&'a str, &'a [Permission])>,
    pub failure: Option<&'a Failure>,
    pub update: Update,
    /// The setup of this copy can replace it.
    pub installed: bool,
    /// Both are read only while the settings show them.
    pub assistants: bool,
    pub assistant_active: bool,
    /// None while the password module is off.
    pub vault: Option<&'a Desk>,
}

/// What is known about new versions of Coeur.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Update {
    /// Nothing newer, as far as is known.
    #[default]
    None,
    Checking,
    Available(Version),
    Downloading(Version, u8),
    Ready(Version),
    CheckFailed,
    DownloadFailed(Version),
    InstallFailed(Version),
}

impl Status<'_> {
    /// A private tab before its first page.
    pub fn private_start(&self) -> bool {
        self.session.active().url.is_empty()
    }

    pub fn asleep_text(&self) -> String {
        match self.asleep {
            0 => "no tab asleep".to_owned(),
            1 => "1 tab asleep".to_owned(),
            n => format!("{n} tabs asleep"),
        }
    }
}

/// A finished panel or page.
pub(super) struct Sheet {
    pub w: i32,
    pub h: i32,
    pub items: Vec<Item>,
}

/// Keys of the actions that have some, as shown in menus.
pub(super) fn keys(command: &Command) -> &'static str {
    use Command::*;
    match command {
        New => "Ctrl+T",
        NewPrivate => "Ctrl+Shift+N",
        Close => "Ctrl+W",
        Reopen => "Ctrl+Shift+T",
        Show(Popup::Palette) => "Ctrl+K",
        Show(Popup::Downloads) => "Ctrl+J",
        OpenPage(Page::Favourites) => "Ctrl+Shift+O",
        OpenPage(Page::History) => "Ctrl+H",
        Vault(VaultAct::Fill(None)) => "Ctrl+Shift+L",
        OpenPage(Page::Settings(_)) => "Ctrl+,",
        Find => "Ctrl+F",
        Print => "Ctrl+P",
        ToggleSidebar => "Ctrl+Shift+B",
        Active(TabAct::Favourite) => "Ctrl+D",
        Active(TabAct::Up) => "Ctrl+Shift+Page up",
        Active(TabAct::Down) => "Ctrl+Shift+Page down",
        _ => "",
    }
}

/// Origin without the scheme when it is HTTPS. The end of a long host stays.
pub(super) fn origin_name(origin: &str) -> String {
    let host = site(origin);
    if origin.starts_with("https://") || host.is_empty() {
        host
    } else {
        format!("http://{host}")
    }
}

#[cfg(test)]
pub(super) mod samples {
    use super::*;
    use crate::core::Progress;

    pub struct Sample {
        pub session: Session,
        pub downloads: Downloads,
        pub open: Open,
        pub failure: Option<Failure>,
        pub update: Update,
        pub installed: bool,
        pub vault: Option<Desk>,
    }

    impl Sample {
        pub fn new() -> Self {
            let mut session = Session::fresh("https://example.com/");
            for index in 0..12 {
                let url = format!("https://site-{index}.example/article/{index}");
                let tab = session.new_tab(url);
                session.tabs.last_mut().unwrap().title = format!("An article number {index}");
                session.toggle_favorite(tab);
                session.record_visit(tab);
            }
            let closed = session.new_tab("https://closed.example/".into());
            session.close(closed);
            session.remember("https://meet.example", &[Permission::Camera], true);
            session.toggle_ads("https://news.example/");
            session.add_workspace("Work", 1);
            let mut downloads = Downloads::default();
            for (id, progress) in [
                (1, Progress::Active),
                (2, Progress::Done),
                (3, Progress::Failed("The connection was lost")),
                (4, Progress::Canceled),
            ] {
                downloads.update(Download {
                    id,
                    path: Default::default(),
                    name: format!("a-rather-long-file-name-for-a-download-{id}.zip"),
                    received: 64,
                    total: 100,
                    speed: 5,
                    progress,
                });
            }
            Self {
                session,
                downloads,
                open: Open::default(),
                failure: None,
                update: Update::None,
                installed: true,
                vault: None,
            }
        }

        pub fn status(&self) -> Status<'_> {
            Status {
                session: &self.session,
                downloads: &self.downloads,
                open: &self.open,
                loading: false,
                back: true,
                forward: false,
                zoom: 100,
                blocked: 12,
                usage: Some(Usage {
                    megabytes: 426,
                    cpu: 3.0,
                }),
                loaded: 9,
                asleep: 26,
                last_sleep: Some("An article number 3"),
                request: Some((
                    "https://meet.example",
                    &[Permission::Camera, Permission::Microphone],
                )),
                failure: self.failure.as_ref(),
                update: self.update,
                installed: self.installed,
                assistants: true,
                assistant_active: true,
                vault: self.vault.as_ref(),
            }
        }
    }

    pub fn looks() -> [Palette; 4] {
        [
            Palette::of(Theme::Dark, 0),
            Palette::of(Theme::Light, 2),
            Palette::of(Theme::Dark, PRIVATE),
            Palette::of(Theme::Light, PRIVATE),
        ]
    }
}
