//! Fixed parts of the shell: address, favourite tiles and sidebar footer.
use super::*;
use crate::core::{MAX_TILES, MAX_WORKSPACES};

fn page_name(page: Page) -> &'static str {
    match page {
        Page::Favourites => "Favourites",
        Page::History => "History",
        Page::Settings(_) => "Settings",
    }
}

/// Site and title of the page. The first button describes the site, the rest
/// opens the address field.
pub(in super::super) fn address_bar(
    status: &Status,
    w: i32,
    look: Look,
    measure: Measure,
) -> Sheet {
    const H: i32 = ADDRESS_HEIGHT;
    let mut scene = Scene::new(look, measure);
    let url = &status.session.active().url;
    let place = area(0, 0, w, H);
    scene.items.push(Item::Fill(place, look.field));
    let insecure = status
        .failure
        .is_some_and(|f| f.kind == FailureKind::Insecure);
    let (icon, name, title) = if let Some(page) = status.open.page {
        (None, page_name(page).to_owned(), String::new())
    } else if status.private_start() {
        (
            Some((Icon::Private, 16.0)),
            "Private".to_owned(),
            "Search or enter an address".to_owned(),
        )
    } else {
        let host = site(url);
        let icon = match (insecure, status.failure.is_some(), scheme_label(url)) {
            (true, ..) => (Icon::Warning, 14.0),
            (_, false, "HTTPS") => (Icon::Lock, 13.0),
            _ => (Icon::Globe, 14.0),
        };
        let title = match status.failure {
            Some(failure) => super::pages::failure_title(failure.kind).to_owned(),
            None => page_title(&status.session.active().shown_title()),
        };
        let name = if host.is_empty() { url.clone() } else { host };
        (Some(icon), name, title)
    };
    let mut left = 12;
    if let Some((icon, size)) = icon {
        let color = if insecure { look.bad } else { look.muted };
        scene.art(area(0, 0, 32, H), Art::Icon(icon, size, color));
        left = 37;
    }
    scene.art(place, Art::Cut(8.0, look.ground));
    let room = w - left - 12;
    let used = scene.width(Font::Medium, &name).clamp(1, room);
    scene.text(
        area(left, 0, used, H),
        name.as_str(),
        Font::Medium,
        look.ink,
    );
    let rest = room - used - 8;
    if rest > 20 && !title.is_empty() {
        scene.text(
            area(left + used + 8, 0, rest, H),
            title.as_str(),
            Font::Body,
            look.muted,
        );
    }
    let mut edge = 0;
    if icon.is_some() && !status.private_start() {
        let kind = match scheme_label(url) {
            "" => "Site settings".to_owned(),
            scheme => format!("Site settings, {scheme} address"),
        };
        scene.icon_button(
            area(0, 0, 32, H),
            (Icon::Lock, 0.0),
            0,
            &kind,
            Command::Show(Popup::Site),
        );
        edge = 32;
    }
    scene.press(
        area(edge, 0, w - edge, H),
        8.0,
        format!("Edit address. {name}"),
        Command::Show(Popup::Address),
    );
    if let Some(Item::Press(_, press)) = scene.items.last_mut() {
        press.tip.clone_from(url);
        press.hover = 0;
    }
    Sheet {
        w,
        h: H,
        items: scene.items,
    }
}

/// Favourites kept in the sidebar. A free place offers to add the page.
pub(in super::super) fn tiles(session: &Session, colors: &Palette, measure: Measure) -> Sheet {
    const H: i32 = 52;
    let mut scene = Scene::new(colors.shell(), measure);
    let current = &session.active().url;
    let mut x = 0;
    let mut count = 0;
    let background = |scene: &mut Scene, place: Area, fill| {
        let size = (place.w as f32, H as f32);
        scene.art(place, Art::Blocks(vec![((0.0, 0.0), size, 12.0, fill)]));
    };
    let press = |scene: &mut Scene, place, name: String, tip: String, command| {
        scene.press(place, 12.0, name, command);
        if let Some(Item::Press(_, press)) = scene.items.last_mut() {
            press.tip = tip;
        }
    };
    for page in session.tiles() {
        let place = area(x, 0, tile_width(count), H);
        let selected = page.url == *current;
        background(
            &mut scene,
            place,
            if selected {
                colors.tile_selected
            } else {
                colors.tile
            },
        );
        let host = site(&page.url);
        let art = match service(&host) {
            Some((icon, accent)) => Art::Icon(icon, 21.0, tint(accent, colors.dark)),
            None => Art::Letter(initial(&host), 20, tint(site_color(&host), colors.dark)),
        };
        scene.art(place, art);
        let title = page_title(&page.title);
        let title = if title.is_empty() {
            host.clone()
        } else {
            title
        };
        press(
            &mut scene,
            place,
            format!("Favourite: {title}"),
            format!("{title}\n{host}"),
            Command::OpenFavorite(page.url.clone()),
        );
        x += place.w + 8;
        count += 1;
    }
    if count < MAX_TILES && crate::core::safe_url(current) && !session.favorite(current) {
        let place = area(x, 0, tile_width(count), H);
        scene.art(place, Art::Icon(Icon::Star, 21.0, colors.muted));
        let name = "Add this page to favourites";
        press(
            &mut scene,
            place,
            name.to_owned(),
            name.to_owned(),
            Command::Active(TabAct::Favourite),
        );
        count += 1;
    }
    Sheet {
        w: ROW_WIDTH,
        h: if count == 0 { 0 } else { H },
        items: scene.items,
    }
}

/// Four tiles and three 8px gaps fill the 262px row exactly.
fn tile_width(index: usize) -> i32 {
    if matches!(index, 1 | 2) { 59 } else { 60 }
}

/// Downloads, workspaces and the button that creates one.
pub(in super::super) fn footer(status: &Status, colors: &Palette, measure: Measure) -> Sheet {
    const H: i32 = 40;
    let mut scene = Scene::new(colors.shell(), measure);
    let session = status.session;
    let active = status.downloads.active();
    let name = match active {
        0 => "Downloads (Ctrl+J)".to_owned(),
        n => format!("Downloads, {n} in progress (Ctrl+J)"),
    };
    scene.icon_button(
        area(2, 3, 34, 34),
        (Icon::Download, 17.0),
        if active > 0 {
            colors.star
        } else {
            colors.muted
        },
        &name,
        Command::Show(Popup::Downloads),
    );
    let count = session.workspaces.len() as i32;
    let mut x = (ROW_WIDTH - (count * 34 - 4)) / 2;
    let current = session.current_workspace();
    for workspace in &session.workspaces {
        let place = area(x, 5, 30, 30);
        let (_, dot) = swatch(session.theme, workspace.tint());
        let selected = workspace.id == current;
        let discs = if selected {
            vec![(9.5, colors.ring), (6.5, dot)]
        } else {
            vec![(4.0, dot)]
        };
        scene.art(place, Art::Discs(discs));
        let state = if selected { ", selected" } else { "" };
        scene.press(
            place,
            8.0,
            format!("Workspace {}{state}", workspace.name),
            Command::Workspace(workspace.id),
        );
        if let Some(Item::Press(_, press)) = scene.items.last_mut() {
            press.tip = format!("{}\nRight-click to edit", workspace.name);
        }
        x += 34;
    }
    if session.workspaces.len() < MAX_WORKSPACES {
        scene.icon_button(
            area(ROW_WIDTH - 36, 3, 34, 34),
            (Icon::Add, 16.0),
            colors.muted,
            "New workspace",
            Command::Show(Popup::NewSpace),
        );
    }
    Sheet {
        w: ROW_WIDTH,
        h: H,
        items: scene.items,
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::{Sample, looks};
    use super::*;
    use crate::controls::scene::check::{assert_fits, measure, texts};

    #[test]
    fn bars_fit_with_every_state() {
        let mut sample = Sample::new();
        while sample.session.add_workspace("", 2).is_some() {}
        for look in looks() {
            for page in [None, Some(Page::History)] {
                sample.open.page = page;
                for w in [120, 560] {
                    let sheet = address_bar(&sample.status(), w, look.shell(), &measure);
                    assert_fits(&sheet.items, sheet.w, sheet.h);
                }
            }
            for sheet in [
                tiles(&sample.session, &look, &measure),
                footer(&sample.status(), &look, &measure),
            ] {
                assert_fits(&sheet.items, sheet.w, sheet.h);
            }
        }
    }

    #[test]
    fn a_page_of_the_browser_offers_no_site_settings() {
        let mut sample = Sample::new();
        let look = looks()[0].shell();
        let site = |sample: &Sample| {
            address_bar(&sample.status(), 400, look, &measure)
                .items
                .iter()
                .any(|i| matches!(i, Item::Press(_, p) if p.command == Command::Show(Popup::Site)))
        };
        assert!(site(&sample));
        sample.open.page = Some(Page::Favourites);
        assert!(!site(&sample));
        sample.open.page = None;
        sample.session.new_private_tab(String::new());
        assert!(!site(&sample));
        let sheet = address_bar(&sample.status(), 400, look, &measure);
        assert!(texts(&sheet.items).contains(&"Private".to_owned()));
    }
}
