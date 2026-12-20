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
use design::*;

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
        });
    }
}

#[derive(Clone)]
enum ButtonAction {
    Readout,
    Fixed(Action),
    Tab(Rc<Cell<Option<u64>>>),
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

    fn set_target(&self, target: Option<u64>) {
        self.target.set(target);
        self.button.set_enabled(i32::from(target.is_some()));
    }
}

pub struct Controls {
    pub content: Panel,
    sidebar: Panel,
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
    let layout = panel.set_to_box_layout(Some(&BoxLayoutSettings {
        horizontal: i32::from(horizontal),
        inside_border_horizontal_spacing: padding,
        inside_border_vertical_spacing: padding,
        between_child_spacing: GAP,
        cross_axis_alignment: AxisAlignment::STRETCH,
        ..Default::default()
    }))?;
    Some((panel, layout))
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
            horizontal: 1,
            cross_axis_alignment: AxisAlignment::STRETCH,
            ..Default::default()
        }))?;
        let (sidebar, _) = group(false, PADDING)?;
        let (body, layout) = group(false, 0)?;
        let content = panel_create(None)?;
        content.set_to_fill_layout()?;
        let (navigation, navigation_layout) = group(true, PADDING)?;
        let earlier = TabButton::new("Previous page")?;
        let later = TabButton::new("Next page")?;
        let new_tab = button("New tab", ButtonAction::Fixed(Action::New))?;
        let close_tab = button("Close tab", ButtonAction::Fixed(Action::Close))?;
        let (tab_actions, _) = group(true, 0)?;
        add_button(&tab_actions, &new_tab);
        add_button(&tab_actions, &close_tab);
        sidebar.add_child_view(Some(&mut View::from(&tab_actions)));
        let mut slots = Vec::with_capacity(TABS_PER_PAGE);
        for _ in 0..TABS_PER_PAGE {
            let slot = TabButton::new("")?;
            let size = Size {
                width: SIDEBAR_ITEM_WIDTH,
                height: TAB_HEIGHT,
            };
            slot.button.set_minimum_size(Some(&size));
            slot.button.set_maximum_size(Some(&size));
            slot.button
                .set_horizontal_alignment(HorizontalAlignment::LEFT);
            slot.button.set_visible(0);
            add_button(&sidebar, &slot.button);
            slots.push(slot);
        }
        let (tab_pages, _) = group(true, 0)?;
        add_button(&tab_pages, &earlier.button);
        add_button(&tab_pages, &later.button);
        sidebar.add_child_view(Some(&mut View::from(&tab_pages)));

        let back = button("Back", ButtonAction::Fixed(Action::Back))?;
        let forward = button("Forward", ButtonAction::Fixed(Action::Forward))?;
        let loading = Rc::new(Cell::new(false));
        let load = button("Reload", ButtonAction::Load(loading.clone()))?;
        let address_state = Rc::new(AddressState::default());
        let mut delegate = AddressDelegate::new(address_state.clone());
        let address = textfield_create(Some(&mut delegate))?;
        address.set_font_list(Some(&CefString::from(UI_FONT)));
        address.set_placeholder_text(Some(&CefString::from("Enter a web address")));
        address.set_accessible_name(Some(&CefString::from("Web address")));

        for button in [&back, &forward, &load] {
            add_button(&navigation, button);
        }
        let connection = readout("Address scheme")?;
        connection.set_minimum_size(Some(&Size {
            width: 70,
            height: TAB_HEIGHT,
        }));
        add_button(&navigation, &connection);
        let mut address_view = View::from(&address);
        navigation.add_child_view(Some(&mut address_view));
        navigation_layout.set_flex_for_view(Some(&mut address_view), 1);
        let settings_button = button("Settings", ButtonAction::Fixed(Action::Settings))?;
        add_button(&navigation, &settings_button);

        let (settings, _) = group(true, PADDING)?;
        let theme_button = button("", ButtonAction::Fixed(Action::ToggleTheme))?;
        add_button(&settings, &theme_button);
        settings.set_visible(0);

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
        let status = readout("Page status")?;
        resources.add_child_view(Some(&mut View::from(&status)));

        window.add_child_view(Some(&mut View::from(&sidebar)));
        let mut body_view = View::from(&body);
        window.add_child_view(Some(&mut body_view));
        root.set_flex_for_view(Some(&mut body_view), 1);
        for child in [&navigation, &settings, &content, &resources] {
            body.add_child_view(Some(&mut View::from(child)));
        }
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
            &close_tab,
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
            settings,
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
        let name = if opening {
            "Close settings"
        } else {
            "Settings"
        };
        label(&self.settings_button, name, name);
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
            let text = CefString::from(if loading { "Stop" } else { "Reload" });
            self.load.set_text(Some(&text));
        }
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
            slot.button.set_visible(i32::from(tab.is_some()));
            if let Some((id, title)) = tab {
                let title = title.trim();
                let title = if title.is_empty() { "New tab" } else { title };
                let selected = *id == active;
                let prefix = if selected { "● " } else { "  " };
                slot.button.set_background_color(if selected {
                    colors.selected
                } else {
                    colors.sidebar
                });
                slot.button.set_tooltip_text(Some(&CefString::from(title)));
                let mut abbreviated = title.chars().filter(|ch| !ch.is_control());
                let label: String = abbreviated.by_ref().take(24).collect();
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
        self.earlier.set_target(earlier.map(|(id, _)| *id));
        self.later.set_target(later.map(|(id, _)| *id));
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
