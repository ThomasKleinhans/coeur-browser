//! Native views for a scene. Showing the next scene changes only the views
//! whose item changed, so focus and typed text survive.
use super::scene::{Align, Area, Art, Entry, Font, Item, Measure, Press};
use super::scroll::Scroller;
use super::*;
use crate::vault::Secret;
use std::collections::HashMap;

wrap_button_delegate! {
    struct Pushed { command: Rc<RefCell<Command>> }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(0); }
        }
        fn on_focus(&self, _view: Option<&mut View>) { command(Command::Focused); }
    }
    impl ButtonDelegate {
        fn on_button_pressed(&self, _button: Option<&mut Button>) {
            command(self.command.borrow().clone());
        }
    }
}

wrap_textfield_delegate! {
    struct Typing { field: crate::core::Field, fill: Rc<Cell<u32>> }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(self.fill.get()); }
        }
    }
    impl TextfieldDelegate {
        fn on_keyboard_event(
            &self, _field: Option<&mut Textfield>, event: Option<&KeyboardInputEvent>,
        ) -> i32 {
            let Some(event) = event else { return 0 };
            if !matches!(event.type_, KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN) {
                return 0;
            }
            command(match event.windows_key_code {
                0x0d => Command::Enter(self.field, event.modifiers & 2 != 0),
                0x1b => Command::Key(Key::Escape),
                0x26 => Command::Key(Key::Up),
                0x28 => Command::Key(Key::Down),
                _ => return 0,
            });
            1
        }
        fn on_after_user_action(&self, field: Option<&mut Textfield>) {
            // A secret stays in its field until it is used.
            if let Some(field) = field && !self.field.secret() {
                command(Command::Typed(self.field, field_text(field)));
            }
        }
    }
}

wrap_panel_delegate! {
    struct Canvas {
        size: Rc<Cell<(i32, i32)>>,
        fill: Rc<Cell<u32>>,
        places: Places,
    }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(self.fill.get()); }
        }
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            let (width, height) = self.size.get();
            Size { width, height }
        }
        fn on_layout_changed(&self, view: Option<&mut View>, _bounds: Option<&Rect>) {
            if let Some(panel) = view.and_then(|view| view.as_panel()) {
                spread(&panel, &self.places.borrow());
            }
        }
    }
    impl PanelDelegate {}
}

/// Bounds of the children of a panel, in order.
pub(super) type Places = Rc<RefCell<Vec<Rect>>>;

/// The toolkit has no free layout: a panel stretches its children over itself.
/// This runs right after, before anything is drawn.
pub(super) fn spread(panel: &Panel, places: &[Rect]) {
    for (index, place) in places.iter().enumerate() {
        if let Some(view) = panel.child_view_at(index as i32) {
            view.set_bounds(Some(place));
        }
    }
}

enum Node {
    Fill(Panel, Rc<Cell<u32>>),
    Label(LabelButton),
    Press(LabelButton, Rc<RefCell<Command>>),
    Entry(Textfield, Rc<Cell<u32>>),
    Scroll(Scroller, Box<Surface>),
}

impl Node {
    fn view(&self) -> View {
        match self {
            Self::Fill(panel, _) => View::from(panel),
            Self::Label(label) => View::from(label),
            Self::Press(button, _) => View::from(button),
            Self::Entry(field, _) => View::from(field),
            Self::Scroll(scroll, _) => View::from(&scroll.panel),
        }
    }
}

type Drawings = HashMap<String, Option<Image>>;

pub(super) struct Surface {
    pub panel: Panel,
    size: Rc<Cell<(i32, i32)>>,
    fill: Rc<Cell<u32>>,
    places: Places,
    shown: Vec<(Item, Node)>,
    drawings: Drawings,
}

fn rect(area: Area) -> Rect {
    Rect {
        x: area.x,
        y: area.y,
        width: area.w,
        height: area.h,
    }
}

impl Surface {
    pub fn new(fill: u32) -> Option<Self> {
        let size = Rc::new(Cell::new((1, 1)));
        let fill = Rc::new(Cell::new(fill));
        let places = Places::default();
        let panel = panel_create(Some(&mut Canvas::new(
            size.clone(),
            fill.clone(),
            places.clone(),
        )))?;
        panel.set_background_color(fill.get());
        Some(Self {
            panel,
            size,
            fill,
            places,
            shown: Vec::new(),
            drawings: Drawings::default(),
        })
    }

    /// Draws the new items. Images drawn for the previous ones are reused.
    pub fn show(&mut self, size: (i32, i32), fill: u32, items: Vec<Item>) {
        if self.fill.replace(fill) != fill {
            self.panel.set_background_color(fill);
        }
        if self.size.replace(size) != size {
            self.panel.invalidate_layout();
        }
        self.places
            .replace(items.iter().map(|item| rect(item.area())).collect());
        while self.shown.len() > items.len() {
            if let Some((_, node)) = self.shown.pop() {
                self.panel.remove_child_view(Some(&mut node.view()));
            }
        }
        for (index, item) in items.into_iter().enumerate() {
            if self.shown.get(index).is_some_and(|(old, _)| *old == item) {
                continue;
            }
            if index < self.shown.len() {
                if self.patch(index, &item) {
                    self.shown[index].0 = item;
                    continue;
                }
                let view = self.shown[index].1.view();
                self.panel.remove_child_view(Some(&mut view.clone()));
            }
            // A view that cannot be created leaves an empty place.
            let node = self
                .create(&item)
                .or_else(|| Some(Node::Fill(panel_create(None)?, Rc::default())));
            let Some(node) = node else { return };
            let mut view = node.view();
            self.panel.add_child_view_at(Some(&mut view), index as i32);
            view.set_bounds(Some(&rect(item.area())));
            if let Item::Entry(_, entry) = &item
                && entry.select
                && let Node::Entry(field, _) = &node
            {
                field.request_focus();
                field.select_all(0);
            }
            self.settle(&item, &node);
            if index < self.shown.len() {
                self.shown[index] = (item, node);
            } else {
                self.shown.push((item, node));
            }
        }
    }

    /// Scrolls the wanted part into view once the views have their size.
    fn settle(&self, item: &Item, node: &Node) {
        if let (
            Item::Scroll {
                area, show, height, ..
            },
            Node::Scroll(scroll, _),
        ) = (item, node)
        {
            scroll.fit(area.w, area.h, *height);
            if let Some((top, bottom)) = *show {
                scroll.reveal(top, bottom);
            }
        }
    }

    fn patch(&mut self, index: usize, item: &Item) -> bool {
        let (old, node) = &mut self.shown[index];
        let moved = old.area() != item.area();
        match (&*old, item, &mut *node) {
            (Item::Fill(..), Item::Fill(_, color), Node::Fill(panel, fill)) => {
                fill.set(*color);
                panel.set_background_color(*color);
            }
            (Item::Text(..), Item::Text(area, text, font, color, align), Node::Label(label)) => {
                write(label, *area, text, *font, *color, *align);
            }
            (Item::Art(_, before), Item::Art(area, art), Node::Label(label)) => {
                if before != art || moved {
                    let image = draw(&mut self.drawings, *area, art);
                    bare(label, area.w, area.h);
                    label.set_image(ButtonState::DISABLED, image.clone().as_mut());
                }
            }
            (Item::Press(..), Item::Press(area, press), Node::Press(button, command)) => {
                command.replace(press.command.clone());
                dress(&mut self.drawings, button, *area, press);
            }
            (Item::Entry(_, before), Item::Entry(_, entry), Node::Entry(field, fill))
                if before.field == entry.field =>
            {
                fill.set(entry.fill);
                field.set_background_color(entry.fill);
                if before.hint != entry.hint {
                    label(field, &entry.hint);
                }
                if before.hidden != entry.hidden {
                    field.set_password_input(i32::from(entry.hidden));
                }
                if before.fresh != entry.fresh {
                    refill(field, &entry.text);
                }
                if entry.select && !before.select {
                    field.request_focus();
                }
            }
            (
                Item::Scroll { .. },
                Item::Scroll {
                    area,
                    height,
                    items,
                    look,
                    ..
                },
                Node::Scroll(scroll, inner),
            ) => {
                inner.show((area.w, *height), look.ground, items.clone());
                scroll.theme(look);
            }
            _ => return false,
        }
        if moved {
            node.view().set_bounds(Some(&rect(item.area())));
        }
        let (_, node) = &self.shown[index];
        self.settle(item, node);
        true
    }

    fn create(&mut self, item: &Item) -> Option<Node> {
        Some(match item {
            Item::Fill(_, color) => {
                let fill = Rc::new(Cell::new(*color));
                let panel = filled(Rc::default(), 0, fill.clone())?;
                panel.set_background_color(*color);
                Node::Fill(panel, fill)
            }
            Item::Text(area, text, font, color, align) => {
                let label = image_surface()?;
                write(&label, *area, text, *font, *color, *align);
                Node::Label(label)
            }
            Item::Art(area, art) => {
                let label = image_surface()?;
                bare(&label, area.w, area.h);
                let image = draw(&mut self.drawings, *area, art);
                label.set_image(ButtonState::DISABLED, image.clone().as_mut());
                Node::Label(label)
            }
            Item::Press(area, press) => {
                let command = Rc::new(RefCell::new(press.command.clone()));
                let mut delegate = Pushed::new(command.clone());
                let button = label_button_create(Some(&mut delegate), None)?;
                dress(&mut self.drawings, &button, *area, press);
                Node::Press(button, command)
            }
            Item::Entry(_, entry) => {
                let fill = Rc::new(Cell::new(entry.fill));
                Node::Entry(text_entry(entry, &fill)?, fill)
            }
            Item::Scroll {
                area,
                height,
                items,
                look,
                ..
            } => {
                let mut inner = Surface::new(look.ground)?;
                inner.show((area.w, *height), look.ground, items.clone());
                let scroll = Scroller::new(&inner.panel)?;
                scroll.theme(look);
                Node::Scroll(scroll, Box::new(inner))
            }
        })
    }

    /// Text of a field, which is left empty if it `takes` it.
    pub fn read(&self, wanted: crate::core::Field, takes: bool) -> Option<Secret> {
        self.shown
            .iter()
            .find_map(|(item, node)| match (item, node) {
                (Item::Entry(_, entry), Node::Entry(field, _)) if entry.field == wanted => {
                    let text = Secret::new(field_text(field));
                    if takes {
                        refill(field, "");
                    }
                    Some(text)
                }
                (_, Node::Scroll(_, inner)) => inner.read(wanted, takes),
                _ => None,
            })
    }

    /// Types in a field, for the integration build.
    #[cfg(feature = "tab-smoke")]
    pub fn write(&self, wanted: crate::core::Field, text: &str) {
        for (item, node) in &self.shown {
            match (item, node) {
                (Item::Entry(_, entry), Node::Entry(field, _)) if entry.field == wanted => {
                    refill(field, text);
                }
                (_, Node::Scroll(_, inner)) => inner.write(wanted, text),
                _ => {}
            }
        }
    }

    /// The button that sends `wanted`, to place a list under it.
    pub fn button_for(&self, wanted: &Command) -> Option<LabelButton> {
        self.shown.iter().find_map(|(_, node)| match node {
            Node::Press(button, command) if *command.borrow() == *wanted => Some(button.clone()),
            Node::Scroll(_, inner) => inner.button_for(wanted),
            _ => None,
        })
    }

    fn stops(&self, stops: &mut Vec<View>) {
        for (_, node) in &self.shown {
            match node {
                Node::Press(..) | Node::Entry(..) => stops.push(node.view()),
                Node::Scroll(_, inner) => inner.stops(stops),
                _ => {}
            }
        }
    }

    /// Visits the lists that scroll, until one answers true.
    pub fn scrollers(&self, each: &mut dyn FnMut(&Scroller) -> bool) -> bool {
        self.shown.iter().any(|(_, node)| match node {
            Node::Scroll(scroll, _) => each(scroll),
            _ => false,
        })
    }

    /// Focuses the button that sends `wanted`, or else the first control.
    pub fn focus(&self, wanted: Option<&Command>) {
        match wanted.and_then(|wanted| self.button_for(wanted)) {
            Some(button) => button.request_focus(),
            None => {
                let mut stops = Vec::new();
                self.stops(&mut stops);
                // A field to type in comes before the buttons around it.
                let field = stops.iter().find(|view| view.as_textfield().is_some());
                if let Some(first) = field.or(stops.first()) {
                    first.request_focus();
                }
            }
        }
    }

    pub fn has_focus(&self) -> bool {
        let mut stops = Vec::new();
        self.stops(&mut stops);
        stops.iter().any(|view| view.has_focus() != 0)
    }

    /// Takes the keyboard from the page, without choosing a button.
    pub fn take_focus(&self) {
        let mut stops = Vec::new();
        self.stops(&mut stops);
        if stops.iter().all(|view| view.has_focus() == 0) {
            // A field to type in comes first.
            match stops.iter().find(|view| view.as_textfield().is_some()) {
                Some(field) => field.request_focus(),
                None => {
                    self.panel.set_focusable(1);
                    self.panel.request_focus();
                }
            }
        }
    }

    /// Moves focus to the next button or field, and starts at the first one.
    pub fn step_focus(&self, step: isize) {
        let mut stops = Vec::new();
        self.stops(&mut stops);
        if stops.is_empty() {
            return;
        }
        let next = match stops.iter().position(|view| view.has_focus() != 0) {
            Some(index) => (index as isize + step).rem_euclid(stops.len() as isize) as usize,
            None if step < 0 => stops.len() - 1,
            None => 0,
        };
        stops[next].request_focus();
    }
}

fn text_entry(entry: &Entry, fill: &Rc<Cell<u32>>) -> Option<Textfield> {
    let field = textfield_create(Some(&mut Typing::new(entry.field, fill.clone())))?;
    let font = if entry.large {
        "Segoe UI Variable Text, Segoe UI, 15px"
    } else {
        UI_FONT
    };
    field.set_font_list(Some(&CefString::from(font)));
    label(&field, &entry.hint);
    field.set_background_color(entry.fill);
    if entry.hidden {
        field.set_password_input(1);
    }
    field.set_text(Some(&CefString::from(entry.text.as_str())));
    Some(field)
}

/// What an empty field shows, and what a screen reader says.
fn label(field: &Textfield, hint: &str) {
    field.set_placeholder_text(Some(&CefString::from(hint)));
    field.set_accessible_name(Some(&CefString::from(hint)));
}

/// Undo must not bring back what the field held.
fn refill(field: &Textfield, text: &str) {
    field.set_text(Some(&CefString::from(text)));
    field.clear_edit_history();
}

fn write(label: &LabelButton, area: Area, text: &str, font: Font, color: u32, align: Align) {
    bare(label, area.w, area.h);
    label.set_font_list(Some(&CefString::from(font.description())));
    label.set_horizontal_alignment(match align {
        Align::Left => HorizontalAlignment::LEFT,
        Align::Center => HorizontalAlignment::CENTER,
        Align::Right => HorizontalAlignment::RIGHT,
    });
    label.set_text_color(ButtonState::DISABLED, color);
    label.set_text(Some(&CefString::from(text)));
}

fn dress(drawings: &mut Drawings, button: &LabelButton, area: Area, press: &Press) {
    bare(button, area.w, area.h);
    let mut state = |state, tint: u32| {
        let key = format!(
            "{tint} {} {:?} {}x{}",
            press.radius, press.ground, area.w, area.h
        );
        let image = drawings.entry(key).or_insert_with(|| {
            (tint >> 24 != 0 || press.ground.is_some())
                .then(|| art::tint((area.w, area.h), press.radius, tint, press.ground))
                .flatten()
        });
        button.set_image(state, image.as_mut());
    };
    state(ButtonState::NORMAL, press.rest);
    state(ButtonState::HOVERED, press.hover);
    state(ButtonState::PRESSED, press.hover);
    button.set_accessible_name(Some(&CefString::from(press.name.as_str())));
    button.set_tooltip_text(Some(&CefString::from(press.tip.as_str())));
}

fn draw(drawings: &mut Drawings, area: Area, art: &Art) -> Option<Image> {
    let size = (area.w, area.h);
    let plain = |fill| art::Surface {
        width: size.0,
        height: size.1,
        radius: 5.0,
        fill,
        edge: 0,
    };
    drawings
        .entry(format!("{art:?} {size:?}"))
        .or_insert_with(|| match art {
            Art::Icon(icon, size, color) => plain(0).with(Glyph::Icon(*icon), *size, *color),
            Art::Badge(letter, color) => {
                let letter = text_mask::letter(letter, 11)?;
                plain(*color).with(Glyph::Letter(&letter), letter.size(), 0xffffffff)
            }
            Art::Site(icon, side, ground) => art::site(icon, size, *side as f32, 0xff, *ground),
            Art::Letter(letter, size, color) => {
                let letter = text_mask::letter(letter, *size)?;
                plain(0).with(Glyph::Letter(&letter), letter.size(), *color)
            }
            Art::Discs(discs) => art::discs(size, discs),
            Art::Corner {
                right,
                bottom,
                fill,
                edge,
            } => art::popup_corner(size.0, *right, *bottom, *fill, *edge),
            Art::Cut(radius, ground) => art::tint(size, *radius, 0, Some(*ground)),
            Art::Blocks(blocks) => art::blocks(size, blocks),
            Art::Logo(dark) => art::logo(*dark),
        })
        .clone()
}

/// Measures with hidden native labels, so the result matches what is drawn.
pub(super) struct Ruler {
    labels: Vec<LabelButton>,
    known: RefCell<HashMap<(Font, String), i32>>,
}

impl Ruler {
    pub fn install() -> Option<Self> {
        let labels = Font::ALL
            .into_iter()
            .map(|font| {
                let label = image_surface()?;
                label.set_font_list(Some(&CefString::from(font.description())));
                Some(label)
            })
            .collect::<Option<_>>()?;
        Some(Self {
            labels,
            known: RefCell::default(),
        })
    }

    pub fn measure(&self, font: Font, text: &str) -> i32 {
        let mut known = self.known.borrow_mut();
        // Page titles change all the time. Starting again keeps this small.
        if known.len() > 1000 {
            known.clear();
        }
        *known.entry((font, text.to_owned())).or_insert_with(|| {
            self.labels.get(font as usize).map_or(0, |label| {
                label.set_text(Some(&CefString::from(text)));
                label.preferred_size().width
            })
        })
    }
}

/// Runs `build` with the native text measure.
pub(super) fn with_ruler<T>(ruler: &Ruler, build: impl FnOnce(Measure) -> T) -> T {
    build(&|font, text| ruler.measure(font, text))
}
