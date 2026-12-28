//! Pages drawn by the browser: favourites, history, failures and the start of
//! a private tab.
use super::*;
use crate::core::{MAX_TILES, PageRecord, now};

const ROW: i32 = 44;
/// History or favourites lines shown at first, and added each time.
pub(super) const BATCH: usize = 60;

/// Left edge and width of a centered column.
pub(super) fn column(w: i32, widest: i32, margin: i32) -> (i32, i32) {
    let width = widest.min(w - 2 * margin);
    ((w - width) / 2, width)
}

/// Title and search field. Returns where the content starts.
pub(super) fn heading(
    scene: &mut Scene,
    (x, w): (i32, i32),
    title: &str,
    (field, hint): (Field, &'static str),
    text: &str,
    trailing: Option<(&str, Command)>,
) -> i32 {
    let mut right = x + w;
    if let Some((label, command)) = trailing {
        right -= scene.button_width(label, Kind::Plain);
        scene.button((right, 48, 38), label, Kind::Plain, None, command);
        right -= 12;
    }
    let search = 280.min(w / 2);
    let look = scene.look;
    scene.entry(
        area(right - search, 48, search, 38),
        Some(Icon::Search),
        Entry {
            field,
            hint: hint.into(),
            text: text.to_owned(),
            select: false,
            fill: look.field,
            large: false,
            hidden: false,
            fresh: 0,
        },
    );
    scene.text(
        area(x + 10, 48, (right - search - x - 20).max(1), 38),
        title,
        Font::Title,
        look.ink,
    );
    48 + 38 + 24
}

pub(super) fn matcher(filter: &str) -> impl Fn(&str, &str) -> bool {
    let words: Vec<String> = filter.split_whitespace().map(str::to_lowercase).collect();
    move |title, url| {
        let text = format!("{title} {url}").to_lowercase();
        words.iter().all(|word| text.contains(word))
    }
}

pub(in super::super) fn favourites(status: &Status, w: i32, look: Look, measure: Measure) -> Sheet {
    let mut scene = Scene::new(look, measure);
    let (x, width) = column(w, 720, 40);
    let mut y = heading(
        &mut scene,
        (x, width),
        "Favourites",
        (Field::Favourites, "Search favourites"),
        &status.open.filter,
        Some(("Import…", Command::Show(Popup::Import))),
    );
    let shows = matcher(&status.open.filter);
    let room = status.session.tiles().count() < MAX_TILES;
    let (tiles, others): (Vec<&PageRecord>, Vec<&PageRecord>) = status
        .session
        .favorites
        .iter()
        .filter(|page| shows(&page.title, &page.url))
        .partition(|page| page.tile);
    if status.session.favorites.is_empty() {
        scene.paragraph(
            (x + 10, y, width - 20),
            20,
            "No favourites yet. Press Ctrl+D on a page to add it, or import those of another browser.",
            Font::Body,
            look.muted,
        );
        y += 40;
    } else if tiles.is_empty() && others.is_empty() {
        scene.text(
            area(x + 10, y, width - 20, 20),
            "No favourite matches.",
            Font::Body,
            look.muted,
        );
        y += 40;
    }
    let mut group = |y: &mut i32, title: &str, note: &str, pages: Vec<&PageRecord>| {
        if pages.is_empty() {
            return;
        }
        scene.text(
            area(x + 10, *y, width - 20, 22),
            title,
            Font::Heading,
            look.ink,
        );
        *y += 26;
        if !note.is_empty() {
            *y += scene.paragraph((x + 10, *y, width - 20), 18, note, Font::Small, look.muted);
            *y += 4;
        }
        *y += 4;
        for page in pages {
            let mut actions = Vec::new();
            if page.tile {
                actions.push(LineAction::Text(
                    "Remove from sidebar",
                    Command::ToggleTile(page.url.clone()),
                ));
            } else if room {
                actions.push(LineAction::Text(
                    "Show in sidebar",
                    Command::ToggleTile(page.url.clone()),
                ));
            }
            actions.push(LineAction::Icon(
                Icon::Close,
                14.0,
                "Delete favourite",
                Command::DeleteFavorite(page.url.clone()),
            ));
            let line = Line {
                font: Font::Medium,
                actions,
                radius: 8.0,
                ..Line::page(
                    &page.title,
                    &page.url,
                    status.session.icons.find(&page.url, page.icon),
                )
            };
            scene.line(
                area(x, *y, width, ROW),
                line,
                Command::OpenFavorite(page.url.clone()),
            );
            *y += ROW;
        }
        *y += 24;
    };
    group(
        &mut y,
        "Sidebar tiles",
        "Up to four favourites stay at the top of the sidebar. Each keeps its own page, the same in every workspace.",
        tiles,
    );
    let total = others.len();
    let shown = total.min(BATCH * (status.open.older + 1));
    // Folders come in the order of their first favourite, the others first.
    let mut folders: Vec<(&str, Vec<&PageRecord>)> = vec![("", Vec::new())];
    for page in &others {
        match folders.iter_mut().find(|(name, _)| *name == page.folder) {
            Some((_, pages)) => pages.push(page),
            None => folders.push((&page.folder, vec![page])),
        }
    }
    let mut room = shown;
    for (name, mut pages) in folders {
        pages.truncate(room);
        room -= pages.len();
        group(
            &mut y,
            if name.is_empty() { "Others" } else { name },
            "",
            pages,
        );
    }
    if shown < total {
        scene.button(
            (x + 10, y, 34),
            &format!("Show more, {} left", total - shown),
            Kind::Plain,
            None,
            Command::ShowOlder,
        );
        y += 34;
    }
    Sheet {
        w,
        h: y + 24,
        items: scene.items,
    }
}

pub(in super::super) fn history(status: &Status, w: i32, look: Look, measure: Measure) -> Sheet {
    let mut scene = Scene::new(look, measure);
    let (x, width) = column(w, 720, 40);
    let mut y = heading(
        &mut scene,
        (x, width),
        "History",
        (Field::History, "Search history"),
        &status.open.filter,
        Some(("Erase…", Command::Show(Popup::Erase))),
    );
    let shows = matcher(&status.open.filter);
    let today = Moment::local(now());
    let session = status.session;
    let mut shown = 0;
    let mut current = String::new();
    let mut add = |y: &mut i32, group: String, before: String, line: Line, command: Command| {
        if group != current {
            if !current.is_empty() {
                *y += 24;
            }
            scene.text(
                area(x + 10, *y, width - 20, 22),
                group.as_str(),
                Font::Heading,
                look.ink,
            );
            *y += 30;
            current = group;
        }
        let line = Line {
            before,
            font: Font::Medium,
            radius: 8.0,
            ..line
        };
        scene.line(area(x, *y, width, ROW), line, command);
        *y += ROW;
    };
    let time = |seconds| Moment::local(seconds).map_or_else(|| "–".to_owned(), |m| m.time());
    for tab in session
        .recently_closed()
        .filter(|t| shows(&t.title, &t.url))
        .take(5)
    {
        let line = Line {
            actions: vec![
                LineAction::Text("Reopen tab", Command::ReopenClosed(tab.id)),
                LineAction::Icon(
                    Icon::Close,
                    14.0,
                    "Remove from history",
                    Command::DeleteClosed(tab.id),
                ),
            ],
            ..Line::page(&tab.title, &tab.url, session.icons.find(&tab.url, tab.icon))
        };
        add(
            &mut y,
            "Recently closed".to_owned(),
            time(tab.closed_at),
            line,
            Command::ReopenClosed(tab.id),
        );
        shown += 1;
    }
    let mut pages = session
        .history
        .iter()
        .filter(|page| shows(&page.title, &page.url));
    for page in pages.by_ref().take(BATCH * (status.open.older + 1)) {
        let group = match (Moment::local(page.time), today) {
            (Some(moment), Some(today)) => moment.heading(&today),
            _ => "Earlier".to_owned(),
        };
        let line = Line {
            actions: vec![LineAction::Icon(
                Icon::Close,
                14.0,
                "Remove from history",
                Command::DeleteVisit(page.url.clone()),
            )],
            ..Line::page(
                &page.title,
                &page.url,
                session.icons.find(&page.url, page.icon),
            )
        };
        add(
            &mut y,
            group,
            time(page.time),
            line,
            Command::OpenSaved(page.url.clone()),
        );
        shown += 1;
    }
    if shown == 0 {
        let text = if status.open.filter.trim().is_empty() {
            "Pages you visit appear here. Private tabs are never added."
        } else {
            "No visited page matches."
        };
        y += scene.paragraph((x + 10, y, width - 20), 20, text, Font::Body, look.muted);
    }
    if pages.next().is_some() {
        y += 16;
        scene.button(
            (x + 10, y, 34),
            "Show older pages",
            Kind::Plain,
            None,
            Command::ShowOlder,
        );
        y += 34;
    }
    Sheet {
        w,
        h: y + 48,
        items: scene.items,
    }
}

pub(in super::super) fn private_start(w: i32, h: i32, look: Look, measure: Measure) -> Sheet {
    let mut scene = Scene::new(look, measure);
    let (x, width) = column(w, 680, 40);
    let mut y = (h / 6).clamp(40, 150);
    scene.art(
        area(x, y + 4, 32, 32),
        Art::Icon(Icon::Private, 30.0, look.ink),
    );
    scene.text(
        area(x + 46, y, width - 46, 40),
        "This tab is private",
        Font::Hero,
        look.ink,
    );
    y += 40 + 28;
    let field = area(x, y, width, 46);
    scene.items.push(Item::Fill(field, look.field));
    scene.art(field, Art::Cut(8.0, look.ground));
    scene.art(
        area(x + 14, y + 14, 18, 18),
        Art::Icon(Icon::Search, 16.0, look.muted),
    );
    scene.text(
        area(x + 42, y, width - 56, 46),
        "Search or enter an address",
        Font::Body,
        look.muted,
    );
    scene.press(
        field,
        8.0,
        "Search or enter an address",
        Command::Show(Popup::Address),
    );
    y += 46 + 28;
    let wide = width >= 560;
    let part = if wide { (width - 40) / 2 } else { width };
    let mut bottom = y;
    for (index, (title, text)) in [
        (
            "Gone when you close it",
            "Cookies and site data go with the last private tab. Visited pages are never added to the history.",
        ),
        (
            "What stays",
            "Downloaded files and favourites stay on this PC. Sites and your network can still see what you visit.",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (left, top) = match (wide, index) {
            (true, 1) => (x + part + 40, y),
            (true, _) => (x, y),
            (false, 1) => (x, bottom + 28),
            _ => (x, bottom),
        };
        scene.text(area(left, top, part, 22), title, Font::Heading, look.ink);
        let used = scene.paragraph((left, top + 30, part), 20, text, Font::Small, look.muted);
        bottom = bottom.max(top + 30 + used);
    }
    Sheet {
        w,
        h: bottom + 40,
        items: scene.items,
    }
}

pub(super) fn failure_title(kind: FailureKind) -> &'static str {
    match kind {
        FailureKind::NotFound => "Site not found",
        FailureKind::Offline => "No internet connection",
        FailureKind::Refused => "The site refused the connection",
        FailureKind::Slow => "The site took too long to answer",
        FailureKind::Insecure => "This connection is not secure",
        FailureKind::Crashed => "This page stopped working",
        FailureKind::Other => "This page did not open",
    }
}

pub(in super::super) fn failure(
    status: &Status,
    (w, h): (i32, i32),
    look: Look,
    measure: Measure,
) -> Sheet {
    let mut scene = Scene::new(look, measure);
    let (x, width) = column(w, 520, 40);
    let Some(failure) = status.failure else {
        return Sheet {
            w,
            h,
            items: scene.items,
        };
    };
    let host = site(&status.session.active().url);
    let host = if host.is_empty() {
        "this address".to_owned()
    } else {
        host
    };
    let retry = ("Try again", Command::Reload);
    let (text, main) = match failure.kind {
        FailureKind::NotFound => (
            format!("No site answers at {host}. Check the spelling of the address, then try again."),
            retry,
        ),
        FailureKind::Offline => (
            "Check the network cable or the Wi-Fi of this PC, then try again.".to_owned(),
            retry,
        ),
        FailureKind::Refused => (
            format!("{host} did not accept the connection. It may be down for now."),
            retry,
        ),
        FailureKind::Slow => (
            format!("{host} may be overloaded, or your connection may be slow. Try again in a moment."),
            retry,
        ),
        FailureKind::Insecure => (
            format!("The certificate of {host} is not valid. Someone could be reading or changing what you send, so Coeur did not open the page."),
            if status.back {
                ("Go back", Command::Back)
            } else {
                ("Close tab", Command::Close)
            },
        ),
        FailureKind::Crashed => (
            "Your other tabs are fine. Reload the page to start it again. Text you typed in it may be lost.".to_owned(),
            ("Reload page", Command::Reload),
        ),
        FailureKind::Other => (
            format!("Something went wrong while loading {host}. Try again in a moment."),
            retry,
        ),
    };
    let title = failure_title(failure.kind);
    let mut y = (h / 4).clamp(40, 200);
    y += scene.paragraph((x, y, width), 38, title, Font::Hero, look.ink);
    y += 14;
    y += scene.paragraph((x, y, width), 23, &text, Font::Body, look.muted);
    y += 26;
    let used = scene.button((x, y, 34), main.0, Kind::Main, None, main.1);
    scene.button(
        (x + used + 8, y, 34),
        "Edit address",
        Kind::Plain,
        None,
        Command::Show(Popup::Address),
    );
    y += 34 + 32;
    scene.text(
        area(x, y, width, 20),
        failure.code.as_str(),
        Font::Small,
        look.muted,
    );
    Sheet {
        w,
        h: y + 40,
        items: scene.items,
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{Sample, looks};
    use super::*;
    use crate::controls::scene::check::{assert_fits, measure, texts};

    #[test]
    fn pages_fit_at_the_smallest_and_at_a_large_size() {
        let mut sample = Sample::new();
        for look in looks() {
            let look = look.page();
            for w in [600, 1600] {
                for filter in ["", "number 3", "nothing at all"] {
                    sample.open.filter = filter.into();
                    let status = sample.status();
                    for sheet in [
                        favourites(&status, w, look, &measure),
                        history(&status, w, look, &measure),
                        private_start(w, 420, look, &measure),
                    ] {
                        assert_fits(&sheet.items, sheet.w, sheet.h);
                    }
                }
            }
        }
    }

    #[test]
    fn history_groups_visits_by_day_and_grows_on_request() {
        let mut sample = Sample::new();
        for index in 0..100 {
            sample.session.history.push(PageRecord {
                url: format!("https://old.example/{index}"),
                title: format!("Old page {index}"),
                time: 0,
                tile: false,
                folder: String::new(),
                icon: 0,
            });
        }
        let look = looks()[0].page();
        let sheet = history(&sample.status(), 900, look, &measure);
        let shown = texts(&sheet.items);
        for heading in ["Recently closed", "Today", "Earlier", "Show older pages"] {
            assert!(shown.contains(&heading.to_owned()), "{heading}");
        }
        sample.open.older = 1;
        let sheet = history(&sample.status(), 900, look, &measure);
        let shown = texts(&sheet.items);
        assert!(shown.contains(&"Old page 99".to_owned()));
        assert!(!shown.contains(&"Show older pages".to_owned()));
        sample.session = Session::fresh("https://example.com/");
        let sheet = history(&sample.status(), 900, look, &measure);
        assert_fits(&sheet.items, sheet.w, sheet.h);
        let sheet = favourites(&sample.status(), 900, look, &measure);
        assert!(texts(&sheet.items).iter().any(|t| t.contains("Ctrl+D")));
    }

    #[test]
    fn every_failure_offers_a_main_action_and_shows_its_code() {
        let mut sample = Sample::new();
        let look = looks()[0].page();
        for kind in [
            FailureKind::NotFound,
            FailureKind::Offline,
            FailureKind::Refused,
            FailureKind::Slow,
            FailureKind::Insecure,
            FailureKind::Crashed,
            FailureKind::Other,
        ] {
            sample.failure = Some(Failure {
                kind,
                code: "ERR_EXAMPLE".into(),
            });
            let sheet = failure(&sample.status(), (600, 420), look, &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
            assert!(texts(&sheet.items).contains(&"ERR_EXAMPLE".to_owned()));
            // A broken certificate never offers to continue.
            let reloads = sheet
                .items
                .iter()
                .any(|i| matches!(i, Item::Press(_, p) if p.command == Command::Reload));
            assert_eq!(reloads, kind != FailureKind::Insecure);
        }
    }
}
