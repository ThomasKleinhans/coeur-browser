//! Results under the address and in the command palette.
use super::*;
use crate::core::{Hit, HitKind, find, is_address, suggest};

/// One line that Enter or a click can run.
pub(in super::super) struct Found {
    /// Heading above the first line of a group.
    pub group: Option<&'static str>,
    pub line: Line,
    pub command: Command,
}

pub(in super::super) type Results = Vec<Found>;

const ROW: i32 = 34;
const PALETTE_ROW: i32 = 38;
const HEADING: i32 = 30;

fn from_hit(hit: Hit, session: &Session, palette: bool) -> Found {
    let page = |note: &str, command| Found {
        group: None,
        line: Line {
            note: note.to_owned(),
            ..Line::page(&hit.title, &hit.url, session.icons.find(&hit.url, hit.icon))
        },
        command,
    };
    // The palette opens pages in their own tab. The address field replaces
    // the current page.
    let open = |favourite: bool| match (palette, favourite) {
        (false, _) => Command::Go(hit.url.clone()),
        (true, true) => Command::OpenFavorite(hit.url.clone()),
        (true, false) => Command::OpenSaved(hit.url.clone()),
    };
    match hit.kind {
        HitKind::Typed => {
            let address = is_address(&hit.title);
            Found {
                group: None,
                line: Line {
                    title: hit.title.clone(),
                    note: if address {
                        "Open address"
                    } else {
                        session.engine.action()
                    }
                    .to_owned(),
                    ..Line::default()
                },
                command: Command::Go(hit.title),
            }
        }
        HitKind::Tab(id) => page(
            if palette { "" } else { "Switch to tab" },
            Command::Select(id),
        ),
        HitKind::Favourite => page(if palette { "" } else { "Favourite" }, open(true)),
        HitKind::History if palette => page(
            &Moment::local(hit.time).map_or_else(String::new, |m| m.time()),
            open(false),
        ),
        HitKind::History => page("History", open(false)),
    }
}

fn actions(session: &Session) -> Vec<(&'static str, Command)> {
    let mut actions = vec![
        ("New private tab", Command::NewPrivate),
        ("New workspace", Command::Show(Popup::NewSpace)),
        (
            "Edit this workspace",
            Command::Show(Popup::EditSpace(session.current_workspace())),
        ),
        ("Reopen closed tab", Command::Reopen),
        (
            match session.theme {
                Theme::Dark => "Switch to light theme",
                Theme::Light => "Switch to dark theme",
            },
            Command::ToggleTheme,
        ),
        ("Put this tab to sleep", Command::Active(TabAct::Sleep)),
        ("Downloads", Command::Show(Popup::Downloads)),
        ("Favourites", Command::OpenPage(Page::Favourites)),
        ("History", Command::OpenPage(Page::History)),
        (
            "Settings",
            Command::OpenPage(Page::Settings(Section::General)),
        ),
        ("Print", Command::Print),
        ("Find in page", Command::Find),
        ("Erase browsing data", Command::Show(Popup::Erase)),
    ];
    if session.passwords.on() {
        actions.extend([
            ("Passwords", Command::OpenPage(Page::Passwords)),
            ("Fill in the password", Command::Vault(VaultAct::Fill(None))),
            ("Lock the passwords", Command::Vault(VaultAct::Lock)),
        ]);
    }
    actions
}

/// What the open panel offers for the typed text. The shell runs the same
/// list when Enter is pressed.
pub(in super::super) fn results(session: &Session, open: &Open) -> Results {
    if open.popup == Some(Popup::Address) {
        return suggest(session, &open.query)
            .into_iter()
            .map(|hit| from_hit(hit, session, false))
            .collect();
    }
    let query = open.query.trim();
    let limits = if query.is_empty() {
        [3, 0, 0]
    } else {
        [4, 3, 3]
    };
    let mut group = None;
    let mut found: Results = find(session, query, limits)
        .into_iter()
        .map(|hit| {
            let name = match hit.kind {
                HitKind::Favourite => "Favourites",
                HitKind::History => "History",
                _ => "Tabs",
            };
            Found {
                group: (group.replace(name) != Some(name)).then_some(name),
                ..from_hit(hit, session, true)
            }
        })
        .collect();
    let lower = query.to_lowercase();
    let commands = actions(session)
        .into_iter()
        .filter(|(name, _)| {
            let name = name.to_lowercase();
            lower.split_whitespace().all(|word| name.contains(word))
        })
        .take(8)
        .enumerate()
        .map(|(index, (name, command))| Found {
            group: (index == 0).then_some("Commands"),
            line: Line {
                title: name.to_owned(),
                note: keys(&command).to_owned(),
                ..Line::default()
            },
            command,
        });
    found.extend(commands);
    found
}

/// Words for the line that Enter runs.
pub(crate) fn choice(session: &Session, open: &Open) -> Option<String> {
    let line = results(session, open).into_iter().nth(open.chosen?)?.line;
    let parts = [line.title, line.detail, line.note];
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    Some(parts.join(", "))
}

/// Panel that covers the address pill, whose text line stays in place.
pub(in super::super) fn address(
    status: &Status,
    found: Results,
    w: i32,
    look: Look,
    measure: Measure,
) -> Sheet {
    let mut scene = Scene::new(look, measure);
    scene.entry(
        area(6, 2, w - 12, 32),
        Some(Icon::Search),
        Entry {
            field: Field::Address,
            hint: "Search or enter an address".into(),
            text: status.open.initial.clone().unwrap_or_default(),
            select: true,
            fill: look.ground,
            large: false,
            hidden: false,
            fresh: 0,
        },
    );
    let mut y = 38;
    if !found.is_empty() {
        scene.rule(6, y, w - 12);
        y += 7;
    }
    for (index, mut found) in found.into_iter().enumerate() {
        found.line.hot = Some(index) == status.open.chosen;
        if found.line.lead.is_none() {
            found.line.lead = Some(Art::Icon(Icon::Search, 15.0, look.muted));
        }
        scene.line(area(6, y, w - 12, ROW), found.line, found.command);
        y += ROW;
    }
    Sheet {
        w,
        h: y + 6,
        items: scene.items,
    }
}

pub(in super::super) fn palette(
    status: &Status,
    found: Results,
    (w, max): (i32, i32),
    look: Look,
    measure: Measure,
) -> Sheet {
    let mut scene = Scene::new(look, measure);
    scene.entry(
        area(8, 8, w - 16, 46),
        Some(Icon::Search),
        Entry {
            field: Field::Palette,
            hint: "Search tabs, favourites, history and commands".into(),
            text: status.open.initial.clone().unwrap_or_default(),
            select: true,
            fill: look.field,
            large: true,
            hidden: false,
            fresh: 0,
        },
    );
    let mut list = scene.inner();
    let width = w - 16;
    let mut y = 0;
    let mut show = None;
    if found.is_empty() {
        y += 18;
        y += list.paragraph(
            (10, y, width - 20 - SCROLL_BAR),
            20,
            "Nothing in your tabs, favourites or history matches. Press Enter to search the web.",
            Font::Body,
            look.muted,
        );
        y += 18;
    }
    for (index, mut found) in found.into_iter().enumerate() {
        let top = y;
        if let Some(group) = found.group {
            list.text(
                area(10, y + 8, width - 20 - SCROLL_BAR, 20),
                group,
                Font::Small,
                look.muted,
            );
            y += HEADING;
        }
        found.line.hot = Some(index) == status.open.chosen;
        if found.line.hot {
            show = Some((top, y + PALETTE_ROW));
        }
        if found.line.lead.is_none() {
            found.line.lead = Some(Art::Icon(Icon::Command, 15.0, look.muted));
        }
        list.line(
            area(0, y, width - SCROLL_BAR, PALETTE_ROW),
            found.line,
            found.command,
        );
        y += PALETTE_ROW;
    }
    let visible = y.min(500).min(max - 66).max(PALETTE_ROW);
    scene.items.push(Item::Scroll {
        area: area(8, 58, width, visible),
        height: y,
        items: list.items,
        look,
        show,
    });
    Sheet {
        w,
        h: 58 + visible + 8,
        items: scene.items,
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{Sample, looks};
    use super::*;
    use crate::controls::scene::check::{assert_fits, measure, texts};

    #[test]
    fn the_palette_groups_matches_and_commands() {
        let mut sample = Sample::new();
        sample.open.popup = Some(Popup::Palette);
        let found = results(&sample.session, &sample.open);
        let groups: Vec<_> = found.iter().filter_map(|f| f.group).collect();
        assert_eq!(groups, ["Tabs", "Commands"]);
        sample.open.query = "site-3".into();
        let found = results(&sample.session, &sample.open);
        assert!(matches!(found[0].command, Command::Select(_)));
        sample.open.query = "settings".into();
        let found = results(&sample.session, &sample.open);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].line.note, "Ctrl+,");
        sample.open.query = "no such thing".into();
        assert!(results(&sample.session, &sample.open).is_empty());
    }

    #[test]
    fn enter_in_the_address_field_runs_the_first_suggestion() {
        let mut sample = Sample::new();
        sample.open.popup = Some(Popup::Address);
        sample.open.query = "article number".into();
        let found = results(&sample.session, &sample.open);
        assert_eq!(found[0].command, Command::Go("article number".into()));
        assert_eq!(found[0].line.note, "Search DuckDuckGo");
        sample.open.query = "example.org".into();
        let found = results(&sample.session, &sample.open);
        assert_eq!(found[0].line.note, "Open address");
    }

    #[test]
    fn result_lists_fit_at_every_size() {
        let mut sample = Sample::new();
        for (popup, query) in [
            (Popup::Address, ""),
            (Popup::Address, "article"),
            (Popup::Palette, ""),
            (Popup::Palette, "article"),
            (Popup::Palette, "no such thing"),
        ] {
            sample.open.popup = Some(popup);
            sample.open.query = query.into();
            for w in [340, 640] {
                let found = results(&sample.session, &sample.open);
                let look = looks()[0].panel();
                let status = sample.status();
                let sheet = if popup == Popup::Address {
                    address(&status, found, w, look, &measure)
                } else {
                    palette(&status, found, (w, 380), look, &measure)
                };
                assert_fits(&sheet.items, sheet.w, sheet.h);
                assert!(popup == Popup::Address || sheet.h <= 380);
                assert!(!texts(&sheet.items).is_empty());
            }
        }
    }
}
