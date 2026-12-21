//! The address pill shows the site and the page title. Activating it swaps in
//! a native text field with the full URL until focus leaves the field.
use super::*;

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

wrap_textfield_delegate! {
    struct AddressDelegate {
        state: Rc<AddressState>,
    }

    impl ViewDelegate {
        fn on_blur(&self, _view: Option<&mut View>) {
            command(Command::AddressBlur);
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
                    command(Command::Go(field_text(field)));
                    1
                }
                0x1b if self.state.editing.get() => {
                    self.state.reset(field);
                    field.select_all(0);
                    1
                }
                0x1b => {
                    command(Command::FocusPage);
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

pub(super) struct Address {
    pub panel: Panel,
    width: Rc<Cell<i32>>,
    painted: Cell<i32>,
    chrome: Rc<RowChrome>,
    display: Panel,
    open: LabelButton,
    connection: LabelButton,
    site: LabelButton,
    title: LabelButton,
    field: Textfield,
    state: Rc<AddressState>,
    rendered: RefCell<Option<(String, String, String)>>,
}

impl Address {
    pub fn install() -> Option<Self> {
        let width = Rc::new(Cell::new(ADDRESS_WIDTH));
        let fill = Rc::default();
        let panel = filled(width.clone(), ADDRESS_HEIGHT, Rc::clone(&fill))?;
        panel.set_to_fill_layout()?;
        let chrome = RowChrome::new(&panel, fill)?;

        let (display, layout) = stack(true, edges(0, 12, 0, 12), 8, AxisAlignment::STRETCH)?;
        let connection = readout("Protocole de la page")?;
        let site = readout("Site")?;
        site.set_font_list(Some(&CefString::from(UI_FONT_MEDIUM)));
        let title = readout("Titre de la page")?;
        add_button(&display, &connection);
        add_button(&display, &site);
        let mut view = View::from(&title);
        display.add_child_view(Some(&mut view));
        layout.set_flex_for_view(Some(&mut view), 1);
        panel.add_child_view(Some(&mut View::from(&display)));

        let open = button_with_chrome(
            "",
            ButtonAction::Fixed(Action::Focus),
            Some((chrome.clone(), 1)),
        )?;
        add_button(&panel, &open);

        let state = Rc::new(AddressState::default());
        let field = textfield_create(Some(&mut AddressDelegate::new(state.clone())))?;
        field.set_font_list(Some(&CefString::from(UI_FONT)));
        field.set_placeholder_text(Some(&CefString::from("Rechercher ou saisir une adresse")));
        field.set_accessible_name(Some(&CefString::from("Adresse web")));
        field.set_visible(0);
        panel.add_child_view(Some(&mut View::from(&field)));
        Some(Self {
            panel,
            width,
            painted: Cell::new(0),
            chrome,
            display,
            open,
            connection,
            site,
            title,
            field,
            state,
            rendered: RefCell::default(),
        })
    }

    pub fn theme(&self, colors: &Palette) {
        self.field.set_background_color(colors.field);
        self.site.set_text_color(ButtonState::DISABLED, colors.text);
        self.title
            .set_text_color(ButtonState::DISABLED, colors.muted);
        self.painted.set(0);
        self.rendered.take();
    }

    pub fn fit(&self, width: i32, colors: &Palette) {
        if self.width.replace(width) != width {
            self.panel.invalidate_layout();
        }
        if self.painted.replace(width) == width {
            return;
        }
        let frame = art::Surface {
            width,
            height: ADDRESS_HEIGHT,
            radius: 8.0,
            fill: 0,
            edge: 0,
        }
        .frame(colors.ground);
        let shape = |fill| Shape {
            fill,
            frame: frame.clone(),
        };
        self.chrome.set_shapes(
            shape(colors.field),
            shape(colors.field_hover),
            shape(colors.field),
        );
    }

    pub fn update(&self, url: &str, title: &str, changed_tab: bool, colors: &Palette) {
        let changed_url = self.state.url.borrow().as_str() != url;
        if changed_url {
            url.clone_into(&mut self.state.url.borrow_mut());
        }
        if changed_tab || (changed_url && !self.state.editing.get()) {
            self.state.reset(&self.field);
        }
        let site = site(url);
        let site = if site.is_empty() {
            url.to_owned()
        } else {
            site
        };
        let key = (url.to_owned(), site, page_title(title));
        if self.rendered.borrow().as_ref() == Some(&key) {
            return;
        }
        let (_, site, title) = &key;
        let scheme = scheme_label(url);
        let icon = if scheme == "HTTPS" {
            Icon::Lock
        } else {
            Icon::Globe
        };
        let image = art::leading(13, 0.0, 13.0, 0, Glyph::Icon(icon), 13.0, colors.muted);
        self.connection
            .set_image(ButtonState::DISABLED, image.clone().as_mut());
        self.connection
            .set_image(ButtonState::NORMAL, image.clone().as_mut());
        self.site.set_text(Some(&CefString::from(site.as_str())));
        self.title.set_text(Some(&CefString::from(title.as_str())));
        let name = format!("Modifier l’adresse. {site}. Protocole : {scheme}");
        self.open
            .set_accessible_name(Some(&CefString::from(name.as_str())));
        self.open.set_tooltip_text(Some(&CefString::from(url)));
        self.display.invalidate_layout();
        self.rendered.replace(Some(key));
    }

    pub fn edit(&self) {
        self.field.set_visible(1);
        self.display.set_visible(0);
        self.open.set_visible(0);
        self.chrome.hide(true);
        self.field.request_focus();
        self.field.select_all(0);
    }

    pub fn finish(&self) {
        self.state.reset(&self.field);
        self.display.set_visible(1);
        self.open.set_visible(1);
        self.field.set_visible(0);
        self.chrome.hide(false);
    }

    /// A blur can be stale, or only mean that another window is in front. The
    /// draft stays in both cases.
    pub fn blurred(&self, window: &Window) {
        if self.field.is_visible() != 0 && self.field.has_focus() == 0 && window.is_active() != 0 {
            self.finish();
        }
    }
}
