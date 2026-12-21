use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use cef::*;

use crate::{
    core::{Command, Theme},
    ui::command,
};
mod design;
mod productivity;
use design::*;
use productivity::Productivity;
pub(crate) use productivity::ResultAction;

const TABS_PER_PAGE: usize = 7;

#[derive(Clone, Copy)]
enum Action {
    New,
    Close,
    Reopen,
    Next,
    Previous,
    Back,
    Forward,
    Reload,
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
}

impl Action {
    fn run(self) {
        command(match self {
            Self::New => Command::New,
            Self::Close => Command::Close,
            Self::Reopen => Command::Reopen,
            Self::Next => Command::Next,
            Self::Previous => Command::Previous,
            Self::Back => Command::Back,
            Self::Forward => Command::Forward,
            Self::Reload => Command::Reload,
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
            Self::Favorites => Command::PaletteMode("favoris:".into()),
            Self::History => Command::PaletteMode("historique:".into()),
            Self::Rename => Command::PaletteMode("renommer ".into()),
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
    Load(Rc<Cell<bool>>),
}

wrap_button_delegate! {
    struct Pressed {
        action: ButtonAction,
    }

    impl ViewDelegate {}

    impl ButtonDelegate {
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
                ButtonAction::Load(loading) => {
                    command(if loading.get() { Command::Stop } else { Command::Reload });
                }
            }
        }
    }
}

#[derive(Default)]
struct AddressState {
    url: RefCell<String>,
    editing: Cell<bool>,
}

impl AddressState {
    fn reset(&self, field: &Textfield) {
        self.editing.set(false);
        let text = CefString::from(self.url.borrow().as_str());
        field.set_text(Some(&text));
    }
}

fn field_text(field: &Textfield) -> String {
    CefString::from(&field.text()).to_string()
}

wrap_textfield_delegate! {
    struct AddressDelegate {
        state: Rc<AddressState>,
    }

    impl ViewDelegate {
        fn on_blur(&self, view: Option<&mut View>) {
            if self.state.editing.get() && let Some(field) = view.and_then(|view| view.as_textfield()) {
                self.state.reset(&field);
            }
        }
    }

    impl TextfieldDelegate {
        fn on_keyboard_event(
            &self,
            field: Option<&mut Textfield>,
            event: Option<&KeyboardInputEvent>,
        ) -> i32 {
            let (Some(field), Some(event)) = (field, event) else {
                return 0;
            };
            if !matches!(event.type_, KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN) {
                return 0;
            }
            match event.windows_key_code {
                0x0d => {
                    let input = field_text(field);
                    self.state.reset(field);
                    command(Command::Go(input));
                    1
                }
                0x1b if self.state.editing.get() => {
                    self.state.reset(field);
                    field.select_all(0);
                    1
                }
                _ => 0,
            }
        }

        fn on_after_user_action(&self, field: Option<&mut Textfield>) {
            if let Some(field) = field {
                let value = field_text(field);
                self.state.editing.set(value != *self.state.url.borrow());
            }
        }
    }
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

pub struct Controls {
    pub content: Panel,
    sidebar: Panel,
    productivity: Productivity,
    favorite: LabelButton,
    tab_rows: Vec<(Panel, LabelButton)>,
    tiles: Vec<LabelButton>,
    tile_panels: Vec<Panel>,
    navigation_gap: Panel,
    page_panel: Panel,
    settings: Panel,
    settings_button: LabelButton,
    theme_button: LabelButton,
    theme: Cell<Theme>,
    connection: LabelButton,
    rendered_tabs: RefCell<Option<TabPage>>,
    buttons: Vec<LabelButton>,

    slots: Vec<TabButton>,
    earlier: TabButton,
    later: TabButton,
    address: Textfield,
    address_state: Rc<AddressState>,
    active: Cell<Option<u64>>,
    back: LabelButton,
    forward: LabelButton,
    load: LabelButton,
    loading: Rc<Cell<bool>>,
    resource_summary: LabelButton,
    allow_sleep: LabelButton,
    sleep: LabelButton,
    protect: LabelButton,
    resource_actions: Cell<Option<ResourceActions>>,
    status: LabelButton,
}

#[derive(PartialEq, Eq)]
struct TabPage {
    active: u64,
    start: usize,
    total: usize,
    tabs: Vec<(u64, String)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ResourceActions {
    protected: bool,
    allowed: bool,
    confirmation: Option<bool>,
}

fn button(label: &str, action: ButtonAction) -> Option<LabelButton> {
    let mut delegate = Pressed::new(action);
    let button = label_button_create(Some(&mut delegate), Some(&CefString::from(label)))?;
    button.set_ink_drop_enabled(1);
    button.set_font_list(Some(&CefString::from(UI_FONT)));
    Some(button)
}

fn group(horizontal: bool, padding: i32) -> Option<(Panel, BoxLayout)> {
    let panel = panel_create(None)?;
    let layout = group_layout(&panel, horizontal, padding)?;
    Some((panel, layout))
}

fn group_layout(panel: &Panel, horizontal: bool, padding: i32) -> Option<BoxLayout> {
    panel.set_to_box_layout(Some(&BoxLayoutSettings {
        horizontal: i32::from(horizontal),
        inside_border_insets: Insets {
            top: padding,
            left: padding,
            bottom: padding,
            right: padding,
        },
        between_child_spacing: GAP,
        cross_axis_alignment: AxisAlignment::STRETCH,
        ..Default::default()
    }))
}

wrap_panel_delegate! {
    struct SidebarSize {}
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 272, height: 380 }
        }
    }
    impl PanelDelegate {}
}

wrap_panel_delegate! {
    struct NavigationGap {}
    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 111, height: 1 }
        }
    }
    impl PanelDelegate {}
}

fn add_button(panel: &Panel, button: &LabelButton) {
    panel.add_child_view(Some(&mut View::from(button)));
}

fn readout(name: &str) -> Option<LabelButton> {
    let field = button("", ButtonAction::Readout)?;
    field.set_focusable(0);
    field.set_enabled(0);
    field.set_font_list(Some(&CefString::from(UI_FONT)));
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
            cross_axis_alignment: AxisAlignment::STRETCH,
            ..Default::default()
        }))?;
        let (frame, frame_layout) = group(true, PADDING)?;
        let sidebar = panel_create(Some(&mut SidebarSize::new()))?;
        let sidebar_layout = group_layout(&sidebar, false, PADDING)?;
        let (body, layout) = group(false, 0)?;
        let content = panel_create(None)?;
        content.set_to_fill_layout()?;
        let (navigation, navigation_layout) = group(true, PADDING)?;
        let productivity = Productivity::install()?;
        let earlier = TabButton::new("‹ Précédents")?;
        let later = TabButton::new("Suivants ›")?;
        let new_tab = button("＋  Nouvel onglet", ButtonAction::Fixed(Action::New))?;
        new_tab.set_horizontal_alignment(HorizontalAlignment::LEFT);
        let (quick, quick_layout) = group(true, 0)?;
        let mut tiles = Vec::new();
        let mut tile_panels = Vec::new();
        for (glyph, name) in [
            ("✉", "Courrier"),
            ("▣", "Calendrier"),
            ("♫", "Musique"),
            ("▤", "Notes"),
        ] {
            let tile = button(glyph, ButtonAction::Readout)?;
            label(&tile, glyph, &format!("{name} · indisponible"));
            tile.set_tooltip_text(Some(&CefString::from(
                format!("{name} · indisponible").as_str(),
            )));
            tile.set_enabled(0);
            tile.set_font_list(Some(&CefString::from("Segoe UI Symbol, 19px")));
            tile.set_minimum_size(Some(&Size {
                width: 48,
                height: 48,
            }));
            let cell = panel_create(None)?;
            cell.set_to_fill_layout()?;
            cell.add_child_view(Some(&mut View::from(&tile)));
            let mut view = View::from(&cell);
            quick.add_child_view(Some(&mut view));
            quick_layout.set_flex_for_view(Some(&mut view), 1);
            tiles.push(tile);
            tile_panels.push(cell);
        }
        sidebar.add_child_view(Some(&mut View::from(&quick)));
        add_button(&sidebar, &new_tab);
        let mut slots = Vec::with_capacity(TABS_PER_PAGE);
        let mut tab_rows = Vec::with_capacity(TABS_PER_PAGE);
        for _ in 0..TABS_PER_PAGE {
            let slot = TabButton::new("")?;
            let (row, row_layout) = group(true, 0)?;
            slot.button
                .set_horizontal_alignment(HorizontalAlignment::LEFT);
            slot.button.set_minimum_size(Some(&Size {
                width: SIDEBAR_ITEM_WIDTH,
                height: TAB_HEIGHT,
            }));
            let close = button("×", ButtonAction::CloseTab(slot.target.clone()))?;
            label(&close, "×", "Fermer cet onglet");
            let mut view = View::from(&slot.button);
            row.add_child_view(Some(&mut view));
            row_layout.set_flex_for_view(Some(&mut view), 1);
            add_button(&row, &close);
            row.set_visible(0);
            sidebar.add_child_view(Some(&mut View::from(&row)));
            slots.push(slot);
            tab_rows.push((row, close));
        }
        let (tab_pages, _) = group(true, 0)?;
        add_button(&tab_pages, &earlier.button);
        add_button(&tab_pages, &later.button);
        sidebar.add_child_view(Some(&mut View::from(&tab_pages)));
        let filler = panel_create(None)?;
        let mut spacer = View::from(&filler);
        sidebar.add_child_view(Some(&mut spacer));
        sidebar_layout.set_flex_for_view(Some(&mut spacer), 1);
        sidebar.add_child_view(Some(&mut View::from(&productivity.footer)));

        let back = button("‹", ButtonAction::Fixed(Action::Back))?;
        let forward = button("›", ButtonAction::Fixed(Action::Forward))?;
        let loading = Rc::new(Cell::new(false));
        let load = button("↻", ButtonAction::Load(loading.clone()))?;
        let address_state = Rc::new(AddressState::default());
        let mut delegate = AddressDelegate::new(address_state.clone());
        let address = textfield_create(Some(&mut delegate))?;
        address.set_font_list(Some(&CefString::from(UI_FONT)));
        address.set_placeholder_text(Some(&CefString::from("Enter a web address")));
        address.set_accessible_name(Some(&CefString::from("Web address")));

        let compact = button("◫", ButtonAction::Fixed(Action::Compact))?;
        label(&compact, "◫", "Afficher ou masquer la barre latérale");
        add_button(&navigation, &compact);
        let navigation_gap = panel_create(Some(&mut NavigationGap::new()))?;
        navigation.add_child_view(Some(&mut View::from(&navigation_gap)));
        label(&back, "‹", "Page précédente");
        label(&forward, "›", "Page suivante");
        label(&load, "↻", "Actualiser");
        for button in [&back, &forward, &load] {
            add_button(&navigation, button);
        }
        let connection = readout("Address scheme")?;
        connection.set_minimum_size(Some(&Size {
            width: 48,
            height: TAB_HEIGHT,
        }));
        add_button(&navigation, &connection);
        let mut address_view = View::from(&address);
        navigation.add_child_view(Some(&mut address_view));
        navigation_layout.set_flex_for_view(Some(&mut address_view), 1);
        let favorite = button("☆", ButtonAction::Fixed(Action::Favorite))?;
        let search = button("⌕", ButtonAction::Fixed(Action::Palette))?;
        label(&search, "⌕", "Palette de commandes et recherche");
        let split = button("◧", ButtonAction::Readout)?;
        label(&split, "◧", "Vue scindée · indisponible");
        split.set_enabled(0);
        split.set_tooltip_text(Some(&CefString::from("Vue scindée · indisponible")));
        let settings_button = button("⋯", ButtonAction::Fixed(Action::Settings))?;
        label(&settings_button, "⋯", "Réglages");
        for button in [&favorite, &search, &split, &settings_button] {
            add_button(&navigation, button);
        }
        for button in [
            &compact,
            &back,
            &forward,
            &load,
            &favorite,
            &search,
            &split,
            &settings_button,
        ] {
            button.set_font_list(Some(&CefString::from("Segoe UI Symbol, 16px")));
            button.set_minimum_size(Some(&Size {
                width: 27,
                height: 29,
            }));
        }

        let (settings, _) = group(true, PADDING)?;
        let theme_button = button("", ButtonAction::Fixed(Action::ToggleTheme))?;
        add_button(&settings, &theme_button);
        let favorites = button("Favoris", ButtonAction::Fixed(Action::Favorites))?;
        let history = button("Historique", ButtonAction::Fixed(Action::History))?;
        add_button(&settings, &favorites);
        add_button(&settings, &history);

        let (resources, _) = group(false, PADDING)?;
        let resource_summary = readout("Browser resource usage")?;
        resources.add_child_view(Some(&mut View::from(&resource_summary)));
        let (actions, _) = group(true, 0)?;
        let protect = button("Protect tab", ButtonAction::Fixed(Action::Protect))?;
        let allow_sleep = button("Allow auto sleep", ButtonAction::Fixed(Action::AllowSleep))?;
        let sleep = button("Sleep tab", ButtonAction::Fixed(Action::Sleep))?;
        for button in [&protect, &allow_sleep, &sleep] {
            add_button(&actions, button);
        }
        resources.add_child_view(Some(&mut View::from(&actions)));
        let status = readout("État de la page")?;
        status.set_visible(0);
        let (settings_panel, _) = group(false, 0)?;
        settings_panel.add_child_view(Some(&mut View::from(&settings)));
        settings_panel.add_child_view(Some(&mut View::from(&resources)));
        settings_panel.set_visible(0);

        window.add_child_view(Some(&mut View::from(&navigation)));
        let mut frame_view = View::from(&frame);
        window.add_child_view(Some(&mut frame_view));
        root.set_flex_for_view(Some(&mut frame_view), 1);
        frame.add_child_view(Some(&mut View::from(&sidebar)));
        let mut body_view = View::from(&body);
        frame.add_child_view(Some(&mut body_view));
        frame_layout.set_flex_for_view(Some(&mut body_view), 1);
        for child in [&settings_panel, &productivity.palette, &content] {
            body.add_child_view(Some(&mut View::from(child)));
        }
        body.add_child_view(Some(&mut View::from(&status)));
        layout.set_flex_for_view(Some(&mut View::from(&content)), 1);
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

        let buttons = [
            &new_tab,
            &compact,
            &favorite,
            &search,
            &split,
            &favorites,
            &history,
            &earlier.button,
            &later.button,
            &back,
            &forward,
            &load,
            &settings_button,
            &theme_button,
            &protect,
            &allow_sleep,
            &sleep,
        ]
        .into_iter()
        .cloned()
        .collect();
        Some(Self {
            buttons,
            content,
            sidebar,
            settings: settings_panel,
            productivity,
            favorite,
            tab_rows,
            tiles,
            tile_panels,
            navigation_gap,
            page_panel: tab_pages,
            settings_button,
            theme_button,
            theme: Cell::new(Theme::Light),
            connection,
            rendered_tabs: RefCell::new(None),
            slots,
            earlier,
            later,
            address,
            address_state,
            active: Cell::new(None),
            back,
            forward,
            load,
            loading,
            resource_summary,
            allow_sleep,
            sleep,
            protect,
            resource_actions: Cell::new(None),
            status,
        })
    }

    pub fn apply_theme(&self, window: &Window, theme: Theme) {
        self.theme.set(theme);
        let colors = Palette::of(theme);
        colors.install(window);
        self.sidebar.set_background_color(colors.sidebar);
        self.address.set_background_color(colors.field);
        self.productivity.theme(&colors);
        for (_, button) in &self.tab_rows {
            colors.button(button);
        }
        for (index, tile) in self.tiles.iter().enumerate() {
            self.tile_panels[index].set_background_color(colors.field);
            tile.set_background_color(colors.field);
            tile.set_text_color(
                ButtonState::DISABLED,
                [0xff8ca9d4, 0xffd69a88, 0xffb598d2, 0xff83b8a8][index],
            );
        }
        for button in &self.buttons {
            colors.button(button);
        }
        for item in [&self.connection, &self.resource_summary, &self.status] {
            colors.button(item);
            item.set_text_color(ButtonState::DISABLED, colors.text);
        }
        for slot in &self.slots {
            colors.button(&slot.button);
        }

        self.rendered_tabs.borrow_mut().take();
        let name = match theme {
            Theme::Light => "Switch to dark theme",
            Theme::Dark => "Switch to light theme",
        };
        label(&self.theme_button, name, name);
    }

    pub fn toggle_settings(&self) {
        let opening = self.settings.is_visible() == 0;
        self.settings.set_visible(i32::from(opening));
        label(
            &self.settings_button,
            "⋯",
            if opening {
                "Fermer les réglages"
            } else {
                "Réglages"
            },
        );
        if opening {
            self.theme_button.request_focus();
        } else {
            self.settings_button.request_focus();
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
                "Unprotect tab",
                "Remove sleep protection from this tab",
            );
        } else {
            label(
                &self.protect,
                "Protect tab",
                "Protect this tab from sleeping",
            );
        }
        match (allowed, confirmation) {
            (_, Some(false)) => label(
                &self.allow_sleep,
                "Confirm auto sleep",
                "Confirm one automatic sleep for this page",
            ),
            (true, _) => label(
                &self.allow_sleep,
                "Revoke auto sleep",
                "Revoke automatic sleep permission for this page",
            ),
            (false, _) => label(
                &self.allow_sleep,
                "Allow auto sleep",
                "Allow one automatic sleep for this page",
            ),
        }
        if confirmation == Some(true) {
            label(
                &self.sleep,
                "Confirm sleep",
                "Confirm immediate sleep for this tab",
            );
        } else {
            label(&self.sleep, "Sleep tab", "Sleep this tab now");
        }
        self.allow_sleep.set_enabled(i32::from(!protected));
        self.sleep.set_enabled(i32::from(!protected));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &self,
        tabs: &[(u64, String)],
        active: u64,
        url: &str,
        status: &str,
        loading: bool,
        back: bool,
        forward: bool,
    ) {
        self.update_tabs(tabs, active);

        let changed_tab = self.active.replace(Some(active)) != Some(active);
        let changed_url = self.address_state.url.borrow().as_str() != url;
        if changed_url {
            url.clone_into(&mut self.address_state.url.borrow_mut());
        }
        let scheme = scheme_label(url, loading);
        if CefString::from(&self.connection.text()).to_string() != scheme {
            label(
                &self.connection,
                scheme,
                &format!("Address scheme: {scheme}"),
            );
        }
        if changed_tab || (changed_url && !self.address_state.editing.get()) {
            self.address_state.reset(&self.address);
        }
        if self.loading.replace(loading) != loading {
            let text = CefString::from(if loading { "×" } else { "↻" });
            self.load.set_text(Some(&text));
        }
        self.status.set_visible(i32::from(!status.is_empty()));
        self.back.set_enabled(i32::from(back));
        self.forward.set_enabled(i32::from(forward));
        if CefString::from(&self.status.text()).to_string() != status {
            self.status.set_text(Some(&CefString::from(status)));
        }
    }

    fn update_tabs(&self, tabs: &[(u64, String)], active: u64) {
        let current = tabs.iter().position(|(id, _)| *id == active).unwrap_or(0);
        let start = page_start(current, TABS_PER_PAGE);
        let visible = &tabs[start..tabs.len().min(start + TABS_PER_PAGE)];
        if self.rendered_tabs.borrow().as_ref().is_some_and(|page| {
            page.active == active
                && page.start == start
                && page.total == tabs.len()
                && page.tabs == visible
        }) {
            return;
        }
        self.rendered_tabs.replace(Some(TabPage {
            active,
            start,
            total: tabs.len(),
            tabs: visible.to_vec(),
        }));
        let colors = Palette::of(self.theme.get());

        for (offset, slot) in self.slots.iter().enumerate() {
            let tab = tabs.get(start + offset);
            slot.set_target(tab.map(|(id, _)| *id));
            let (row, close) = &self.tab_rows[offset];
            row.set_visible(i32::from(tab.is_some()));
            if let Some((id, title)) = tab {
                let title = title.trim();
                let title = if title.is_empty() { "New tab" } else { title };
                let selected = *id == active;
                let visible = title
                    .get(4..)
                    .filter(|_| title.starts_with("[L] "))
                    .unwrap_or(title);
                let prefix = if selected { "◈  " } else { "◇  " };
                close.set_background_color(if selected {
                    colors.selected
                } else {
                    colors.sidebar
                });
                slot.button.set_background_color(if selected {
                    colors.selected
                } else {
                    colors.sidebar
                });
                slot.button.set_tooltip_text(Some(&CefString::from(title)));
                let mut abbreviated = visible.chars().filter(|ch| !ch.is_control());
                let label: String = abbreviated.by_ref().take(29).collect();
                let suffix = if abbreviated.next().is_some() {
                    "…"
                } else {
                    ""
                };
                slot.button.set_text(Some(&CefString::from(
                    format!("{prefix}{label}{suffix}").as_str(),
                )));
                let spoken = match title.split_once(' ') {
                    Some(("[L]", title)) => format!("Live. {title}"),
                    Some(("[…]", title)) => format!("Loading. {title}"),
                    Some(("[!]", title)) => format!("Page error. {title}"),
                    Some(("[Z]", title)) => format!("Sleeping. {title}"),
                    Some(("[-]", title)) => format!("Unloaded. {title}"),
                    Some(("[•]", title)) => format!("Épinglé. {title}"),
                    Some(("[P]", title)) => format!("Protected. {title}"),
                    Some(("[A]", title)) => format!("May sleep. {title}"),
                    Some(("[?]", title)) => format!("Close pending. {title}"),
                    _ => title.to_owned(),
                };
                let accessible_title = if selected {
                    format!("Selected tab {}. {spoken}", start + offset + 1)
                } else {
                    format!("Tab {}. {spoken}", start + offset + 1)
                };
                slot.button
                    .set_accessible_name(Some(&CefString::from(accessible_title.as_str())));
            }
        }

        let earlier = start
            .checked_sub(TABS_PER_PAGE)
            .and_then(|index| tabs.get(index));
        let later = tabs.get(start + TABS_PER_PAGE);
        self.page_panel
            .set_visible(i32::from(earlier.is_some() || later.is_some()));
        self.earlier.set_target(earlier.map(|(id, _)| *id));
        self.later.set_target(later.map(|(id, _)| *id));
    }

    pub fn update_productivity(&self, session: &crate::core::Session) {
        self.sidebar.set_visible(i32::from(!session.compact));
        self.navigation_gap.set_visible(i32::from(!session.compact));
        let saved = session.favorite(&session.active().url);
        label(
            &self.favorite,
            if saved { "★" } else { "☆" },
            if saved {
                "Retirer des favoris"
            } else {
                "Ajouter aux favoris"
            },
        );
        self.productivity.update(session);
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
        self.address.request_focus();
        self.address.select_all(0);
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
    Shortcut::new(b'K' as i32, false, true, false, Action::Palette),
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
