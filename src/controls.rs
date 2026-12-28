use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use cef::*;

use crate::{
    core::{
        Choice, Command, Favicon, Field, Key, Page, Popup, Section, Session, TabAct, Theme,
        VaultAct, Zoom,
    },
    ui::command,
    vault::Secret,
};
mod art;
mod context;
mod design;
mod icon;
mod menus;
mod popups;
mod scene;
mod screens;
mod scroll;
mod speech;
mod surface;
mod tabs;
mod text_mask;
use art::{Caption, Fills, Glyph, Icon};
use design::*;
use popups::{Anchors, Popups};
use scroll::Scroller;
use surface::{Ruler, Surface, with_ruler};
use tabs::{RowChrome, Tabs};

pub(crate) use context::{KEYBOARD, watch as watch_input};
pub(crate) use design::site;
pub(crate) use icon::set_window_icon;
pub(crate) use screens::{Open, Search, Status, Toast, Update, Usage};
pub(crate) use screens::{choice, found_position};
pub(crate) use speech::say as tell;
pub(crate) use tabs::{TabItem, TabState};

/// What a button does when pressed. Rows are reused, so it can change.
type Target = Rc<RefCell<Option<Command>>>;

fn sends(command: Command) -> Target {
    Rc::new(RefCell::new(Some(command)))
}

wrap_button_delegate! {
    struct Pressed {
        target: Target,
        chrome: Option<(Rc<RowChrome>, u8)>,
    }

    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(0); }
        }
        fn on_focus(&self, _view: Option<&mut View>) { command(Command::Focused); }
    }

    impl ButtonDelegate {
        fn on_button_state_changed(&self, button: Option<&mut Button>) {
            if let (Some((chrome, role)), Some(button)) = (&self.chrome, button) {
                chrome.pointed(*role, matches!(button.state(), ButtonState::HOVERED | ButtonState::PRESSED));
            }
        }

        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            if let Some(target) = self.target.borrow().as_ref() {
                command(target.clone());
            }
        }
    }
}

fn field_text(field: &Textfield) -> String {
    CefString::from(&field.text()).to_string()
}

/// Sidebar, back, forward and reload. The sidebar and the compact top bar each
/// have one, because a native view has a single parent.
struct Navigation {
    panel: Panel,
    toggle: LabelButton,
    back: LabelButton,
    forward: LabelButton,
    load: LabelButton,
    reload: Target,
}

impl Navigation {
    fn install(compact: bool) -> Option<Self> {
        let width = if compact { 142 } else { ROW_WIDTH };
        let panel = sized(Rc::new(Cell::new(width)), BAR_HEIGHT)?;
        stack_layout(&panel, true, edges(0, 0, 0, 0), 2, AxisAlignment::CENTER)?;
        let control = |name, target| icon_control(name, target, 32, 32);
        let reload = sends(Command::Reload);
        let toggle = control(
            if compact {
                "Show sidebar (Ctrl+Shift+B)"
            } else {
                "Hide sidebar (Ctrl+Shift+B)"
            },
            sends(Command::ToggleSidebar),
        )?;
        let back = control("Back (Alt+Left)", sends(Command::Back))?;
        let forward = control("Forward (Alt+Right)", sends(Command::Forward))?;
        let load = control("Reload (Ctrl+R)", reload.clone())?;
        // Same places in both, so that the buttons stay under the pointer when
        // the sidebar opens or closes.
        for button in [&toggle, &back, &forward, &load] {
            add_button(&panel, button);
        }
        Some(Self {
            panel,
            toggle,
            back,
            forward,
            load,
            reload,
        })
    }

    fn theme(&self, colors: &Palette) {
        for (button, icon) in [
            (&self.toggle, Icon::Sidebar),
            (&self.back, Icon::Back),
            (&self.forward, Icon::Forward),
        ] {
            set_icon(button, icon, 17.0, (32, 32), 8.0, colors, colors.text);
        }
    }

    fn show_loading(&self, loading: bool, colors: &Palette) {
        let (icon, name) = if loading {
            (Icon::Close, "Stop loading")
        } else {
            (Icon::Reload, "Reload (Ctrl+R)")
        };
        self.reload.replace(Some(if loading {
            Command::Stop
        } else {
            Command::Reload
        }));
        let button = &self.load;
        set_icon(button, icon, 16.0, (32, 32), 8.0, colors, colors.text);
        label(button, "", name);
        button.set_tooltip_text(Some(&CefString::from(name)));
    }
}

/// A page drawn by the browser over the hidden web page.
struct Cover {
    kind: CoverKind,
    scale: f32,
    scroll: Scroller,
    surface: Surface,
}

#[derive(Clone, Copy, PartialEq)]
enum CoverKind {
    Page(Page),
    Failure,
    Private,
}

pub struct Controls {
    pub content: Panel,
    frame: Panel,
    outline: Rc<Cell<u32>>,
    sidebar: Panel,
    top: Panel,
    navigation: [Navigation; 2],
    ruler: Ruler,
    /// Address, tiles and footer. Remade for another display scale.
    bars: RefCell<Bars>,
    address_width: Cell<i32>,
    tabs: Tabs,
    favorite: LabelButton,
    favorite_state: Cell<Option<bool>>,
    /// Of the password module. Hidden while it is off.
    key: LabelButton,
    /// Whether there are logins for the page.
    key_state: Cell<Option<bool>>,
    menu_button: LabelButton,
    divider: LabelButton,
    captions: [LabelButton; 3],
    maximized: Cell<Option<bool>>,
    corners: Vec<(OverlayController, LabelButton)>,
    last_geometry: Cell<Option<(i32, i32, i32, i32)>>,
    look: Cell<Option<(Theme, usize, f32)>>,
    palette: Cell<Palette>,
    loading_shown: Cell<Option<bool>>,
    sheet: RefCell<Option<Cover>>,
    popups: RefCell<Popups>,
    /// Keys taken from the page while something is open.
    keys: Cell<(bool, bool, bool)>,
}

struct Bars {
    scale: f32,
    /// Panels that keep the place of each bar in the layout.
    slots: [Panel; 3],
    surfaces: [Surface; 3],
}

const ADDRESS: usize = 0;
const TILES: usize = 1;
const FOOTER: usize = 2;

impl Bars {
    fn install(scale: f32) -> Option<Self> {
        let slot = || -> Option<(Panel, Surface)> {
            let (panel, _) = stack(true, Insets::default(), 0, AxisAlignment::START)?;
            let surface = Surface::new(0)?;
            add_panel(&panel, &surface.panel);
            Some((panel, surface))
        };
        let (address, tiles, footer) = (slot()?, slot()?, slot()?);
        Some(Self {
            scale,
            slots: [address.0, tiles.0, footer.0],
            surfaces: [address.1, tiles.1, footer.1],
        })
    }

    fn rescale(&mut self, scale: f32) {
        if self.scale == scale {
            return;
        }
        self.scale = scale;
        for (slot, surface) in self.slots.iter().zip(&mut self.surfaces) {
            if let Some(new) = Surface::new(0) {
                slot.remove_child_view(Some(&mut View::from(&surface.panel)));
                add_panel(slot, &new.panel);
                *surface = new;
            }
        }
    }
}

fn button(label: &str, target: Target) -> Option<LabelButton> {
    button_with_chrome(label, target, None)
}

fn button_with_chrome(
    label: &str,
    target: Target,
    chrome: Option<(Rc<RowChrome>, u8)>,
) -> Option<LabelButton> {
    let mut delegate = Pressed::new(target, chrome);
    let button = label_button_create(Some(&mut delegate), Some(&CefString::from(label)))?;
    button.set_ink_drop_enabled(1);
    button.set_font_list(Some(&CefString::from(UI_FONT)));
    Some(button)
}

/// Fixes the size and removes the toolkit padding, so images fill the button.
fn bare(control: &LabelButton, width: i32, height: i32) {
    control.set_ink_drop_enabled(0);
    control.set_horizontal_alignment(HorizontalAlignment::CENTER);
    control.set_insets(Some(&Insets::default()));
    control.set_minimum_size(Some(&Size { width, height }));
    control.set_maximum_size(Some(&Size { width, height }));
}

fn icon_control(name: &str, target: Target, width: i32, height: i32) -> Option<LabelButton> {
    let control = button("", target)?;
    bare(&control, width, height);
    label(&control, "", name);
    control.set_tooltip_text(Some(&CefString::from(name)));
    Some(control)
}

fn set_icon(
    button: &LabelButton,
    icon: Icon,
    size: f32,
    (width, height): (i32, i32),
    radius: f32,
    colors: &Palette,
    color: u32,
) {
    let draw = |fill, color| {
        art::Surface {
            width,
            height,
            radius,
            fill,
            edge: 0,
        }
        .with(Glyph::Icon(icon), size, color)
    };
    art::set_states(button, colors.controls(), |fill| draw(fill, color));
    button.set_image(ButtonState::DISABLED, draw(0, colors.disabled()).as_mut());
}

fn set_text(button: &LabelButton, color: u32) {
    for state in [
        ButtonState::NORMAL,
        ButtonState::HOVERED,
        ButtonState::PRESSED,
    ] {
        button.set_text_color(state, color);
    }
}

fn image_surface() -> Option<LabelButton> {
    let surface = button("", Target::default())?;
    surface.set_focusable(0);
    surface.set_enabled(0);
    surface.set_ink_drop_enabled(0);
    surface.set_insets(Some(&Insets::default()));
    surface.set_horizontal_alignment(HorizontalAlignment::CENTER);
    Some(surface)
}

wrap_panel_delegate! {
    struct Sized {
        width: Rc<Cell<i32>>,
        height: i32,
        fill: Rc<Cell<u32>>,
    }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(self.fill.get()); }
        }
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: self.width.get(), height: self.height }
        }
    }
    impl PanelDelegate {}
}

// The toolkit gives every view an opaque background when it joins a window or
// when the theme changes. Views stacked over a fill restore their own there.
wrap_panel_delegate! {
    struct Backed { fill: u32 }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(self.fill); }
        }
    }
    impl PanelDelegate {}
}

fn sized(width: Rc<Cell<i32>>, height: i32) -> Option<Panel> {
    filled(width, height, Rc::default())
}

/// A panel of a given size whose background follows `fill`.
fn filled(width: Rc<Cell<i32>>, height: i32, fill: Rc<Cell<u32>>) -> Option<Panel> {
    panel_create(Some(&mut Sized::new(width, height, fill)))
}

/// Insets in CSS order.
const fn edges(top: i32, right: i32, bottom: i32, left: i32) -> Insets {
    Insets {
        top,
        left,
        bottom,
        right,
    }
}

fn stack(
    horizontal: bool,
    insets: Insets,
    gap: i32,
    align: AxisAlignment,
) -> Option<(Panel, BoxLayout)> {
    let panel = panel_create(Some(&mut Backed::new(0)))?;
    let layout = stack_layout(&panel, horizontal, insets, gap, align)?;
    Some((panel, layout))
}

fn stack_layout(
    panel: &Panel,
    horizontal: bool,
    insets: Insets,
    gap: i32,
    align: AxisAlignment,
) -> Option<BoxLayout> {
    panel.set_to_box_layout(Some(&BoxLayoutSettings {
        horizontal: i32::from(horizontal),
        inside_border_insets: insets,
        between_child_spacing: gap,
        cross_axis_alignment: align,
        ..Default::default()
    }))
}

/// Bounds relative to the client area, for draggable regions and overlays.
fn window_bounds(panel: &Panel, window: &Window) -> Rect {
    to_window(panel.bounds_in_screen(), window)
}

fn to_window(bounds: Rect, window: &Window) -> Rect {
    let origin = window.client_area_bounds_in_screen();
    Rect {
        x: bounds.x - origin.x,
        y: bounds.y - origin.y,
        ..bounds
    }
}

fn add_flex(parent: &Panel, layout: &BoxLayout, child: &Panel) {
    let mut view = View::from(child);
    parent.add_child_view(Some(&mut view));
    layout.set_flex_for_view(Some(&mut view), 1);
}

fn add_panel(parent: &Panel, child: &Panel) {
    parent.add_child_view(Some(&mut View::from(child)));
}

fn add_button(panel: &Panel, button: &LabelButton) {
    panel.add_child_view(Some(&mut View::from(button)));
}

fn label(button: &LabelButton, text: &str, accessible_name: &str) {
    button.set_text(Some(&CefString::from(text)));
    button.set_accessible_name(Some(&CefString::from(accessible_name)));
}

impl Controls {
    pub fn install(window: &Window) -> Option<Self> {
        let root = window.set_to_box_layout(Some(&BoxLayoutSettings {
            horizontal: 1,
            cross_axis_alignment: AxisAlignment::STRETCH,
            ..Default::default()
        }))?;
        let navigation = [Navigation::install(false)?, Navigation::install(true)?];
        let bars = Bars::install(popups::scale(window))?;
        let tabs = Tabs::install()?;

        let sidebar = sized(Rc::new(Cell::new(SIDEBAR_WIDTH)), 380)?;
        let sidebar_layout = stack_layout(
            &sidebar,
            false,
            edges(0, 2, 10, 10),
            14,
            AxisAlignment::STRETCH,
        )?;
        for child in [&navigation[0].panel, &bars.slots[TILES]] {
            add_panel(&sidebar, child);
        }
        add_flex(&sidebar, &sidebar_layout, &tabs.panel);
        add_panel(&sidebar, &bars.slots[FOOTER]);

        let favorite = icon_control(
            "Add to favourites (Ctrl+D)",
            sends(Command::Active(TabAct::Favourite)),
            32,
            32,
        )?;
        let key = icon_control("", sends(Command::Show(Popup::Passwords)), 32, 32)?;
        key.set_visible(0);
        let menu_button = icon_control("Menu", sends(Command::Show(Popup::Menu)), 32, 32)?;
        let divider = image_surface()?;
        bare(&divider, 13, 18);
        let captions = [
            ("Minimize", Command::MinimizeWindow),
            ("Maximize", Command::MaximizeWindow),
            ("Close", Command::CloseWindow),
        ]
        .map(|(name, command)| icon_control(name, sends(command), 46, BAR_HEIGHT));
        let [Some(minimize), Some(maximize), Some(close)] = captions else {
            return None;
        };
        let captions = [minimize, maximize, close];

        let (top, top_layout) = stack(true, edges(0, 0, 0, 10), 0, AxisAlignment::CENTER)?;
        add_panel(&top, &navigation[1].panel);
        add_panel(&top, &bars.slots[ADDRESS]);
        let (star, _) = stack(true, edges(0, 0, 0, 4), 0, AxisAlignment::CENTER)?;
        add_button(&star, &favorite);
        add_button(&star, &key);
        add_panel(&top, &star);
        let space = sized(Rc::new(Cell::new(0)), BAR_HEIGHT)?;
        add_flex(&top, &top_layout, &space);
        add_button(&top, &menu_button);
        add_button(&top, &divider);
        for caption in &captions {
            add_button(&top, caption);
        }

        // The page outline is the frame's background, one pixel around it.
        let outline = Rc::<Cell<u32>>::default();
        let frame = filled(Rc::default(), 0, outline.clone())?;
        let frame_layout =
            stack_layout(&frame, false, edges(1, 1, 1, 1), 0, AxisAlignment::STRETCH)?;
        let content = panel_create(None)?;
        content.set_to_fill_layout()?;
        add_flex(&frame, &frame_layout, &content);
        let (body, body_layout) = stack(false, edges(0, 7, 7, 7), 0, AxisAlignment::STRETCH)?;
        add_flex(&body, &body_layout, &frame);
        let (column, column_layout) = stack(false, edges(0, 0, 0, 0), 0, AxisAlignment::STRETCH)?;
        add_panel(&column, &top);
        add_flex(&column, &column_layout, &body);

        window.add_child_view(Some(&mut View::from(&sidebar)));
        let mut view = View::from(&column);
        window.add_child_view(Some(&mut view));
        root.set_flex_for_view(Some(&mut view), 1);
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            shortcut.register(window, ACCELERATOR_START + index as i32);
        }

        let mut corners = Vec::with_capacity(4);
        for _ in 0..4 {
            let corner = image_surface()?;
            bare(&corner, PAGE_RADIUS + 1, PAGE_RADIUS + 1);
            let overlay =
                window.add_overlay_view(Some(&mut View::from(&corner)), DockingMode::CUSTOM, 0)?;
            corners.push((overlay, corner));
        }
        Some(Self {
            content,
            frame,
            outline,
            sidebar,
            top,
            navigation,
            ruler: Ruler::install()?,
            bars: RefCell::new(bars),
            address_width: Cell::new(ADDRESS_WIDTH),
            tabs,
            favorite,
            favorite_state: Cell::new(None),
            key,
            key_state: Cell::new(None),
            menu_button,
            divider,
            captions,
            maximized: Cell::new(None),
            corners,
            last_geometry: Cell::new(None),
            look: Cell::new(None),
            palette: Cell::new(Palette::of(Theme::Dark, 0)),
            loading_shown: Cell::new(None),
            sheet: RefCell::new(None),
            popups: RefCell::default(),
            keys: Cell::default(),
        })
    }

    /// Each workspace tints the whole shell, so this also runs when the
    /// workspace changes. `force` reapplies colors the system has reset.
    pub fn apply_theme(&self, window: &Window, session: &Session, force: bool) {
        let tint = if session.active().private {
            PRIVATE
        } else {
            session.tint()
        };
        // Images are drawn for one display scale.
        let scale = popups::scale(window);
        let look = Some((session.theme, tint, scale));
        if self.look.replace(look) == look && !force {
            return;
        }
        art::set_scale(scale);
        let colors = Palette::of(session.theme, tint);
        self.palette.set(colors);
        colors.install(window);
        window.set_background_color(colors.ground);
        self.sidebar.set_background_color(colors.ground);
        self.outline.set(colors.outline);
        self.frame.set_background_color(colors.outline);
        for navigation in &self.navigation {
            navigation.theme(&colors);
        }
        self.tabs.theme(&colors);
        set_icon(
            &self.menu_button,
            Icon::Menu,
            18.0,
            (32, 32),
            8.0,
            &colors,
            colors.text,
        );
        self.divider.set_image(
            ButtonState::DISABLED,
            art::divider(13, 18, colors.line).as_mut(),
        );
        self.set_caption(0, Caption::Minimize);
        self.set_caption(2, Caption::Close);
        for (index, (_, button)) in self.corners.iter().enumerate() {
            let image = art::corner(
                PAGE_RADIUS + 1,
                index % 2 == 1,
                index / 2 == 1,
                colors.ground,
                colors.outline,
            );
            button.set_image(ButtonState::DISABLED, image.clone().as_mut());
        }
        self.maximized.set(None);
        self.favorite_state.set(None);
        self.key_state.set(None);
        self.loading_shown.set(None);
    }

    fn set_caption(&self, index: usize, kind: Caption) {
        let colors = self.palette.get();
        let button = &self.captions[index];
        let close = matches!(kind, Caption::Close);
        let fills = Fills {
            rest: 0,
            hover: if close {
                0xffc42b1c
            } else {
                colors.caption_hover
            },
            pressed: if close {
                0xffa32417
            } else {
                colors.control_pressed
            },
        };
        art::set_states(button, fills, |fill| {
            let color = if close && fill != 0 {
                0xffffffff
            } else {
                colors.text
            };
            art::caption(kind, 46, BAR_HEIGHT, color, fill)
        });
    }

    /// Adapts the parts that depend on the window size before layout runs.
    pub fn fit(&self, window: &Window, compact: bool) {
        self.sidebar.set_visible(i32::from(!compact));
        self.navigation[1].panel.set_visible(i32::from(compact));
        self.address_width
            .set(address_width(window.size().width, compact));
        self.bars.borrow_mut().rescale(popups::scale(window));
    }

    /// First pass, before layout: everything that takes part in it.
    pub fn update(&self, tabs: &[TabItem], status: &Status) {
        let colors = self.palette.get();
        let session = status.session;
        let page = status.open.page;
        // With a page of the browser open, no tab is the current one.
        let active = page.is_none().then_some(session.active);
        self.tabs.update(tabs, active, &colors);

        let sheets = with_ruler(&self.ruler, |measure| {
            [
                screens::address_bar(status, self.address_width.get(), colors.shell(), measure),
                screens::tiles(session, &colors, measure),
                screens::footer(status, &colors, measure),
            ]
        });
        let mut bars = self.bars.borrow_mut();
        let bars = &mut *bars;
        for ((slot, surface), sheet) in bars.slots.iter().zip(&mut bars.surfaces).zip(sheets) {
            slot.set_visible(i32::from(sheet.h > 0));
            surface.show((sheet.w, sheet.h), colors.ground, sheet.items);
        }

        if self.loading_shown.replace(Some(status.loading)) != Some(status.loading) {
            for navigation in &self.navigation {
                navigation.show_loading(status.loading, &colors);
            }
        }
        for navigation in &self.navigation {
            navigation
                .back
                .set_enabled(i32::from(status.back || page.is_some()));
            navigation.forward.set_enabled(i32::from(status.forward));
        }

        self.favorite
            .set_visible(i32::from(page.is_none() && !status.private_start()));
        let saved = session.favorite(&session.active().url);
        if self.favorite_state.replace(Some(saved)) != Some(saved) {
            let (icon, color, name) = if saved {
                (
                    Icon::StarFilled,
                    colors.star,
                    "Remove from favourites (Ctrl+D)",
                )
            } else {
                (Icon::Star, colors.text, "Add to favourites (Ctrl+D)")
            };
            let button = &self.favorite;
            set_icon(button, icon, 17.0, (32, 32), 8.0, &colors, color);
            label(button, "", name);
            button.set_tooltip_text(Some(&CefString::from(name)));
        }

        let vault = status
            .vault
            .filter(|_| page.is_none() && !status.private_start());
        self.key.set_visible(i32::from(vault.is_some()));
        if let Some(desk) = vault {
            let known = desk.count(&session.active().url) > 0;
            if self.key_state.replace(Some(known)) != Some(known) {
                let (color, name) = if known {
                    (colors.star, "Passwords, with a login for this site")
                } else {
                    (colors.text, "Passwords")
                };
                set_icon(&self.key, Icon::Key, 17.0, (32, 32), 8.0, &colors, color);
                label(&self.key, "", name);
                self.key
                    .set_tooltip_text(Some(&CefString::from("Passwords")));
            }
        }
    }

    /// Second pass, once the window has its layout: pages of the browser and
    /// panels, which are placed from the position of other parts.
    ///
    /// Returns true when what fills the page area has changed.
    pub fn update_above(&self, window: &Window, status: &Status) -> bool {
        let changed = self.update_sheet(window, status);
        let relative = |bounds: Rect| to_window(bounds, window);
        let size = window.client_area_bounds_in_screen();
        let bars = self.bars.borrow();
        let shown = self.sidebar.is_visible() != 0;
        let anchors = Anchors {
            window: (size.width, size.height),
            page: relative(self.frame.bounds_in_screen()),
            address: relative(bars.slots[ADDRESS].bounds_in_screen()),
            menu: relative(self.menu_button.bounds_in_screen()),
            footer: shown.then(|| relative(bars.slots[FOOTER].bounds_in_screen())),
        };
        self.popups
            .borrow_mut()
            .update(window, status, &self.palette.get(), &self.ruler, &anchors);
        self.watch_keys(window, status);
        self.update_geometry(window);
        changed
    }

    /// Escape and the arrows belong to the page unless something is open.
    fn watch_keys(&self, window: &Window, status: &Status) {
        let open = status.open;
        let wanted = (
            open.popup.is_some() || open.page.is_some() || open.find.is_some(),
            open.popup.is_some(),
            status.vault.is_some(),
        );
        let had = self.keys.replace(wanted);
        let with = i32::from;
        for (id, key, held, on, was) in [
            (KEY_START, 0x1b, false, wanted.0, had.0),
            (KEY_START + 1, 0x26, false, wanted.1, had.1),
            (KEY_START + 2, 0x28, false, wanted.1, had.1),
            (KEY_START + 3, i32::from(b'L'), true, wanted.2, had.2),
        ] {
            if on && !was {
                window.set_accelerator(id, key, with(held), with(held), 0, 1);
            } else if was && !on {
                window.remove_accelerator(id);
            }
        }
    }

    fn update_sheet(&self, window: &Window, status: &Status) -> bool {
        let wanted = if let Some(page) = status.open.page {
            Some(CoverKind::Page(page))
        } else if status.private_start() {
            Some(CoverKind::Private)
        } else {
            status.failure.map(|_| CoverKind::Failure)
        };
        let scale = popups::scale(window);
        let mut slot = self.sheet.borrow_mut();
        let mut changed = false;
        if let Some(sheet) =
            slot.take_if(|sheet| Some(sheet.kind) != wanted || sheet.scale != scale)
        {
            self.content
                .remove_child_view(Some(&mut View::from(&sheet.scroll.panel)));
            changed = true;
        }
        let Some(kind) = wanted else { return changed };
        let look = self.palette.get().page();
        let size = self.content.size();
        let mut added = false;
        if slot.is_none() {
            let Some(surface) = Surface::new(look.ground) else {
                return changed;
            };
            let Some(scroll) = Scroller::new(&surface.panel) else {
                return changed;
            };
            self.content
                .add_child_view(Some(&mut View::from(&scroll.panel)));
            *slot = Some(Cover {
                kind,
                scale,
                scroll,
                surface,
            });
            added = true;
        }
        let Some(sheet) = slot.as_mut() else {
            return changed;
        };
        let build = |w: i32| {
            with_ruler(&self.ruler, |measure| match kind {
                CoverKind::Page(Page::Favourites) => screens::favourites(status, w, look, measure),
                CoverKind::Page(Page::History) => screens::history(status, w, look, measure),
                CoverKind::Page(Page::Passwords) => screens::passwords(status, w, look, measure),
                CoverKind::Page(Page::Settings(section)) => {
                    screens::settings(status, section, w, look, measure)
                }
                CoverKind::Private => screens::private_start(w, size.height, look, measure),
                CoverKind::Failure => screens::failure(status, (w, size.height), look, measure),
            })
        };
        let mut built = build(size.width);
        if built.h > size.height {
            built = build(size.width - scroll::MARK_ROOM);
        }
        sheet.scroll.theme(&look);
        let height = built.h.max(size.height);
        sheet
            .surface
            .show((built.w, height), look.ground, built.items);
        sheet.scroll.fit(size.width, size.height, height);
        if added {
            self.content.invalidate_layout();
        }
        window.layout();
        changed || added
    }

    /// Text of a field on screen, which is left empty if it `takes` it.
    pub fn read(&self, field: Field, takes: bool) -> Option<Secret> {
        let popups = self.popups.borrow();
        let panel = popups.surface().and_then(|s| s.read(field, takes));
        panel.or_else(|| self.sheet.borrow().as_ref()?.surface.read(field, takes))
    }

    #[cfg(feature = "tab-smoke")]
    pub fn write(&self, field: Field, text: &str) {
        if let Some(surface) = self.popups.borrow().surface() {
            surface.write(field, text);
        }
        if let Some(cover) = self.sheet.borrow().as_ref() {
            cover.surface.write(field, text);
        }
    }

    /// Moves the focus into the page of the browser on screen.
    pub fn focus_cover(&self) {
        if let Some(cover) = self.sheet.borrow().as_ref() {
            let current = match cover.kind {
                CoverKind::Page(page) => Some(Command::OpenPage(page)),
                _ => None,
            };
            cover.surface.focus(current.as_ref());
        }
    }

    fn scrollers(&self, each: &mut dyn FnMut(&Scroller) -> bool) -> bool {
        let popups = self.popups.borrow();
        if let Some(surface) = popups.surface() {
            // The rest of the window waits under an open panel.
            return surface.scrollers(each);
        }
        self.sheet
            .borrow()
            .as_ref()
            .is_some_and(|c| each(&c.scroll))
            || each(&self.tabs.scroll)
    }

    /// Scrolls the list under a point of the screen.
    pub fn wheel(&self, x: i32, y: i32, distance: i32) {
        self.scrollers(&mut |scroller| scroller.wheel(x, y, distance));
        self.tabs.fill();
    }

    /// The tab under a point of the screen, unless a panel covers the window.
    /// It can be the open page of a favourite, under its tile.
    pub fn tab_at(&self, session: &Session, x: i32, y: i32) -> Option<u64> {
        if self.popups.borrow().modal() || self.sidebar.is_visible() == 0 {
            return None;
        }
        self.tabs.at(x, y).or_else(|| {
            let mut pages = session.tabs.iter().filter(|tab| !tab.listed());
            let tab = pages.find(|tab| {
                self.tile_of(tab)
                    .is_some_and(|bounds| contains(&bounds, x, y))
            })?;
            Some(tab.id)
        })
    }

    /// Where the tile of a favourite is on the screen, from its page.
    fn tile_of(&self, tab: &crate::core::Tab) -> Option<Rect> {
        let command = Command::OpenFavorite(tab.favorite.clone());
        let button = self.bars.borrow().surfaces[TILES].button_for(&command)?;
        Some(button.bounds_in_screen())
    }

    /// What the check of the sidebar aims at.
    #[cfg(feature = "tab-smoke")]
    pub fn places(&self, session: &Session) -> Vec<(String, Rect)> {
        let bars = self.bars.borrow();
        let tiles = session.tiles().filter_map(|page| {
            let command = Command::OpenFavorite(page.url.clone());
            let button = bars.surfaces[TILES].button_for(&command)?;
            Some((format!("tile {}", page.url), button.bounds_in_screen()))
        });
        let rows = session.workspace_tabs().filter_map(|tab| {
            let bounds = self.tabs.row_of(tab.id)?;
            Some((format!("tab {}", tab.id), bounds))
        });
        let content = [("page".to_owned(), self.content.bounds_in_screen())];
        tiles.chain(rows).chain(content).collect()
    }

    /// Whether a point of the screen is inside the open panel.
    pub fn in_panel(&self, x: i32, y: i32) -> bool {
        let popups = self.popups.borrow();
        popups
            .surface()
            .is_some_and(|surface| contains(&surface.panel.bounds_in_screen(), x, y))
    }

    /// Whether the keyboard is in a field outside the open panel.
    pub fn typing_elsewhere(&self, window: &Window) -> bool {
        let popups = self.popups.borrow();
        let inside = popups.surface().is_some_and(Surface::has_focus);
        let focused = window.focused_view();
        !inside && focused.is_some_and(|view| view.as_textfield().is_some())
    }

    /// Gives the keyboard back to the open panel.
    pub fn keep_keyboard(&self) {
        if let Some(surface) = self.popups.borrow().surface() {
            surface.take_focus();
        }
    }

    /// Shows the control that has just received the focus.
    pub fn follow_focus(&self, window: &Window) {
        if let Some(focused) = window.focused_view() {
            self.scrollers(&mut |scroller| {
                scroller.follow(&focused);
                false
            });
            self.tabs.fill();
        }
    }

    /// True when a page of the browser covers the web page.
    pub fn covered(status: &Status) -> bool {
        status.open.page.is_some() || status.private_start() || status.failure.is_some()
    }

    /// Moves the focus inside the open panel.
    pub fn step_focus(&self, step: isize) {
        if let Some(surface) = self.popups.borrow().surface() {
            surface.step_focus(step);
        }
    }

    /// Moves the keyboard around the parts of the window: the page, the small
    /// panels above it, the address and the tabs. False when it is the turn of
    /// the page.
    pub fn next_area(&self, window: &Window, forward: bool) -> bool {
        let popups = self.popups.borrow();
        let sides: Vec<_> = popups.sides().collect();
        let (address, tabs) = (sides.len() + 1, sides.len() + 2);
        let count = tabs + usize::from(self.sidebar.is_visible() != 0);
        // The page is the part 0.
        let current = sides.iter().position(|side| side.has_focus()).map_or_else(
            || {
                window.focused_view().map_or(0, |view| {
                    let bounds = view.bounds_in_screen();
                    let inside = |panel: &Panel| {
                        contains(&panel.bounds_in_screen(), bounds.x + 1, bounds.y + 1)
                    };
                    if self.sidebar.is_visible() != 0 && inside(&self.sidebar) {
                        tabs
                    } else if inside(&self.top) {
                        address
                    } else {
                        0
                    }
                })
            },
            |index| index + 1,
        );
        let next = (current + if forward { 1 } else { count - 1 }) % count;
        if next == 0 {
            return false;
        }
        if let Some(side) = sides.get(next - 1) {
            side.focus(None);
        } else if next == address {
            let edit = Command::Show(Popup::Address);
            self.bars.borrow().surfaces[ADDRESS].focus(Some(&edit));
        } else {
            return self.tabs.focus();
        }
        true
    }

    /// Opens the list of a setting under its button.
    pub fn choose(
        &self,
        window: &Window,
        session: &Session,
        desk: Option<&crate::vault::Desk>,
        choice: Choice,
    ) {
        let wanted = Command::Choose(choice);
        let popups = self.popups.borrow();
        let sheet = self.sheet.borrow();
        let button = popups
            .surface()
            .and_then(|surface| surface.button_for(&wanted))
            .or_else(|| sheet.as_ref()?.surface.button_for(&wanted));
        if let Some(button) = button {
            let bounds = button.bounds_in_screen();
            let corner = Point {
                x: bounds.x + bounds.width,
                y: bounds.y + bounds.height + 4,
            };
            let entries = menus::choices(session, desk, choice);
            menus::show(window, entries, corner, MenuAnchorPosition::TOPRIGHT);
        }
    }

    /// What a right click at a point of the screen is about.
    pub fn context_at(&self, session: &Session, x: i32, y: i32) -> Option<Context> {
        if let Some(tab) = self.tab_at(session, x, y) {
            return Some(Context::Tab(tab));
        }
        if self.popups.borrow().modal() || self.sidebar.is_visible() == 0 {
            return None;
        }
        let bars = self.bars.borrow();
        session
            .workspaces
            .iter()
            .find(|workspace| {
                bars.surfaces[FOOTER]
                    .button_for(&Command::Workspace(workspace.id))
                    .is_some_and(|b| contains(&b.bounds_in_screen(), x, y))
            })
            .map(|workspace| Context::Workspace(workspace.id))
    }

    /// Opens the menu of a tab, at the pointer or else beside its row.
    pub fn tab_menu(
        &self,
        window: &Window,
        session: &Session,
        tab: u64,
        sleeping: bool,
        point: Option<(i32, i32)>,
    ) {
        let point = point
            .map(|(x, y)| Point { x, y })
            .or_else(|| self.tabs.place_of(tab))
            .or_else(|| {
                let bounds = self.tile_of(session.tabs.iter().find(|t| t.id == tab)?)?;
                Some(Point {
                    x: bounds.x,
                    y: bounds.y + bounds.height,
                })
            });
        if let (Some(entries), Some(point)) = (menus::for_tab(session, tab, sleeping), point) {
            menus::show(window, entries, point, MenuAnchorPosition::TOPLEFT);
        }
    }

    /// The top of the window moves it, except on the controls. Windows then
    /// handles the drag, the double click and snapping by itself.
    fn drag_regions(&self, window: &Window) -> Vec<DraggableRegion> {
        let bars = self.bars.borrow();
        let buttons = self
            .navigation
            .iter()
            .flat_map(|n| [&n.toggle, &n.back, &n.forward, &n.load])
            .chain([&self.favorite, &self.key, &self.menu_button])
            .chain(&self.captions)
            .filter(|button| button.is_drawn() != 0)
            .map(|button| button.bounds_in_screen());
        let bar = Rect {
            width: window.client_area_bounds_in_screen().width,
            height: BAR_HEIGHT,
            ..Default::default()
        };
        // CEF applies the regions in order, so the controls come last.
        std::iter::once((bar, 1))
            .chain(
                buttons
                    .chain([bars.slots[ADDRESS].bounds_in_screen()])
                    .map(|bounds| (to_window(bounds, window), 0)),
            )
            .map(|(bounds, draggable)| DraggableRegion { bounds, draggable })
            .collect()
    }

    fn update_geometry(&self, window: &Window) {
        let maximized = window.is_maximized() != 0;
        if self.maximized.replace(Some(maximized)) != Some(maximized) {
            let (kind, name) = if maximized {
                (Caption::Restore, "Restore")
            } else {
                (Caption::Maximize, "Maximize")
            };
            self.set_caption(1, kind);
            label(&self.captions[1], "", name);
            self.captions[1].set_tooltip_text(Some(&CefString::from(name)));
        }
        // Under a panel, a click there must close the panel, not move the window.
        let regions = if self.popups.borrow().modal() {
            Vec::new()
        } else {
            self.drag_regions(window)
        };
        window.set_draggable_regions(Some(&regions));

        let page = window_bounds(&self.frame, window);
        let bounds = (page.x, page.y, page.width, page.height);
        if self.last_geometry.replace(Some(bounds)) == Some(bounds) {
            return;
        }
        let side = PAGE_RADIUS + 1;
        let visible = page.width > 2 * side && page.height > 2 * side;
        for (index, (overlay, _)) in self.corners.iter().enumerate() {
            overlay.set_bounds(Some(&Rect {
                x: page.x + if index % 2 == 1 { page.width - side } else { 0 },
                y: page.y
                    + if index / 2 == 1 {
                        page.height - side
                    } else {
                        0
                    },
                width: side,
                height: side,
            }));
            overlay.set_visible(i32::from(visible));
        }
    }
}

/// What each result of the open panel does, in order.
pub(crate) fn found(session: &Session, open: &Open) -> Vec<Command> {
    screens::results(session, open)
        .into_iter()
        .map(|found| found.command)
        .collect()
}

fn contains(bounds: &Rect, x: i32, y: i32) -> bool {
    (bounds.x..bounds.x + bounds.width).contains(&x)
        && (bounds.y..bounds.y + bounds.height).contains(&y)
}

/// Target of a right click.
pub(crate) enum Context {
    Tab(u64),
    Workspace(u64),
}

const ACCELERATOR_START: i32 = 1000;
/// Escape, Up and Down, registered only while something is open, then the key
/// of the password module.
const KEY_START: i32 = 1100;

struct Shortcut {
    key: i32,
    shift: bool,
    ctrl: bool,
    alt: bool,
    command: fn() -> Command,
}

impl Shortcut {
    const fn new(key: i32, shift: bool, ctrl: bool, alt: bool, command: fn() -> Command) -> Self {
        Self {
            key,
            shift,
            ctrl,
            alt,
            command,
        }
    }

    fn register(&self, window: &Window, id: i32) {
        window.set_accelerator(
            id,
            self.key,
            i32::from(self.shift),
            i32::from(self.ctrl),
            i32::from(self.alt),
            1,
        );
    }
}

const SHORTCUTS: &[Shortcut] = &[
    Shortcut::new(b'T' as i32, false, true, false, || Command::New),
    Shortcut::new(b'N' as i32, true, true, false, || Command::NewPrivate),
    Shortcut::new(b'K' as i32, false, true, false, || {
        Command::Show(Popup::Palette)
    }),
    Shortcut::new(b'P' as i32, false, true, false, || Command::Print),
    Shortcut::new(b'J' as i32, false, true, false, || {
        Command::Show(Popup::Downloads)
    }),
    Shortcut::new(b'H' as i32, false, true, false, || {
        Command::OpenPage(Page::History)
    }),
    Shortcut::new(b'O' as i32, true, true, false, || {
        Command::OpenPage(Page::Favourites)
    }),
    Shortcut::new(b'D' as i32, false, true, false, || {
        Command::Active(TabAct::Favourite)
    }),
    Shortcut::new(b'B' as i32, true, true, false, || Command::ToggleSidebar),
    Shortcut::new(0x25, true, true, false, || Command::CycleWorkspace(-1)),
    Shortcut::new(0x27, true, true, false, || Command::CycleWorkspace(1)),
    Shortcut::new(0x21, true, true, false, || Command::Active(TabAct::Up)),
    Shortcut::new(0x22, true, true, false, || Command::Active(TabAct::Down)),
    Shortcut::new(b'W' as i32, false, true, false, || Command::Close),
    Shortcut::new(b'T' as i32, true, true, false, || Command::Reopen),
    Shortcut::new(0x09, false, true, false, || Command::Next),
    Shortcut::new(0x09, true, true, false, || Command::Previous),
    Shortcut::new(b'L' as i32, false, true, false, || {
        Command::Show(Popup::Address)
    }),
    Shortcut::new(0xbc, false, true, false, || {
        Command::OpenPage(Page::Settings(Section::General))
    }),
    Shortcut::new(b'F' as i32, false, true, false, || Command::Find),
    Shortcut::new(0xbb, false, true, false, || Command::Zoom(Zoom::In)),
    Shortcut::new(0xbb, true, true, false, || Command::Zoom(Zoom::In)),
    Shortcut::new(0x6b, false, true, false, || Command::Zoom(Zoom::In)),
    Shortcut::new(0xbd, false, true, false, || Command::Zoom(Zoom::Out)),
    Shortcut::new(0x6d, false, true, false, || Command::Zoom(Zoom::Out)),
    Shortcut::new(b'0' as i32, false, true, false, || {
        Command::Zoom(Zoom::Reset)
    }),
    Shortcut::new(0x60, false, true, false, || Command::Zoom(Zoom::Reset)),
    Shortcut::new(0x25, false, false, true, || Command::Back),
    Shortcut::new(0x27, false, false, true, || Command::Forward),
    Shortcut::new(b'R' as i32, false, true, false, || Command::Reload),
    Shortcut::new(0x74, false, false, false, || Command::Reload),
    Shortcut::new(0x75, false, false, false, || Command::NextArea(true)),
    Shortcut::new(0x75, true, false, false, || Command::NextArea(false)),
];

fn shortcut_for(wanted: &Command) -> Option<&'static Shortcut> {
    SHORTCUTS
        .iter()
        .find(|shortcut| (shortcut.command)() == *wanted)
}

pub fn accelerator(id: i32) -> i32 {
    let key = match id - KEY_START {
        0 => Some(Key::Escape),
        1 => Some(Key::Up),
        2 => Some(Key::Down),
        _ => None,
    };
    let shortcut = || {
        let index = usize::try_from(id.checked_sub(ACCELERATOR_START)?).ok()?;
        SHORTCUTS.get(index).map(|shortcut| (shortcut.command)())
    };
    let fill = (id == KEY_START + 3).then_some(Command::Vault(VaultAct::Fill(None)));
    let Some(wanted) = key.map(Command::Key).or(fill).or_else(shortcut) else {
        return 0;
    };
    command(wanted);
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_unique_and_shown_where_they_apply() {
        for (index, a) in SHORTCUTS.iter().enumerate() {
            for b in &SHORTCUTS[index + 1..] {
                assert!((a.key, a.shift, a.ctrl, a.alt) != (b.key, b.shift, b.ctrl, b.alt));
            }
            // Menus name at least one key of every shortcut they offer.
            let command = (a.command)();
            assert!(shortcut_for(&command).is_some());
        }
        assert!(ACCELERATOR_START + (SHORTCUTS.len() as i32) < KEY_START);
        for command in [
            Command::New,
            Command::Find,
            Command::Print,
            Command::Active(TabAct::Up),
            Command::OpenPage(Page::History),
        ] {
            assert!(!screens::keys(&command).is_empty());
            assert!(shortcut_for(&command).is_some());
        }
    }
}
