//! Panels anchored to a button: menu, site, downloads and workspaces.
use super::*;
use crate::core::{Choice, MAX_WORKSPACES, TINTS, Zoom, origin};

const ROW: i32 = 34;

pub(in super::super) fn menu(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 312;
    let mut scene = Scene::new(look, measure);
    let mut y = 6;
    let row = |scene: &mut Scene, y: &mut i32, title: &str, note: String, command: Command| {
        let line = Line {
            title: title.to_owned(),
            note,
            ..Line::default()
        };
        scene.line(area(6, *y, W - 12, ROW), line, command);
        *y += ROW;
    };
    let known = |scene: &mut Scene, y: &mut i32, title: &str, command: Command| {
        row(scene, y, title, keys(&command).to_owned(), command);
    };
    let separate = |scene: &mut Scene, y: &mut i32| {
        scene.rule(16, *y + 6, W - 32);
        *y += 13;
    };
    if let Update::Ready(version) = status.update {
        row(
            &mut scene,
            &mut y,
            "Restart to update",
            version.to_string(),
            Command::RestartToUpdate,
        );
        separate(&mut scene, &mut y);
    }
    known(&mut scene, &mut y, "New tab", Command::New);
    known(&mut scene, &mut y, "New private tab", Command::NewPrivate);
    separate(&mut scene, &mut y);
    known(
        &mut scene,
        &mut y,
        "Search and commands",
        Command::Show(Popup::Palette),
    );
    known(
        &mut scene,
        &mut y,
        "Favourites",
        Command::OpenPage(Page::Favourites),
    );
    known(
        &mut scene,
        &mut y,
        "History",
        Command::OpenPage(Page::History),
    );
    if status.vault.is_some() {
        known(
            &mut scene,
            &mut y,
            "Passwords",
            Command::OpenPage(Page::Passwords),
        );
    }
    known(
        &mut scene,
        &mut y,
        "Downloads",
        Command::Show(Popup::Downloads),
    );
    separate(&mut scene, &mut y);
    scene.text(area(16, y, 120, 36), "Zoom", Font::Body, look.ink);
    let ink = look.ink;
    scene.icon_button(
        area(W - 10 - 32, y + 2, 32, 32),
        (Icon::Add, 15.0),
        ink,
        "Zoom in",
        Command::Zoom(Zoom::In),
    );
    let reset = area(W - 10 - 32 - 50, y + 3, 50, 30);
    scene.aligned(
        reset,
        format!("{}%", status.zoom),
        Font::Body,
        ink,
        Align::Center,
    );
    scene.press(reset, 7.0, "Reset zoom", Command::Zoom(Zoom::Reset));
    scene.icon_button(
        area(W - 10 - 32 - 50 - 32, y + 2, 32, 32),
        (Icon::Minus, 15.0),
        ink,
        "Zoom out",
        Command::Zoom(Zoom::Out),
    );
    y += 36;
    known(&mut scene, &mut y, "Find in page", Command::Find);
    known(&mut scene, &mut y, "Print", Command::Print);
    separate(&mut scene, &mut y);
    let note = match status.usage {
        Some(usage) => format!("{}, {}", usage.memory(), status.asleep_text()),
        None => status.asleep_text(),
    };
    row(
        &mut scene,
        &mut y,
        "Memory",
        note,
        Command::OpenPage(Page::Settings(Section::Memory)),
    );
    known(
        &mut scene,
        &mut y,
        "Settings",
        Command::OpenPage(Page::Settings(Section::General)),
    );
    Sheet {
        w: W,
        h: y + 6,
        items: scene.items,
    }
}

pub(in super::super) fn answer_name(answer: Option<bool>) -> &'static str {
    match answer {
        None => "Ask",
        Some(true) => "Allow",
        Some(false) => "Block",
    }
}

pub(in super::super) fn site_panel(status: &Status, look: Look, measure: Measure) -> Sheet {
    const W: i32 = 380;
    let session = status.session;
    let tab = session.active();
    let mut scene = Scene::new(look, measure);
    let origin = origin(&tab.url).unwrap_or_default();
    let muted = look.muted;
    scene.text(
        area(16, 14, W - 32, 24),
        site(&tab.url),
        Font::Heading,
        look.ink,
    );
    let kind = match (tab.private, scheme_label(&tab.url)) {
        (_, "") => "No web address".to_owned(),
        (true, scheme) => format!("{scheme} address, private tab"),
        (false, scheme) => format!("{scheme} address"),
    };
    scene.text(area(16, 38, W - 32, 20), kind, Font::Body, muted);
    let mut y = 72;
    if !session.blocking_off {
        scene.rule(16, y, W - 32);
        let allowed = session.ads_allowed_on(&tab.url);
        let text = match (allowed, status.blocked) {
            (true, _) => "Allowed on this site".to_owned(),
            (_, 1) => "1 request blocked on this page".to_owned(),
            (_, n) => format!("{n} requests blocked on this page"),
        };
        scene.text(
            area(16, y + 12, W - 90, 20),
            "Block ads and trackers",
            Font::Medium,
            look.ink,
        );
        scene.text(area(16, y + 32, W - 90, 18), text, Font::Small, muted);
        // A private visit leaves no record, and this choice would be one.
        if !tab.private {
            scene.switch(
                W - 54,
                y + 20,
                !allowed,
                "Block ads and trackers on this site",
                Command::ToggleAds,
            );
        }
        y += 62;
    }
    scene.rule(16, y, W - 32);
    if tab.private {
        y += 12;
        y += scene.paragraph(
            (16, y, W - 32),
            20,
            "Private tabs ask every time. Answers are not remembered.",
            Font::Body,
            muted,
        );
        return Sheet {
            w: W,
            h: y + 16,
            items: scene.items,
        };
    }
    y += 10;
    for permission in Permission::ALL {
        scene.text(
            area(16, y, 180, 38),
            permission.title(),
            Font::Body,
            look.ink,
        );
        scene.select(
            W - 16,
            y + 3,
            permission.title(),
            answer_name(session.permission(&origin, permission)),
            Command::Choose(Choice::Permission(permission)),
        );
        y += 38;
    }
    y += 8;
    scene.rule(16, y, W - 32);
    let line = Line {
        title: "Reset permissions for this site".to_owned(),
        ..Line::default()
    };
    scene.line(area(6, y + 8, W - 12, ROW), line, Command::ResetSite);
    Sheet {
        w: W,
        h: y + 8 + ROW + 8,
        items: scene.items,
    }
}

pub(in super::super) fn downloads(
    status: &Status,
    max: i32,
    look: Look,
    measure: Measure,
) -> Sheet {
    const W: i32 = 400;
    const TOP: i32 = 48;
    const LINE: i32 = 58;
    let mut scene = Scene::new(look, measure);
    scene.text(area(18, 14, 200, 28), "Downloads", Font::Heading, look.ink);
    let downloads: Vec<&Download> = status.downloads.visible().collect();
    let finished = downloads.iter().any(|d| d.progress != Progress::Active);
    if finished {
        let width = scene.button_width("Clear finished", Kind::Quiet);
        scene.button(
            (W - 12 - width, 14, 28),
            "Clear finished",
            Kind::Quiet,
            Some(look.muted),
            Command::ClearDownloads,
        );
    }
    if downloads.is_empty() {
        let used = scene.paragraph(
            (18, TOP + 8, W - 36),
            20,
            "Files you download appear here until you quit Coeur.",
            Font::Body,
            look.muted,
        );
        return Sheet {
            w: W,
            h: TOP + 8 + used + 18,
            items: scene.items,
        };
    }
    let height = downloads.len() as i32 * LINE;
    let visible = height.min((max - TOP - 8).max(LINE));
    let right = if visible < height {
        18 + SCROLL_BAR
    } else {
        18
    };
    let mut list = scene.inner();
    for (index, item) in downloads.into_iter().enumerate() {
        download(&mut list, item, index as i32 * LINE, W - right);
    }
    if visible < height {
        scene.items.push(Item::Scroll {
            area: area(1, TOP, W - 2, visible),
            height,
            items: list.items,
            look,
            show: None,
        });
    } else {
        scene
            .items
            .extend(list.items.into_iter().map(|item| item.shifted(TOP)));
    }
    Sheet {
        w: W,
        h: TOP + visible + 8,
        items: scene.items,
    }
}

fn download(scene: &mut Scene, item: &Download, y: i32, right: i32) {
    let look = scene.look;
    let active = item.progress == Progress::Active;
    let failed = matches!(item.progress, Progress::Failed(_));
    let action = match item.progress {
        Progress::Active => Some((
            Icon::Close,
            14.0,
            "Cancel download",
            Command::CancelDownload(item.id),
        )),
        Progress::Done => Some((
            Icon::Folder,
            17.0,
            "Show in folder",
            Command::ShowDownload(item.id),
        )),
        _ => None,
    };
    let text = right - 18 - if action.is_some() { 40 } else { 0 };
    let file = crate::core::clean_label(&item.name, 120);
    let top = y + if active { 5 } else { 10 };
    scene.text(
        area(18, top, text, 20),
        file.as_str(),
        Font::Medium,
        look.ink,
    );
    if active {
        let done = item.percent().unwrap_or(0) as f32 / 100.0 * text as f32;
        let mut bars = vec![((0.0, 0.0), (text as f32, 4.0), 2.0, look.line)];
        if done >= 4.0 {
            bars.push(((0.0, 0.0), (done, 4.0), 2.0, look.star));
        }
        scene.art(area(18, y + 28, text, 4), Art::Blocks(bars));
    }
    let color = if failed { look.bad } else { look.muted };
    let line = if active { y + 35 } else { y + 30 };
    scene.text(area(18, line, text, 18), item.state(), Font::Small, color);
    if let Some((icon, size, name, command)) = action {
        scene.icon_button(
            area(right - 28, y + 13, 32, 32),
            (icon, size),
            look.muted,
            name,
            command,
        );
        if let Some(Item::Press(_, press)) = scene.items.last_mut() {
            press.name = format!("{name}, {file}");
        }
    }
}

/// Creates a workspace, or edits the one given.
pub(in super::super) fn workspace(
    status: &Status,
    edited: Option<crate::core::Id>,
    theme: Theme,
    look: Look,
    measure: Measure,
) -> Sheet {
    const W: i32 = 300;
    let (session, open) = (status.session, status.open);
    let mut scene = Scene::new(look, measure);
    let heading = if edited.is_some() {
        "Edit workspace"
    } else {
        "New workspace"
    };
    scene.text(area(16, 14, W - 32, 24), heading, Font::Heading, look.ink);
    scene.text(area(16, 52, W - 32, 18), "Name", Font::Small, look.muted);
    scene.entry(
        area(16, 74, W - 32, 38),
        None,
        Entry {
            field: Field::SpaceName,
            hint: "Workspace name".into(),
            text: open.name.clone(),
            select: true,
            fill: look.field,
            large: false,
            hidden: false,
            fresh: 0,
        },
    );
    scene.text(area(16, 126, W - 32, 18), "Colour", Font::Small, look.muted);
    let gap = (W - 32 - TINTS as i32 * 38) / (TINTS as i32 - 1);
    for (tint, name) in TINT_NAMES.into_iter().enumerate() {
        let (ground, dot) = swatch(theme, tint);
        let chosen = tint == open.tint;
        let (ring, inset) = if chosen {
            (look.ink, 2.0)
        } else {
            (look.edge, 1.0)
        };
        let place = area(16 + tint as i32 * (38 + gap), 148, 38, 38);
        scene.art(
            place,
            Art::Blocks(vec![
                ((0.0, 0.0), (38.0, 38.0), 11.0, ring),
                (
                    (inset, inset),
                    (38.0 - 2.0 * inset, 38.0 - 2.0 * inset),
                    11.0 - inset,
                    ground,
                ),
                ((12.0, 12.0), (14.0, 14.0), 7.0, dot),
            ]),
        );
        let name = if chosen {
            format!("{name}, selected")
        } else {
            name.to_owned()
        };
        scene.press(place, 11.0, name, Command::Tint(tint));
    }
    let mut y = 202;
    let Some(id) = edited else {
        scene.buttons_right(
            (W - 16, y, ROW),
            vec![
                ("Cancel", Kind::Quiet, Command::Dismiss),
                ("Create workspace", Kind::Main, Command::CreateWorkspace),
            ],
        );
        return Sheet {
            w: W,
            h: y + ROW + 16,
            items: scene.items,
        };
    };
    let position = session.workspaces.iter().position(|w| w.id == id);
    scene.text(area(16, y, 120, 32), "Position", Font::Body, look.ink);
    let last = session.workspaces.len().saturating_sub(1);
    for (x, icon, name, step, possible) in [
        (W - 88, Icon::Back, "Move left", -1, position > Some(0)),
        (
            W - 48,
            Icon::Forward,
            "Move right",
            1,
            position < Some(last),
        ),
    ] {
        let place = area(x, y, 32, 32);
        if possible {
            scene.icon_button(
                place,
                (icon, 15.0),
                look.ink,
                name,
                Command::ShiftWorkspace(id, step),
            );
        } else {
            let faint = (look.ink & 0x00ffffff) | 0x73000000;
            scene.art(place, Art::Icon(icon, 15.0, faint));
        }
    }
    y += 48;
    scene.rule(16, y, W - 32);
    y += 16;
    debug_assert!(session.workspaces.len() <= MAX_WORKSPACES);
    if session.workspaces.len() > 1 {
        scene.button(
            (6, y, ROW),
            "Delete workspace",
            Kind::Quiet,
            Some(look.bad),
            Command::DeleteWorkspace(id),
        );
    }
    scene.buttons_right(
        (W - 16, y, ROW),
        vec![("Done", Kind::Main, Command::EditWorkspace)],
    );
    Sheet {
        w: W,
        h: y + ROW + 16,
        items: scene.items,
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{Sample, looks};
    use super::*;
    use crate::controls::scene::check::{assert_fits, measure, texts};

    #[test]
    fn panels_fit_and_show_the_state() {
        let mut sample = Sample::new();
        for look in looks() {
            let status = sample.status();
            let sheet = menu(&status, look.panel(), &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
            let shown = texts(&sheet.items);
            assert!(shown.contains(&"426 MB, 26 tabs asleep".to_owned()));
            assert!(shown.contains(&"100%".to_owned()));
            sample.update = Update::Ready(Version::current());
            let sheet = menu(&sample.status(), look.panel(), &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
            assert!(texts(&sheet.items).contains(&"Restart to update".to_owned()));
            sample.update = Update::None;
            let status = sample.status();
            let sheet = site_panel(&status, look.panel(), &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
            assert!(texts(&sheet.items).contains(&"12 requests blocked on this page".to_owned()));
            let sheet = downloads(&status, 700, look.panel(), &measure);
            assert_fits(&sheet.items, sheet.w, sheet.h);
            assert!(texts(&sheet.items).contains(&"The connection was lost".to_owned()));
            for edited in [None, Some(0), Some(1)] {
                let sheet = workspace(&status, edited, Theme::Dark, look.panel(), &measure);
                assert_fits(&sheet.items, sheet.w, sheet.h);
            }
        }
        let look = looks()[0].panel();
        let sheet = downloads(&sample.status(), 160, look, &measure);
        assert_fits(&sheet.items, sheet.w, sheet.h);
        assert!(sheet.h <= 160);
        sample.downloads = Default::default();
        let sheet = downloads(&sample.status(), 160, look, &measure);
        assert_fits(&sheet.items, sheet.w, sheet.h);
    }

    #[test]
    fn the_last_workspace_cannot_be_deleted() {
        let mut sample = Sample::new();
        let look = looks()[0].panel();
        let offers = |sample: &Sample| {
            workspace(&sample.status(), Some(0), Theme::Dark, look, &measure)
                .items
                .iter()
                .any(|item| {
                    matches!(item, Item::Press(_, p) if p.command == Command::DeleteWorkspace(0))
                })
        };
        assert!(offers(&sample));
        sample.session.delete_workspace(1);
        assert!(!offers(&sample));
    }

    #[test]
    fn a_private_site_offers_no_lasting_choice() {
        let mut sample = Sample::new();
        sample
            .session
            .new_private_tab("https://private.example/".into());
        let sheet = site_panel(&sample.status(), looks()[2].panel(), &measure);
        assert_fits(&sheet.items, sheet.w, sheet.h);
        assert!(!sheet.items.iter().any(|i| matches!(i, Item::Press(..))));
    }
}
