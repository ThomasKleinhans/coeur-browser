//! Floating panels. Each one lives in its own overlay, made when it opens and
//! destroyed when it closes, so a closed panel costs nothing.
use super::screens::*;
use super::surface::{Ruler, Surface, with_ruler};
use super::*;
use crate::core::Popup;

/// A panel above the window.
struct Layer {
    overlay: OverlayController,
    surface: Surface,
    scale: f32,
}

impl Layer {
    fn open(window: &Window, scale: f32) -> Option<Self> {
        // The background stays transparent, so the rounded corners show what
        // is behind them.
        let surface = Surface::new(0)?;
        let overlay = window.add_overlay_view(
            Some(&mut View::from(&surface.panel)),
            DockingMode::CUSTOM,
            1,
        )?;
        Some(Self {
            overlay,
            surface,
            scale,
        })
    }

    fn show(&mut self, look: &Look, sheet: Sheet, (x, y): (i32, i32)) {
        self.overlay.set_bounds(Some(&Rect {
            x,
            y,
            width: sheet.w,
            height: sheet.h,
        }));
        if self.overlay.is_visible() == 0 {
            self.overlay.set_visible(1);
        }
        let mut items = scene::chrome(sheet.w, sheet.h, look);
        items.extend(sheet.items);
        self.surface.show((sheet.w, sheet.h), 0, items);
    }
}

impl Drop for Layer {
    fn drop(&mut self) {
        if self.overlay.is_valid() != 0 {
            self.overlay.destroy();
        }
    }
}

/// Places the panels are aligned with, in window coordinates.
pub(super) struct Anchors {
    pub window: (i32, i32),
    pub page: Rect,
    pub address: Rect,
    pub menu: Rect,
    pub footer: Option<Rect>,
}

#[derive(Default)]
pub(super) struct Popups {
    /// Catches clicks outside the open panel.
    backdrop: Option<(OverlayController, LabelButton)>,
    main: Option<(Popup, Layer)>,
    permission: Option<Layer>,
    offer: Option<Layer>,
    find: Option<Layer>,
    toast: Option<Layer>,
    /// Last message read to a screen reader.
    told: u64,
}

fn fits(value: i32, size: i32, limit: i32) -> i32 {
    value.min(limit - size - 8).max(8)
}

impl Popups {
    /// True when the rest of the window waits. The address field lets every
    /// click through, and the click closes it.
    pub fn modal(&self) -> bool {
        self.backdrop.is_some()
    }

    pub fn surface(&self) -> Option<&Surface> {
        self.main.as_ref().map(|(_, layer)| &layer.surface)
    }

    /// The small panels that leave the rest of the window in use.
    pub fn sides(&self) -> impl Iterator<Item = &Surface> {
        [&self.permission, &self.offer, &self.find, &self.toast]
            .into_iter()
            .flatten()
            .map(|layer| &layer.surface)
    }

    pub fn update(
        &mut self,
        window: &Window,
        status: &Status,
        colors: &Palette,
        ruler: &Ruler,
        anchors: &Anchors,
    ) {
        let look = colors.panel();
        let scale = scale(window);
        let wanted = status.open.popup;
        // Another panel or another display needs new views.
        if self
            .main
            .as_ref()
            .is_some_and(|(shown, layer)| Some(*shown) != wanted || layer.scale != scale)
        {
            self.main = None;
        }
        crate::engine::hold_keyboard(wanted.is_some());
        let address = wanted == Some(Popup::Address);
        context::report_presses(address);
        self.cover(window, wanted.is_some() && !address);
        if let Some(popup) = wanted {
            let opened = self.main.is_none();
            if opened {
                self.main = Layer::open(window, scale).map(|layer| (popup, layer));
            }
            if let Some((_, layer)) = &mut self.main {
                let (sheet, place) = with_ruler(ruler, |measure| {
                    content(popup, status, colors, measure, anchors)
                });
                let words = opened.then(|| speech::words(&sheet)).flatten();
                layer.show(&look, sheet, place);
                if let Some(words) = words {
                    // The rest of the menu is made of buttons.
                    let menu = popup == Popup::Menu;
                    speech::say(window, if menu { "Menu" } else { &words });
                }
                if opened {
                    layer.surface.take_focus();
                }
            }
        }
        let asked = self.permission.is_some();
        let quiet = wanted.is_none() && status.open.page.is_none();
        side(
            &mut self.permission,
            window,
            &look,
            scale,
            (quiet && status.request.is_some()).then(|| {
                let sheet = with_ruler(ruler, |measure| permission(status, look, measure));
                if !asked && let Some(words) = speech::words(&sheet) {
                    speech::say(window, &words);
                }
                let place = below(anchors, &sheet);
                (sheet, place)
            }),
        );
        let offered = self.offer.is_some();
        let login = status
            .vault
            .and_then(|desk| desk.offer.as_ref())
            .filter(|(tab, _)| *tab == status.session.active)
            .filter(|_| quiet && status.request.is_none());
        side(
            &mut self.offer,
            window,
            &look,
            scale,
            login.map(|(_, login)| {
                let sheet = with_ruler(ruler, |measure| offer(login, look, measure));
                if !offered && let Some(words) = speech::words(&sheet) {
                    speech::say(window, &words);
                }
                let place = below(anchors, &sheet);
                (sheet, place)
            }),
        );
        side(
            &mut self.find,
            window,
            &look,
            scale,
            status.open.find.as_ref().map(|search| {
                let sheet = with_ruler(ruler, |measure| find_bar(search, look, measure));
                let page = &anchors.page;
                let place = (page.x + page.width - sheet.w - 20, page.y + 12);
                (sheet, place)
            }),
        );
        if let Some(message) = &status.open.toast
            && self.told != message.id
        {
            self.told = message.id;
            speech::say(window, &message.text);
        }
        side(
            &mut self.toast,
            window,
            &look,
            scale,
            status.open.toast.as_ref().map(|message| {
                let sheet = with_ruler(ruler, |measure| toast(message, look, measure));
                let page = &anchors.page;
                let place = (
                    page.x + (page.width - sheet.w) / 2,
                    page.y + page.height - sheet.h - 18,
                );
                (sheet, place)
            }),
        );
    }

    fn cover(&mut self, window: &Window, needed: bool) {
        if !needed {
            if let Some((overlay, _)) = self.backdrop.take()
                && overlay.is_valid() != 0
            {
                overlay.destroy();
            }
            return;
        }
        if self.backdrop.is_none() {
            let target = Rc::new(RefCell::new(Some(Command::Dismiss)));
            let Some(button) = button("", target) else {
                return;
            };
            button.set_ink_drop_enabled(0);
            button.set_focusable(0);
            button.set_accessible_name(Some(&CefString::from("Close")));
            self.backdrop = window
                .add_overlay_view(Some(&mut View::from(&button)), DockingMode::CUSTOM, 0)
                .map(|overlay| (overlay, button));
        }
        if let Some((overlay, _)) = &self.backdrop {
            let size = window.client_area_bounds_in_screen();
            let bounds = overlay.bounds();
            if (bounds.width, bounds.height) != (size.width, size.height) {
                overlay.set_bounds(Some(&Rect { x: 0, y: 0, ..size }));
            }
            // Showing it again would put it above the open panel.
            if overlay.is_visible() == 0 {
                overlay.set_visible(1);
            }
        }
    }
}

/// Opens, updates or closes a panel that leaves the rest usable.
fn side(
    slot: &mut Option<Layer>,
    window: &Window,
    look: &Look,
    scale: f32,
    content: Option<(Sheet, (i32, i32))>,
) {
    let Some((sheet, place)) = content else {
        *slot = None;
        return;
    };
    if slot.as_ref().is_some_and(|layer| layer.scale != scale) {
        *slot = None;
    }
    if slot.is_none() {
        *slot = Layer::open(window, scale);
    }
    if let Some(layer) = slot {
        layer.show(look, sheet, place);
    }
}

fn below(anchors: &Anchors, sheet: &Sheet) -> (i32, i32) {
    (
        fits(anchors.address.x, sheet.w, anchors.window.0),
        anchors.address.y + 36,
    )
}

fn content(
    popup: Popup,
    status: &Status,
    colors: &Palette,
    measure: scene::Measure,
    anchors: &Anchors,
) -> (Sheet, (i32, i32)) {
    let look = colors.panel();
    let (width, height) = anchors.window;
    let page = &anchors.page;
    let centered = |sheet: Sheet, top: i32| {
        let x = page.x + (page.width - sheet.w) / 2;
        let y = page.y + top.min((page.height - sheet.h) / 2);
        let place = (fits(x, sheet.w, width), fits(y, sheet.h, height));
        (sheet, place)
    };
    match popup {
        Popup::Menu => {
            let sheet = menu(status, look, measure);
            let button = &anchors.menu;
            let place = (button.x + button.width - sheet.w, button.y + 37);
            (sheet, (fits(place.0, 312, width), place.1))
        }
        Popup::Address => {
            let found = results(status.session, status.open);
            let room = width - anchors.address.x - 8;
            let w = anchors.address.width.max(340).min(room);
            let place = (anchors.address.x, anchors.address.y - 3);
            (address(status, found, w, look, measure), place)
        }
        Popup::Palette => {
            let found = results(status.session, status.open);
            let top = 90.min(page.height / 8);
            let size = (640.min(page.width - 40), page.height - top - 20);
            let sheet = palette(status, found, size, look, measure);
            let x = page.x + (page.width - sheet.w) / 2;
            (sheet, (x, page.y + top))
        }
        Popup::Site => {
            let sheet = site_panel(status, look, measure);
            let place = below(anchors, &sheet);
            (sheet, place)
        }
        Popup::Downloads => {
            let max = height - 2 * BAR_HEIGHT - 24;
            let sheet = downloads(status, max, look, measure);
            let place = match &anchors.footer {
                Some(footer) => (footer.x, footer.y - sheet.h - 6),
                None => (10, BAR_HEIGHT + 4),
            };
            (sheet, place)
        }
        Popup::NewSpace | Popup::EditSpace(_) => {
            let edited = match popup {
                Popup::EditSpace(id) => Some(id),
                _ => None,
            };
            let sheet = workspace(status, edited, status.session.theme, look, measure);
            let bottom = anchors.footer.as_ref().map_or(height - 48, |f| f.y);
            let place = (10, bottom - sheet.h - 6);
            (sheet, place)
        }
        Popup::Quit => centered(quit(status, look, measure), 190),
        Popup::Erase => centered(erase(status, look, measure), 130),
        Popup::Import => centered(import(status, look, measure), 130),
        Popup::Passwords => {
            let sheet = key_panel(status, look, measure);
            let place = below(anchors, &sheet);
            (sheet, place)
        }
        Popup::Confirm => centered(confirm(status, look, measure), 130),
        Popup::SignOut => centered(forget(false, look, measure), 130),
        Popup::RemovePasswords => centered(forget(true, look, measure), 130),
    }
}

/// Scale of the display the window is on.
pub(super) fn scale(window: &Window) -> f32 {
    window
        .display()
        .map_or(1.0, |display| display.device_scale_factor())
}
