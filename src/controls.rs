use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use cef::*;

use crate::{
    core::{Answer, Command, Theme},
    ui::command,
};
mod address;
mod art;
mod design;
mod downloads;
mod privacy;
mod productivity;
mod tabs;
mod text_mask;
use address::Address;
use art::{Caption, Fills, Glyph, Icon};
use design::*;
use downloads::{DownloadList, Target};
use privacy::{PermissionBar, PrivacySettings};
use productivity::Productivity;
use tabs::{RowChrome, Shape, Tabs, Tiles};

pub(crate) use design::site;
pub(crate) use productivity::ResultAction;
pub(crate) use tabs::TabItem;

/// State of the selected page.
#[derive(Default)]
pub struct PageState<'a> {
    pub status: &'a str,
    pub loading: bool,
    pub back: bool,
    pub forward: bool,
    pub question: Option<&'a str>,
    pub confirm_erase: bool,
    pub blocked: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    New,
    NewPrivate,
    Close,
    Reopen,
    Next,
    Previous,
    Back,
    Forward,
    Reload,
    Print,
    Focus,
    AllowSleep,
    Sleep,
    Protect,
    Settings,
    ToggleTheme,
    NewWorkspace,
    PreviousWorkspace,
    NextWorkspace,
    MoveWorkspace,
    WorkspaceEarlier,
    WorkspaceLater,
    TabEarlier,
    TabLater,
    Pin,
    Favorite,
    Compact,
    Palette,
    Favorites,
    History,
    Rename,
    MinimizeWindow,
    MaximizeWindow,
    CloseWindow,
    Menu,
    Downloads,
    ClearDownloads,
    Permission(Answer),
    ResetSite,
    EraseHistory,
    EraseData,
    AllowAds,
    ToggleBlocking,
}

impl Action {
    fn run(self) {
        command(match self {
            Self::New => Command::New,
            Self::NewPrivate => Command::NewPrivate,
            Self::Close => Command::Close,
            Self::Reopen => Command::Reopen,
            Self::Next => Command::Next,
            Self::Previous => Command::Previous,
            Self::Back => Command::Back,
            Self::Forward => Command::Forward,
            Self::Reload => Command::Reload,
            Self::Print => Command::Print,
            Self::Focus => Command::Focus,
            Self::AllowSleep => Command::AllowSleep,
            Self::Sleep => Command::Sleep,
            Self::Protect => Command::Protect,
            Self::Settings => Command::Settings,
            Self::ToggleTheme => Command::ToggleTheme,
            Self::NewWorkspace => Command::NewWorkspace,
            Self::PreviousWorkspace => Command::CycleWorkspace(-1),
            Self::NextWorkspace => Command::CycleWorkspace(1),
            Self::MoveWorkspace => Command::MoveWorkspace,
            Self::WorkspaceEarlier => Command::ReorderWorkspace(-1),
            Self::WorkspaceLater => Command::ReorderWorkspace(1),
            Self::TabEarlier => Command::ReorderTab(-1),
            Self::TabLater => Command::ReorderTab(1),
            Self::Pin => Command::Pin,
            Self::Favorite => Command::Favorite,
            Self::Compact => Command::Compact,
            Self::Palette => Command::Palette,
            Self::Favorites => Command::PaletteMode("favourites:".into()),
            Self::History => Command::PaletteMode("history:".into()),
            Self::Rename => Command::PaletteMode("rename ".into()),
            Self::MinimizeWindow => Command::MinimizeWindow,
            Self::MaximizeWindow => Command::MaximizeWindow,
            Self::CloseWindow => Command::CloseWindow,
            Self::Menu => Command::Menu,
            Self::Downloads => Command::Downloads,
            Self::ClearDownloads => Command::ClearDownloads,
            Self::Permission(answer) => Command::Permission(answer),
            Self::ResetSite => Command::ResetSite,
            Self::EraseHistory => Command::EraseHistory,
            Self::EraseData => Command::EraseData,
            Self::AllowAds => Command::AllowAds,
            Self::ToggleBlocking => Command::ToggleBlocking,
        });
    }
}

#[derive(Clone)]
enum ButtonAction {
    Readout,
    Fixed(Action),
    Tab(Rc<Cell<Option<u64>>>),
    Workspace(Rc<Cell<Option<u64>>>),
    CloseTab(Rc<Cell<Option<u64>>>),
    Search(Rc<RefCell<Option<ResultAction>>>),
    /// A favourite URL, or an empty slot that adds the current page.
    Tile(Rc<RefCell<Option<String>>>),
    Load(Rc<Cell<bool>>),
    Download(Rc<Cell<Option<Target>>>),
}

wrap_button_delegate! {
    struct Pressed {
        action: ButtonAction,
        chrome: Option<(Rc<RowChrome>, u8)>,
    }

    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(0); }
        }
    }

    impl ButtonDelegate {
        fn on_button_state_changed(&self, button: Option<&mut Button>) {
            if let (Some((chrome, role)), Some(button)) = (&self.chrome, button) {
                chrome.pointed(*role, matches!(button.state(), ButtonState::HOVERED | ButtonState::PRESSED));
            }
        }

        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            match &self.action {
                ButtonAction::Readout => {},
                ButtonAction::Fixed(action) => action.run(),
                ButtonAction::Tab(target) => {
                    if let Some(id) = target.get() {
                        command(Command::Select(id));
                    }
                }
                ButtonAction::Workspace(target) => {
                    if let Some(id) = target.get() { command(Command::Workspace(id)); }
                }
                ButtonAction::CloseTab(target) => {
                    if let Some(id) = target.get() { command(Command::CloseTab(id)); }
                }
                ButtonAction::Search(target) => {
                    match target.borrow().as_ref() {
                        Some(ResultAction::Select(id)) => command(Command::Select(*id)),
                        Some(ResultAction::Open(url)) => command(Command::OpenSaved(url.clone())),
                        None => {}
                    }
                }
                ButtonAction::Tile(target) => {
                    command(match target.borrow().as_ref() {
                        Some(url) => Command::OpenFavorite(url.clone()),
                        None => Command::Favorite,
                    });
                }
                ButtonAction::Load(loading) => {
                    command(if loading.get() { Command::Stop } else { Command::Reload });
                }
                ButtonAction::Download(target) => {
                    if let Some(target) = target.get() {
                        command(match target {
                            Target::Cancel(id) => Command::CancelDownload(id),
                            Target::Reveal(id) => Command::ShowDownload(id),
                        });
                    }
                }
            }
        }
    }
}

fn field_text(field: &Textfield) -> String {
    CefString::from(&field.text()).to_string()
}

struct TabButton {
    button: LabelButton,
    target: Rc<Cell<Option<u64>>>,
}

impl TabButton {
    fn new(label: &str) -> Option<Self> {
        let target = Rc::new(Cell::new(None));
        Some(Self {
            button: button(label, ButtonAction::Tab(target.clone()))?,
            target,
        })
    }

    fn workspace() -> Option<Self> {
        let target = Rc::new(Cell::new(None));
        Some(Self {
            button: button("●", ButtonAction::Workspace(target.clone()))?,
            target,
        })
    }

    fn set_target(&self, target: Option<u64>) {
        self.target.set(target);
        self.button.set_enabled(i32::from(target.is_some()));
    }
}

/// Sidebar, back, forward and reload. The sidebar and the compact top bar each
/// have one, because a native view has a single parent.
struct Navigation {
    panel: Panel,
    drag_space: Option<Panel>,
    toggle: LabelButton,
    back: LabelButton,
    forward: LabelButton,
    load: LabelButton,
}

impl Navigation {
    fn install(compact: bool, loading: &Rc<Cell<bool>>) -> Option<Self> {
        let width = if compact { 142 } else { ROW_WIDTH };
        let panel = sized(Rc::new(Cell::new(width)), BAR_HEIGHT)?;
        let layout = stack_layout(&panel, true, edges(0, 0, 0, 0), 2, AxisAlignment::CENTER)?;
        let control = |name, action| icon_control(name, action, 32, 32);
        let toggle = control(
            if compact {
                "Show sidebar (Ctrl+Shift+B)"
            } else {
                "Hide sidebar (Ctrl+Shift+B)"
            },
            ButtonAction::Fixed(Action::Compact),
        )?;
        let back = control("Back (Alt+Left)", ButtonAction::Fixed(Action::Back))?;
        let forward = control("Forward (Alt+Right)", ButtonAction::Fixed(Action::Forward))?;
        let load = control("Reload (Ctrl+R)", ButtonAction::Load(loading.clone()))?;
        add_button(&panel, &toggle);
        let drag_space = if compact {
            None
        } else {
            let space = sized(Rc::new(Cell::new(0)), BAR_HEIGHT)?;
            add_flex(&panel, &layout, &space);
            Some(space)
        };
        for button in [&back, &forward, &load] {
            add_button(&panel, button);
        }
        Some(Self {
            panel,
            drag_space,
            toggle,
            back,
            forward,
            load,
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
        let button = &self.load;
        set_icon(button, icon, 16.0, (32, 32), 8.0, colors, colors.text);
        label(button, "", name);
        button.set_tooltip_text(Some(&CefString::from(name)));
    }
}

const MENU_START: i32 = 2000;
const MENU: &[(&str, Action)] = &[
    ("Search and commands", Action::Palette),
    ("New private tab (Ctrl+Shift+N)", Action::NewPrivate),
    ("Favourites", Action::Favorites),
    ("History", Action::History),
    ("Downloads", Action::Downloads),
    ("Print (Ctrl+P)", Action::Print),
    ("Switch theme", Action::ToggleTheme),
    ("Settings (Ctrl+,)", Action::Settings),
];

wrap_menu_model_delegate! {
    struct MenuCommands {}
    impl MenuModelDelegate {
        fn execute_command(&self, _menu: Option<&mut MenuModel>, id: i32, _flags: EventFlags) {
            let entry = id
                .checked_sub(MENU_START)
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| MENU.get(index));
            if let Some((_, action)) = entry {
                action.run();
            }
        }
    }
}

fn page_menu() -> Option<MenuModel> {
    let menu = menu_model_create(Some(&mut MenuCommands::new()))?;
    let empty = MENU_START - 1;
    menu.add_item(empty, Some(&CefString::from("No extensions installed")));
    menu.set_enabled(empty, 0);
    for (index, (name, action)) in MENU.iter().enumerate() {
        if matches!(action, Action::Palette | Action::ToggleTheme) {
            menu.add_separator();
        }
        let id = MENU_START + index as i32;
        menu.add_item(id, Some(&CefString::from(*name)));
        // Shown next to the label. The window handles the keys. The toolkit
        // spells the comma of the settings shortcut out, so its label has it.
        if let Some(shortcut) = SHORTCUTS
            .iter()
            .find(|entry| entry.action == *action && entry.key != 0xbc)
        {
            menu.set_accelerator(
                id,
                shortcut.key,
                i32::from(shortcut.shift),
                i32::from(shortcut.ctrl),
                i32::from(shortcut.alt),
            );
        }
    }
    Some(menu)
}

pub struct Controls {
    pub content: Panel,
    frame: Panel,
    outline: Rc<Cell<u32>>,
    sidebar: Panel,
    navigation: [Navigation; 2],
    address: Address,
    tiles: Tiles,
    tabs: Tabs,
    productivity: Productivity,
    downloads: DownloadList,
    permission: PermissionBar,
    privacy: PrivacySettings,
    favorite: LabelButton,
    favorite_state: Cell<Option<bool>>,
    menu_button: LabelButton,
    menu: MenuModel,
    divider: LabelButton,
    captions: [LabelButton; 3],
    maximized: Cell<Option<bool>>,
    drag_space: Panel,
    corners: Vec<(OverlayController, LabelButton)>,
    last_geometry: Cell<Option<(i32, i32, i32, i32)>>,
    settings: Panel,
    theme_button: LabelButton,
    look: Cell<Option<(Theme, u64)>>,
    palette: Cell<Palette>,
    buttons: Vec<LabelButton>,
    active: Cell<Option<u64>>,
    loading: Rc<Cell<bool>>,
    loading_shown: Cell<Option<bool>>,
    resource_summary: LabelButton,
    allow_sleep: LabelButton,
    sleep: LabelButton,
    protect: LabelButton,
    resource_actions: Cell<Option<ResourceActions>>,
    status: LabelButton,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ResourceActions {
    protected: bool,
    allowed: bool,
    confirmation: Option<bool>,
}

fn button(label: &str, action: ButtonAction) -> Option<LabelButton> {
    button_with_chrome(label, action, None)
}

fn button_with_chrome(
    label: &str,
    action: ButtonAction,
    chrome: Option<(Rc<RowChrome>, u8)>,
) -> Option<LabelButton> {
    let mut delegate = Pressed::new(action, chrome);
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

fn icon_control(name: &str, action: ButtonAction, width: i32, height: i32) -> Option<LabelButton> {
    let control = button("", action)?;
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
    let surface = button("", ButtonAction::Readout)?;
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

fn group(horizontal: bool, padding: i32) -> Option<(Panel, BoxLayout)> {
    let insets = edges(padding, padding, padding, padding);
    stack(horizontal, insets, 4, AxisAlignment::STRETCH)
}

/// Bounds relative to the client area, for draggable regions and overlays.
fn window_bounds(panel: &Panel, window: &Window) -> Rect {
    let origin = window.client_area_bounds_in_screen();
    let bounds = panel.bounds_in_screen();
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

fn readout(name: &str) -> Option<LabelButton> {
    let field = button("", ButtonAction::Readout)?;
    field.set_focusable(0);
    field.set_enabled(0);
    field.set_insets(Some(&Insets::default()));
    field.set_horizontal_alignment(HorizontalAlignment::LEFT);
    field.set_accessible_name(Some(&CefString::from(name)));
    Some(field)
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
        let loading = Rc::new(Cell::new(false));
        let productivity = Productivity::install()?;
        let downloads = DownloadList::install()?;
        let permission = PermissionBar::install()?;
        let privacy = PrivacySettings::install()?;
        let navigation = [
            Navigation::install(false, &loading)?,
            Navigation::install(true, &loading)?,
        ];
        let tiles = Tiles::install()?;
        let tabs = Tabs::install()?;

        let sidebar = sized(Rc::new(Cell::new(SIDEBAR_WIDTH)), 380)?;
        let sidebar_layout = stack_layout(
            &sidebar,
            false,
            edges(6, 2, 10, 10),
            14,
            AxisAlignment::STRETCH,
        )?;
        for child in [&navigation[0].panel, &tiles.panel] {
            add_panel(&sidebar, child);
        }
        add_flex(&sidebar, &sidebar_layout, &tabs.panel);
        add_panel(&sidebar, &productivity.footer);

        let address = Address::install()?;
        let favorite = icon_control(
            "Add to favourites (Ctrl+D)",
            ButtonAction::Fixed(Action::Favorite),
            32,
            32,
        )?;
        let menu_button = icon_control(
            "Extensions and settings",
            ButtonAction::Fixed(Action::Menu),
            32,
            32,
        )?;
        let divider = image_surface()?;
        bare(&divider, 13, 18);
        let captions = [
            ("Minimize", Action::MinimizeWindow),
            ("Maximize", Action::MaximizeWindow),
            ("Close", Action::CloseWindow),
        ]
        .map(|(name, action)| icon_control(name, ButtonAction::Fixed(action), 46, BAR_HEIGHT));
        let [Some(minimize), Some(maximize), Some(close)] = captions else {
            return None;
        };
        let captions = [minimize, maximize, close];

        let (top, top_layout) = stack(true, edges(0, 0, 0, 10), 0, AxisAlignment::CENTER)?;
        add_panel(&top, &navigation[1].panel);
        add_panel(&top, &address.panel);
        let drag_space = sized(Rc::new(Cell::new(0)), BAR_HEIGHT)?;
        add_flex(&top, &top_layout, &drag_space);
        let (actions, _) = stack(true, edges(0, 0, 0, 0), 2, AxisAlignment::CENTER)?;
        add_button(&actions, &favorite);
        add_button(&actions, &menu_button);
        add_panel(&top, &actions);
        add_button(&top, &divider);
        for caption in &captions {
            add_button(&top, caption);
        }

        let (settings, _) = group(true, 0)?;
        let theme_button = button("", ButtonAction::Fixed(Action::ToggleTheme))?;
        let favorites = button("Favourites", ButtonAction::Fixed(Action::Favorites))?;
        let history = button("History", ButtonAction::Fixed(Action::History))?;
        let close_settings = button("Close settings", ButtonAction::Fixed(Action::Settings))?;
        for button in [&theme_button, &favorites, &history, &close_settings] {
            add_button(&settings, button);
        }
        let resource_summary = readout("Browser resources")?;
        let (sleep_actions, _) = group(true, 0)?;
        let protect = button("", ButtonAction::Fixed(Action::Protect))?;
        let allow_sleep = button("", ButtonAction::Fixed(Action::AllowSleep))?;
        let sleep = button("", ButtonAction::Fixed(Action::Sleep))?;
        for button in [&protect, &allow_sleep, &sleep] {
            add_button(&sleep_actions, button);
        }
        let (settings_panel, _) = group(false, 8)?;
        add_panel(&settings_panel, &settings);
        add_button(&settings_panel, &resource_summary);
        add_panel(&settings_panel, &sleep_actions);
        add_panel(&settings_panel, &privacy.panel);
        settings_panel.set_visible(0);
        let status = readout("Page status")?;
        status.set_visible(0);

        // The page outline is the frame's background, one pixel around it.
        let outline = Rc::<Cell<u32>>::default();
        let frame = filled(Rc::default(), 0, outline.clone())?;
        let frame_layout =
            stack_layout(&frame, false, edges(1, 1, 1, 1), 0, AxisAlignment::STRETCH)?;
        let content = panel_create(None)?;
        content.set_to_fill_layout()?;
        add_flex(&frame, &frame_layout, &content);
        let (body, body_layout) = stack(false, edges(0, 7, 7, 7), 0, AxisAlignment::STRETCH)?;
        add_panel(&body, &settings_panel);
        add_panel(&body, &productivity.palette);
        add_panel(&body, &downloads.panel);
        add_panel(&body, &permission.panel);
        add_flex(&body, &body_layout, &frame);
        add_button(&body, &status);
        let (column, column_layout) = stack(false, edges(0, 0, 0, 0), 0, AxisAlignment::STRETCH)?;
        add_panel(&column, &top);
        add_flex(&column, &column_layout, &body);

        window.add_child_view(Some(&mut View::from(&sidebar)));
        let mut view = View::from(&column);
        window.add_child_view(Some(&mut view));
        root.set_flex_for_view(Some(&mut view), 1);
        for (index, shortcut) in SHORTCUTS.iter().enumerate() {
            window.set_accelerator(
                ACCELERATOR_START + index as i32,
                shortcut.key,
                i32::from(shortcut.shift),
                i32::from(shortcut.ctrl),
                i32::from(shortcut.alt),
                1,
            );
        }

        let mut corners = Vec::with_capacity(4);
        for _ in 0..4 {
            let corner = image_surface()?;
            bare(&corner, PAGE_RADIUS + 1, PAGE_RADIUS + 1);
            let overlay =
                window.add_overlay_view(Some(&mut View::from(&corner)), DockingMode::CUSTOM, 0)?;
            corners.push((overlay, corner));
        }

        let buttons = vec![
            theme_button.clone(),
            favorites,
            history,
            close_settings,
            protect.clone(),
            allow_sleep.clone(),
            sleep.clone(),
        ];
        Some(Self {
            content,
            frame,
            outline,
            sidebar,
            navigation,
            address,
            tiles,
            tabs,
            productivity,
            downloads,
            permission,
            privacy,
            favorite,
            favorite_state: Cell::new(None),
            menu_button,
            menu: page_menu()?,
            divider,
            captions,
            maximized: Cell::new(None),
            drag_space,
            corners,
            last_geometry: Cell::new(None),
            settings: settings_panel,
            theme_button,
            look: Cell::new(None),
            palette: Cell::new(Palette::of(Theme::Dark, 0)),
            buttons,
            active: Cell::new(None),
            loading,
            loading_shown: Cell::new(None),
            resource_summary,
            allow_sleep,
            sleep,
            protect,
            resource_actions: Cell::new(None),
            status,
        })
    }

    /// Each workspace tints the whole shell, so this also runs when the
    /// workspace changes. `force` reapplies colors the system has reset.
    pub fn apply_theme(&self, window: &Window, theme: Theme, workspace: u64, force: bool) {
        if self.look.replace(Some((theme, workspace))) == Some((theme, workspace)) && !force {
            return;
        }
        let colors = Palette::of(theme, workspace);
        self.palette.set(colors);
        colors.install(window);
        window.set_background_color(colors.ground);
        self.sidebar.set_background_color(colors.ground);
        self.outline.set(colors.outline);
        self.frame.set_background_color(colors.outline);
        for navigation in &self.navigation {
            navigation.theme(&colors);
        }
        self.address.theme(&colors);
        self.tiles.theme();
        self.tabs.theme(&colors);
        self.productivity.theme(&colors);
        self.downloads.theme(&colors);
        self.permission.theme(&colors);
        self.privacy.theme(&colors);
        set_icon(
            &self.menu_button,
            Icon::Extensions,
            17.0,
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
        self.loading_shown.set(None);
        for button in &self.buttons {
            colors.button(button);
        }
        for item in [&self.resource_summary, &self.status] {
            item.set_text_color(ButtonState::DISABLED, colors.text);
        }
        let name = match theme {
            Theme::Light => "Switch to dark theme",
            Theme::Dark => "Switch to light theme",
        };
        label(&self.theme_button, name, name);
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

    pub fn toggle_settings(&self) {
        let opening = self.settings.is_visible() == 0;
        self.settings.set_visible(i32::from(opening));
        if opening {
            self.theme_button.request_focus();
        } else {
            self.menu_button.request_focus();
        }
    }

    pub fn resources(
        &self,
        summary: &str,
        protected: bool,
        allowed: bool,
        confirmation: Option<bool>,
    ) {
        if CefString::from(&self.resource_summary.text()).to_string() != summary {
            self.resource_summary
                .set_text(Some(&CefString::from(summary)));
        }
        let actions = ResourceActions {
            protected,
            allowed,
            confirmation,
        };
        if self.resource_actions.replace(Some(actions)) == Some(actions) {
            return;
        }
        if protected {
            label(
                &self.protect,
                "Stop protecting",
                "Stop protecting this tab from sleep",
            );
        } else {
            label(&self.protect, "Protect tab", "Protect this tab from sleep");
        }
        match (allowed, confirmation) {
            (_, Some(false)) => label(
                &self.allow_sleep,
                "Confirm auto sleep",
                "Confirm one automatic sleep of this page",
            ),
            (true, _) => label(
                &self.allow_sleep,
                "Revoke auto sleep",
                "Withdraw this page's permission to sleep automatically",
            ),
            (false, _) => label(
                &self.allow_sleep,
                "Allow auto sleep",
                "Allow one automatic sleep of this page",
            ),
        }
        if confirmation == Some(true) {
            label(
                &self.sleep,
                "Confirm sleep",
                "Confirm putting this tab to sleep now",
            );
        } else {
            label(&self.sleep, "Sleep tab", "Put this tab to sleep now");
        }
        self.allow_sleep.set_enabled(i32::from(!protected));
        self.sleep.set_enabled(i32::from(!protected));
    }

    /// Adapts the parts that depend on the window size before layout runs.
    pub fn fit(&self, window: &Window, compact: bool) {
        self.sidebar.set_visible(i32::from(!compact));
        self.navigation[1].panel.set_visible(i32::from(compact));
        let width = address_width(window.size().width, compact);
        self.address.fit(width, &self.palette.get());
    }

    pub fn update(
        &self,
        window: &Window,
        tabs: &[TabItem],
        page: &PageState,
        session: &crate::core::Session,
    ) {
        let colors = self.palette.get();
        let tab = session.active();
        self.tabs
            .update(tabs, tab.id, window.size().height, &colors);
        self.tiles.update(session, &colors);
        self.productivity.update(session, session.theme, &colors);
        let changed_tab = self.active.replace(Some(tab.id)) != Some(tab.id);
        self.address
            .update(&tab.url, &tab.shown_title(), changed_tab, &colors);

        self.loading.set(page.loading);
        if self.loading_shown.replace(Some(page.loading)) != Some(page.loading) {
            for navigation in &self.navigation {
                navigation.show_loading(page.loading, &colors);
            }
        }
        for navigation in &self.navigation {
            navigation.back.set_enabled(i32::from(page.back));
            navigation.forward.set_enabled(i32::from(page.forward));
        }

        let saved = session.favorite(&tab.url);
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

        self.permission.update(page.question);
        if self.settings.is_visible() != 0 {
            self.privacy
                .update(&session.site_summary(&tab.url), page.confirm_erase);
            self.privacy.update_ads(
                page.blocked,
                session.ads_allowed_on(&tab.url),
                session.blocking_off,
            );
        }
        self.status.set_visible(i32::from(!page.status.is_empty()));
        if CefString::from(&self.status.text()).to_string() != page.status {
            self.status.set_text(Some(&CefString::from(page.status)));
        }
    }

    pub fn update_geometry(&self, window: &Window) {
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
        let region = |panel: &Panel| {
            let bounds = window_bounds(panel, window);
            (panel.is_drawn() != 0 && bounds.width > 0 && bounds.height > 0).then_some(
                DraggableRegion {
                    bounds,
                    draggable: 1,
                },
            )
        };
        let regions: Vec<_> = self.navigation[0]
            .drag_space
            .iter()
            .chain([&self.drag_space])
            .filter_map(region)
            .collect();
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

    /// Returns true when the window needs a new layout.
    pub fn show_downloads(&self, downloads: &crate::core::Downloads) -> bool {
        self.productivity.show_active(downloads.active());
        self.downloads.update(downloads)
    }

    pub fn toggle_downloads(&self) {
        if !self.downloads.toggle() {
            self.productivity.focus_downloads();
        }
    }

    pub fn toggle_palette(&self) {
        if !self.productivity.toggle("") {
            self.focus();
        }
    }

    pub fn query(&self, query: String) {
        self.productivity.set_query(query);
    }

    pub fn palette_mode(&self, text: &str) {
        self.productivity.open(text);
    }

    pub fn dismiss_palette(&self) {
        self.productivity.palette.set_visible(0);
    }

    pub fn first_result(
        &self,
        session: &crate::core::Session,
        query: &str,
    ) -> Option<ResultAction> {
        self.productivity.first(session, query)
    }

    pub fn focus(&self) {
        self.address.edit();
    }

    pub fn finish_address(&self) {
        self.address.finish();
    }

    pub fn address_blurred(&self, window: &Window) {
        self.address.blurred(window);
    }

    pub fn show_menu(&self, window: &Window) {
        let button = self.menu_button.bounds_in_screen();
        let corner = Point {
            x: button.x + button.width,
            y: button.y + button.height + 4,
        };
        window.show_menu(
            Some(&mut self.menu.clone()),
            Some(&corner),
            MenuAnchorPosition::TOPRIGHT,
        );
    }
}

const ACCELERATOR_START: i32 = 1000;

struct Shortcut {
    key: i32,
    shift: bool,
    ctrl: bool,
    alt: bool,
    action: Action,
}

impl Shortcut {
    const fn new(key: i32, shift: bool, ctrl: bool, alt: bool, action: Action) -> Self {
        Self {
            key,
            shift,
            ctrl,
            alt,
            action,
        }
    }
}

const SHORTCUTS: &[Shortcut] = &[
    Shortcut::new(b'T' as i32, false, true, false, Action::New),
    Shortcut::new(b'N' as i32, true, true, false, Action::NewPrivate),
    Shortcut::new(b'K' as i32, false, true, false, Action::Palette),
    Shortcut::new(b'P' as i32, false, true, false, Action::Print),
    Shortcut::new(b'J' as i32, false, true, false, Action::Downloads),
    Shortcut::new(b'D' as i32, false, true, false, Action::Favorite),
    Shortcut::new(b'B' as i32, true, true, false, Action::Compact),
    Shortcut::new(0x25, true, true, false, Action::PreviousWorkspace),
    Shortcut::new(0x27, true, true, false, Action::NextWorkspace),
    Shortcut::new(b'W' as i32, false, true, false, Action::Close),
    Shortcut::new(b'T' as i32, true, true, false, Action::Reopen),
    Shortcut::new(0x09, false, true, false, Action::Next),
    Shortcut::new(0x09, true, true, false, Action::Previous),
    Shortcut::new(b'L' as i32, false, true, false, Action::Focus),
    Shortcut::new(0xbc, false, true, false, Action::Settings),
    Shortcut::new(0x25, false, false, true, Action::Back),
    Shortcut::new(0x27, false, false, true, Action::Forward),
    Shortcut::new(b'R' as i32, false, true, false, Action::Reload),
    Shortcut::new(0x74, false, false, false, Action::Reload),
];

pub fn accelerator(id: i32) -> i32 {
    let shortcut = id
        .checked_sub(ACCELERATOR_START)
        .and_then(|index| usize::try_from(index).ok())
        .and_then(|index| SHORTCUTS.get(index));
    if let Some(shortcut) = shortcut {
        shortcut.action.run();
        return 1;
    }
    0
}
