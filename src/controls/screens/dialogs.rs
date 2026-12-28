//! Questions and short messages above the page.
use super::*;
use crate::core::{Answer, origin};

pub(in super::super) fn permission(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 380;
    let mut scene = Scene::new(look, measure);
    let (origin_url, wanted) = status.request.unwrap_or_default();
    let mut left = 18;
    for permission in wanted {
        let icon = match permission {
            Permission::Camera => Icon::Camera,
            Permission::Microphone => Icon::Microphone,
            _ => continue,
        };
        scene.art(area(left, 19, 20, 20), Art::Icon(icon, 20.0, look.dot));
        left += 26;
    }
    if left > 18 {
        left += 8;
    }
    let width = W - 18 - left;
    let question = crate::core::permission_question(origin_url, wanted);
    let mut y = 18;
    y += scene.paragraph((left, y, width), 21, &question, Font::Heading, look.ink);
    let tab = status.session.active();
    let own = origin(&tab.url).as_deref() == Some(origin_url);
    let note = match (tab.private, own) {
        (true, _) => "This tab is private. Coeur will not remember the answer.",
        (_, false) => "This site is embedded in the page. Coeur will not remember the answer.",
        _ => {
            "Coeur remembers Allow and Block for this site. You can change the answer from the padlock."
        }
    };
    y += 6;
    y += scene.paragraph((left, y, width), 20, note, Font::Body, look.muted);
    y += 16;
    scene.button(
        (8, y, 34),
        "Not now",
        Kind::Quiet,
        None,
        Command::Permission(Answer::Dismiss),
    );
    scene.buttons_right(
        (W - 18, y, 34),
        vec![
            ("Block", Kind::Plain, Command::Permission(Answer::Block)),
            ("Allow", Kind::Plain, Command::Permission(Answer::Allow)),
        ],
    );
    Sheet {
        w: W,
        h: y + 34 + 18,
        items: scene.items,
    }
}

pub(in super::super) fn quit(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 420;
    let mut scene = Scene::new(look, measure);
    let active: Vec<&Download> = status
        .downloads
        .visible()
        .filter(|d| d.progress == Progress::Active)
        .collect();
    let (title, text, stop) = match active.as_slice() {
        [one] => (
            "Quit and cancel the download?",
            match one.percent() {
                Some(percent) => format!(
                    "{} is at {percent}%. It cannot resume later.",
                    crate::core::clean_label(&one.name, 80)
                ),
                None => format!(
                    "{} is not finished. It cannot resume later.",
                    crate::core::clean_label(&one.name, 80)
                ),
            },
            "Cancel download and quit",
        ),
        several => (
            "Quit and cancel the downloads?",
            format!(
                "{} files are not finished. They cannot resume later.",
                several.len()
            ),
            "Cancel downloads and quit",
        ),
    };
    scene.text(area(22, 20, W - 44, 26), title, Font::Dialog, look.ink);
    let mut y = 54;
    y += scene.paragraph((22, y, W - 44), 21, &text, Font::Body, look.muted);
    y += 20;
    scene.buttons_right(
        (W - 22, y, 34),
        vec![
            (stop, Kind::Plain, Command::DiscardDownloads),
            ("Keep downloading", Kind::Main, Command::Dismiss),
        ],
    );
    Sheet {
        w: W,
        h: y + 34 + 22,
        items: scene.items,
    }
}

pub(in super::super) fn erase(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 480;
    let all = status.open.erase_all;
    let mut scene = Scene::new(look, measure);
    scene.text(
        area(22, 20, W - 44, 26),
        "Erase browsing data",
        Font::Dialog,
        look.ink,
    );
    let mut y = 60;
    for (value, name, text) in [
        (
            false,
            "History only",
            "Visited pages and recently closed tabs.",
        ),
        (
            true,
            "All browsing data",
            "History, cookies, permissions and cache. You will be signed out of sites. Quit Coeur afterwards to finish.",
        ),
    ] {
        let chosen = value == all;
        let discs = if chosen {
            vec![(8.0, look.dot), (3.0, look.ground)]
        } else {
            vec![(8.0, look.muted), (6.5, look.ground)]
        };
        scene.art(area(34, y + 14, 16, 16), Art::Discs(discs));
        scene.text(area(62, y + 12, W - 96, 20), name, Font::Medium, look.ink);
        let height = scene.paragraph((62, y + 34, W - 96), 19, text, Font::Small, look.muted);
        let state = if chosen { "selected" } else { "not selected" };
        scene.press(
            area(22, y, W - 44, 34 + height + 12),
            9.0,
            format!("{name}, {state}. {text}"),
            Command::EraseAll(value),
        );
        if chosen && let Some(Item::Press(_, press)) = scene.items.last_mut() {
            press.rest = press.hover;
        }
        y += 34 + height + 12 + 6;
    }
    y += 8;
    y += scene.paragraph(
        (22, y, W - 44),
        19,
        "Open tabs, favourites, workspaces and downloaded files stay.",
        Font::Small,
        look.muted,
    );
    y += 16;
    scene.buttons_right(
        (W - 22, y, 34),
        vec![
            ("Cancel", Kind::Plain, Command::Dismiss),
            (
                if all {
                    "Erase all data"
                } else {
                    "Erase history"
                },
                Kind::Danger,
                Command::Erase,
            ),
        ],
    );
    Sheet {
        w: W,
        h: y + 34 + 22,
        items: scene.items,
    }
}

pub(in super::super) fn import(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 480;
    /// More profiles than this would not fit in the window.
    const SHOWN: usize = 7;
    let mut scene = Scene::new(look, measure);
    scene.text(
        area(22, 20, W - 44, 26),
        "Import favourites",
        Font::Dialog,
        look.ink,
    );
    let sources = &status.open.sources;
    let text = if sources.is_empty() {
        "No favourites of Chrome, Edge, Brave, Vivaldi, Opera, Firefox or Zen were found for this Windows account."
    } else {
        "Copies the favourites into Coeur with their folders. The other browser does not change. Firefox and Zen give their last daily copy."
    };
    let mut y = 54;
    y += scene.paragraph((22, y, W - 44), 20, text, Font::Body, look.muted);
    y += 12;
    for (index, source) in sources.iter().take(SHOWN).enumerate() {
        scene.rule(22, y, W - 44);
        let name = source.name();
        let button = scene.button_width("Import", Kind::Plain);
        scene.text(
            area(22, y, W - 44 - button - 12, 50),
            name.as_str(),
            Font::Body,
            look.ink,
        );
        scene.button(
            (W - 22 - button, y + 8, 34),
            "Import",
            Kind::Plain,
            None,
            Command::Import(index),
        );
        if let Some(Item::Press(_, press)) = scene.items.last_mut() {
            press.name = format!("Import from {name}");
        }
        y += 50;
    }
    y += 12;
    scene.buttons_right(
        (W - 22, y, 34),
        vec![("Close", Kind::Plain, Command::Dismiss)],
    );
    Sheet {
        w: W,
        h: y + 34 + 22,
        items: scene.items,
    }
}

/// Position among the matches, such as "1 of 3".
pub(crate) fn found_position(search: &Search) -> String {
    match (search.text.is_empty(), search.count) {
        (true, _) => String::new(),
        (_, 0) => "None".to_owned(),
        (_, count) => format!("{} of {count}", search.active),
    }
}

pub(in super::super) fn find_bar(search: &Search, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 360;
    const H: i32 = 46;
    let mut scene = Scene::new(look, measure);
    scene.entry(
        area(4, 6, 186, 34),
        None,
        Entry {
            field: Field::Find,
            hint: "Find in page".into(),
            text: search.text.clone(),
            select: true,
            fill: look.ground,
            large: false,
            hidden: false,
            fresh: 0,
        },
    );
    scene.aligned(
        area(192, 0, 58, H),
        found_position(search),
        Font::Small,
        look.muted,
        Align::Right,
    );
    for (x, icon, size, name, command) in [
        (
            256,
            Icon::Up,
            16.0,
            "Previous match",
            Command::FindStep(false),
        ),
        (289, Icon::Down, 16.0, "Next match", Command::FindStep(true)),
        (322, Icon::Close, 14.0, "Close", Command::CloseFind),
    ] {
        scene.icon_button(area(x, 7, 32, 32), (icon, size), look.ink, name, command);
    }
    if let Some(Item::Press(_, press)) = scene.items.last_mut() {
        press.name = "Close find in page".to_owned();
    }
    Sheet {
        w: W,
        h: H,
        items: scene.items,
    }
}

pub(in super::super) fn toast(toast: &Toast, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 400;
    let mut scene = Scene::new(look, measure);
    let mut right = W - 7 - 32;
    scene.icon_button(
        area(right, 7, 32, 32),
        (Icon::Close, 14.0),
        look.muted,
        "Dismiss",
        Command::CloseToast(toast.id),
    );
    if let Some((label, command)) = &toast.action {
        right -= 8 + scene.button_width(label, Kind::Quiet);
        scene.button((right, 7, 32), label, Kind::Quiet, None, command.clone());
    }
    let width = right - 8 - 16;
    let lines = scene.wrap(Font::Body, &toast.text, width);
    let height = (lines.len() as i32 * 20 + 26).max(46);
    scene.paragraph((16, 13, width), 20, &toast.text, Font::Body, look.ink);
    Sheet {
        w: W,
        h: height,
        items: scene.items,
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{Sample, looks};
    use super::*;
    use crate::controls::scene::check::{assert_fits, measure, texts};

    #[test]
    fn dialogs_fit_and_offer_a_way_out() {
        let mut sample = Sample::new();
        for look in looks() {
            let look = look.panel();
            for all in [true, false] {
                sample.open.erase_all = all;
                let status = sample.status();
                for sheet in [
                    permission(&status, look, &measure),
                    quit(&status, look, &measure),
                    erase(&status, look, &measure),
                    import(&status, look, &measure),
                ] {
                    assert_fits(&sheet.items, sheet.w, sheet.h);
                    let leaves = |command: &Command| {
                        matches!(
                            command,
                            Command::Dismiss | Command::Permission(Answer::Dismiss)
                        )
                    };
                    assert!(
                        sheet
                            .items
                            .iter()
                            .any(|i| matches!(i, Item::Press(_, p) if leaves(&p.command)))
                    );
                }
            }
        }
        let sheet = quit(&sample.status(), looks()[0].panel(), &measure);
        assert!(texts(&sheet.items).join(" ").contains("is at 64%"));
    }

    #[test]
    fn messages_and_the_find_bar_fit() {
        let look = looks()[1].panel();
        for (text, action) in [
            ("Tab closed", Some(("Reopen", Command::Reopen))),
            (
                "A longer message that needs more than one line because it explains what to do next.",
                None,
            ),
        ] {
            let message = Toast {
                id: 1,
                text: text.into(),
                action,
            };
            let sheet = toast(&message, look, &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
        }
        let mut search = Search::default();
        assert_eq!(found_position(&search), "");
        search.text = "tabs".into();
        assert_eq!(found_position(&search), "None");
        (search.active, search.count) = (1, 3);
        assert_eq!(found_position(&search), "1 of 3");
        let sheet = find_bar(&search, look, &measure);
        assert_fits(&sheet.items, sheet.w, sheet.h);
    }
}
