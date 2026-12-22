//! Compiled only for the loopback integration build. Shows every view with
//! made-up data. `qa/scenes.py` captures each one. The window title names it.
use super::*;
use crate::core::{Field, Key, Page, Permission, Section, Theme};

wrap_task! {
    struct Step { index: usize }
    impl Task {
        fn execute(&self) {
            SHELL.with_borrow_mut(|state| {
                if let Some(shell) = state && !EXIT.get() {
                    show(shell, self.index);
                }
            });
        }
    }
}

fn schedule(index: usize, delay: i64) {
    post_delayed_task(ThreadId::UI, Some(&mut Step::new(index)), delay);
}

pub(super) fn start() {
    if std::env::var("COEUR_BROWSER_TAB_SMOKE").as_deref() == Ok("scenes") {
        schedule(0, 1500);
    }
}

fn prepare(shell: &mut Shell) {
    let session = &mut shell.session;
    let own = session.tabs.remove(0);
    let pages = [
        ("mail.google.com", "Inbox"),
        ("github.com", "Pull requests"),
        ("news.ycombinator.com", "Hacker News"),
        ("en.wikipedia.org", "Vertical tabs in web browsers"),
        ("developer.mozilla.org", "Scroll snap"),
        ("doc.rust-lang.org", "The Rust Programming Language"),
    ];
    for (index, (host, title)) in pages.iter().cycle().take(24).enumerate() {
        let id = session.new_tab(format!("https://{host}/{index}"));
        if let Some(tab) = session.tabs.last_mut() {
            tab.title = format!("{title} {index}");
            tab.pinned = index < 2;
        }
        session.record_visit(id);
        if index < 6 {
            session.toggle_favorite(id);
        }
    }
    let closed = session.new_tab("https://crates.io/crates/cef".into());
    if let Some(tab) = session.tabs.last_mut() {
        tab.title = "cef on crates.io".into();
    }
    session.close(closed);
    session.tabs.insert(2, own);
    session.select(1);
    session.add_workspace("Work", 1);
    session.add_workspace("Travel", 3);
    session.remember("https://meet.example", &[Permission::Camera], true);
    session.toggle_ads("https://news.example/");
    for (id, name, progress) in [
        (900_001, "report.pdf", Progress::Done),
        (
            900_002,
            "archive.zip",
            Progress::Failed("The connection was lost"),
        ),
        (900_003, "holiday-video.mp4", Progress::Active),
    ] {
        shell.downloads.update(Download {
            id,
            path: Default::default(),
            name: name.into(),
            received: 64 << 20,
            total: 100 << 20,
            speed: 5 << 20,
            progress,
        });
    }
}

fn scene(index: usize, start: &str) -> Option<(&'static str, Vec<Command>)> {
    use Command::*;
    let page = |section| vec![OpenPage(Page::Settings(section))];
    let typed = |popup, field, text: &str| vec![Show(popup), Typed(field, text.to_owned())];
    Some(match index {
        0 => ("page", vec![Dismiss]),
        1 => ("menu", vec![Show(Popup::Menu)]),
        2 => ("address", vec![Show(Popup::Address)]),
        3 => ("suggestions", typed(Popup::Address, Field::Address, "ru")),
        4 => ("palette", vec![Show(Popup::Palette)]),
        5 => (
            "palette-search",
            [
                typed(Popup::Palette, Field::Palette, "git"),
                vec![Key(self::Key::Down)],
            ]
            .concat(),
        ),
        6 => ("site", vec![Show(Popup::Site)]),
        7 => ("downloads", vec![Show(Popup::Downloads)]),
        8 => ("new-workspace", vec![Show(Popup::NewSpace)]),
        9 => ("edit-workspace", vec![Show(Popup::EditSpace(1))]),
        10 => ("erase", vec![Show(Popup::Erase)]),
        11 => ("quit", vec![Show(Popup::Quit)]),
        12 => (
            "find",
            vec![Dismiss, Find, Typed(Field::Find, "fixture".into())],
        ),
        13 => ("toast", vec![CloseFind, CloseTab(20)]),
        14 => ("favourites", vec![OpenPage(Page::Favourites)]),
        15 => ("history", vec![OpenPage(Page::History)]),
        16 => ("general", page(Section::General)),
        17 => ("appearance", page(Section::Appearance)),
        18 => ("privacy", page(Section::Privacy)),
        19 => ("memory", page(Section::Memory)),
        20 => ("shortcuts", page(Section::Shortcuts)),
        21 => ("permission", vec![ClosePage, Go(format!("{start}?ask"))]),
        22 => ("failure", vec![Go("http://nothing.invalid/".into())]),
        23 => ("compact", vec![ToggleSidebar]),
        24 => ("private", vec![ToggleSidebar, NewPrivate]),
        25 => ("private-start", vec![Dismiss]),
        26 => ("import", vec![Show(Popup::Import)]),
        27 => (
            "imported",
            vec![Show(Popup::Import), Import(0), OpenPage(Page::Favourites)],
        ),
        // The state is made up in `show`.
        28 => ("update-ready", page(Section::General)),
        29 => ("update-menu", vec![Show(Popup::Menu)]),
        30 => (
            "assistants",
            vec![
                OpenPage(Page::Settings(Section::Assistants)),
                ToggleAssistants,
            ],
        ),
        31 => ("closed-page", vec![ClosePage]),
        32 => ("focus-address", vec![NextArea(true)]),
        33 => ("focus-tabs", vec![NextArea(true)]),
        34 => ("focus-page", vec![NextArea(false), NextArea(false)]),
        _ => return None,
    })
}

const COUNT: usize = 35;

/// All views, or those listed in COEUR_BROWSER_SCENES.
fn wanted(index: usize) -> bool {
    std::env::var("COEUR_BROWSER_SCENES").map_or(true, |list| {
        list.split(',').any(|item| item.parse() == Ok(index))
    })
}

/// Milliseconds for each view. Reading the accessibility tree takes longer than
/// a picture.
fn pace() -> i64 {
    std::env::var("COEUR_BROWSER_SCENE_TIME")
        .ok()
        .and_then(|time| time.parse().ok())
        .unwrap_or(900)
}

fn show(shell: &mut Shell, index: usize) {
    if index == 0 {
        prepare(shell);
    }
    let Some((name, commands)) = scene(index % COUNT, &shell.start).filter(|_| index < 2 * COUNT)
    else {
        // The transfers are made up and never end.
        shell.apply(Command::DiscardDownloads);
        return;
    };
    let light = index >= COUNT;
    let shown = wanted(index);
    if index == COUNT {
        // The other made-up tabs would load real sites.
        let private = shell.session.active;
        shell.apply(Command::Select(1));
        if private != 1 {
            shell.apply(Command::CloseTab(private));
        }
        shell.apply(Command::SetTheme(Theme::Light));
        let start = shell.start.clone();
        shell.apply(Command::Go(start));
    }
    if !shown {
        schedule(index + 1, 1);
        return;
    }
    shell.apply(Command::Dismiss);
    shell.open.toast = None;
    shell.updates.pretend(matches!(index % COUNT, 28 | 29));
    for command in commands {
        shell.apply(command);
    }
    let theme = if light { "light" } else { "dark" };
    shell.window.set_title(Some(&CefString::from(
        format!("Scene {index:02} {theme} {name}").as_str(),
    )));
    schedule(index + 1, pace());
}
