//! Vertical tab rows in a list that scrolls. Only the rows on screen have
//! views, which move to other tabs as the list scrolls.
use super::scroll::{MARK_ROOM, Scroller};
use super::*;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabState {
    Ready,
    Loading,
    Failed,
    Closing,
    Asleep,
    NotLoaded,
}

/// One tab as shown in the sidebar.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TabItem {
    pub id: u64,
    pub title: String,
    pub site: String,
    /// None shows the first letter of the site.
    pub icon: Option<Favicon>,
    pub state: TabState,
    pub pinned: bool,
    pub private: bool,
    pub awake: bool,
}

/// A solid color and the image that rounds it. The toolkit draws images above
/// the text of sibling views, so a background image would hide the label.
#[derive(Clone, Default)]
pub(super) struct Shape {
    pub fill: u32,
    pub frame: Option<Image>,
}

#[derive(Default)]
struct Shapes {
    idle: Shape,
    hover: Shape,
    selected: Shape,
}

/// Background shared by the buttons of one row. Each button reports its own
/// pointer state under a distinct bit.
pub(super) struct RowChrome {
    host: Panel,
    fill: Rc<Cell<u32>>,
    frame: LabelButton,
    close: RefCell<Option<LabelButton>>,
    selected: Cell<bool>,
    pointer: Cell<u8>,
    shapes: RefCell<Shapes>,
}

wrap_task! {
    struct Refresh { chrome: Rc<RowChrome> }
    impl Task {
        fn execute(&self) { self.chrome.refresh(); }
    }
}

impl RowChrome {
    /// Call before adding other children, which must receive the events.
    pub fn new(host: &Panel, fill: Rc<Cell<u32>>) -> Option<Rc<Self>> {
        let frame = image_surface()?;
        add_button(host, &frame);
        Some(Rc::new(Self {
            host: host.clone(),
            fill,
            frame,
            close: RefCell::new(None),
            selected: Cell::new(false),
            pointer: Cell::new(0),
            shapes: RefCell::default(),
        }))
    }

    pub fn refresh(&self) {
        let shapes = self.shapes.borrow();
        let shape = if self.selected.get() {
            &shapes.selected
        } else if self.pointer.get() != 0 {
            &shapes.hover
        } else {
            &shapes.idle
        };
        self.fill.set(shape.fill);
        self.host.set_background_color(shape.fill);
        self.frame
            .set_image(ButtonState::DISABLED, shape.frame.clone().as_mut());
        if let Some(close) = self.close.borrow().as_ref() {
            let shown = i32::from(self.selected.get() || self.pointer.get() != 0);
            if close.is_visible() != shown {
                close.set_visible(shown);
            }
        }
    }

    pub fn set_shapes(&self, idle: Shape, hover: Shape, selected: Shape) {
        self.shapes.replace(Shapes {
            idle,
            hover,
            selected,
        });
        self.refresh();
    }

    // Leaving the title for the close button reports two changes in a row.
    // Refreshing after both keeps the close button in place.
    pub fn pointed(self: &Rc<Self>, role: u8, inside: bool) {
        let previous = self.pointer.get();
        let next = if inside {
            previous | role
        } else {
            previous & !role
        };
        if self.pointer.replace(next) != next {
            post_task(ThreadId::UI, Some(&mut Refresh::new(self.clone())));
        }
    }

    fn select(&self, active: bool) {
        self.selected.set(active);
        self.refresh();
    }
}

/// A full-width sidebar row: background, main button, pin and close.
struct Row {
    panel: Panel,
    main: LabelButton,
    pin: LabelButton,
    chrome: Rc<RowChrome>,
    target: Target,
    close: Target,
    shown: RefCell<Option<(TabItem, bool)>>,
}

/// Side of a row's leading image. The toolkit adds the space before the label.
const LEADING: i32 = 18;
const PRIVATE_BADGE: u32 = 0xff55525f;
/// Distance between two rows.
const PITCH: i32 = ROW_HEIGHT + ROW_GAP;

impl Row {
    fn new(width: &Rc<Cell<i32>>, closes: bool) -> Option<Self> {
        let (target, close) = (Target::default(), Target::default());
        let fill = Rc::default();
        let panel = filled(width.clone(), ROW_HEIGHT, Rc::clone(&fill))?;
        panel.set_to_fill_layout()?;
        let chrome = RowChrome::new(&panel, fill)?;
        if closes {
            let button = button_with_chrome("", close.clone(), Some((chrome.clone(), 2)))?;
            bare(&button, 28, 28);
            label(&button, "", "Close this tab");
            button.set_tooltip_text(Some(&CefString::from("Close tab (Ctrl+W)")));
            button.set_visible(0);
            chrome.close.replace(Some(button));
        }
        let (line, layout) = stack(true, edges(0, 4, 0, 0), 0, AxisAlignment::CENTER)?;
        let main = button_with_chrome("", target.clone(), Some((chrome.clone(), 1)))?;
        main.set_ink_drop_enabled(0);
        main.set_insets(Some(&edges(0, 0, 0, 10)));
        main.set_horizontal_alignment(HorizontalAlignment::LEFT);
        main.set_font_list(Some(&CefString::from(UI_FONT_MEDIUM)));
        main.set_minimum_size(Some(&Size {
            width: 60,
            height: ROW_HEIGHT,
        }));
        let mut view = View::from(&main);
        line.add_child_view(Some(&mut view));
        layout.set_flex_for_view(Some(&mut view), 1);
        let pin = image_surface()?;
        bare(&pin, 24, ROW_HEIGHT);
        pin.set_visible(0);
        add_button(&line, &pin);
        if let Some(close) = chrome.close.borrow().as_ref() {
            add_button(&line, close);
        }
        panel.add_child_view(Some(&mut View::from(&line)));
        Some(Self {
            panel,
            main,
            pin,
            chrome,
            target,
            close,
            shown: RefCell::new(None),
        })
    }

    fn theme(&self, colors: &Palette, shapes: &[Shape; 2]) {
        self.chrome
            .set_shapes(Shape::default(), shapes[0].clone(), shapes[1].clone());
        if let Some(close) = self.chrome.close.borrow().as_ref() {
            set_icon(
                close,
                Icon::Close,
                13.0,
                (28, 28),
                7.0,
                colors,
                colors.muted,
            );
        }
        self.shown.take();
    }

    fn show(&self, tab: &TabItem, selected: bool, colors: &Palette) {
        let shown = Some((tab.clone(), selected));
        if *self.shown.borrow() == shown {
            return;
        }
        self.target.replace(Some(Command::Select(tab.id)));
        self.close.replace(Some(Command::CloseTab(tab.id)));
        // A page that is not in memory has a quieter badge and title.
        let faded = matches!(tab.state, TabState::Asleep | TabState::NotLoaded) && !selected;
        let fade = |color: u32| {
            if faded {
                (color & 0x00ffffff) | 0x9e000000
            } else {
                color
            }
        };
        let badge = |fill, glyph: Glyph, size| {
            art::leading(LEADING, 0.0, 18.0, fade(fill), glyph, size, 0xffffffff)
        };
        let letter = match tab.state {
            TabState::Loading => "…".to_owned(),
            TabState::Failed => "!".to_owned(),
            _ => initial(&tab.site),
        };
        let icon = tab
            .icon
            .as_ref()
            .filter(|_| !matches!(tab.state, TabState::Loading | TabState::Failed))
            .and_then(|icon| {
                let ground = if selected {
                    blend(colors.ground, colors.selected)
                } else {
                    colors.ground
                };
                let size = (LEADING, LEADING);
                art::site(icon, size, LEADING as f32, fade(0xffffffff) >> 24, ground)
            });
        let image = if tab.private && tab.state != TabState::Loading {
            badge(PRIVATE_BADGE, Glyph::Icon(Icon::Private), 14.0)
        } else if icon.is_some() {
            icon
        } else {
            text_mask::letter(&letter, 11).and_then(|letter| {
                badge(site_color(&tab.site), Glyph::Letter(&letter), letter.size())
            })
        };
        self.main
            .set_image(ButtonState::NORMAL, image.clone().as_mut());
        set_text(&self.main, if faded { colors.muted } else { colors.text });
        self.pin.set_visible(i32::from(tab.pinned));
        if tab.pinned {
            let image = art::Surface {
                width: 24,
                height: ROW_HEIGHT,
                ..Default::default()
            }
            .with(Glyph::Icon(Icon::Pin), 13.0, colors.muted);
            self.pin
                .set_image(ButtonState::DISABLED, image.clone().as_mut());
        }
        let mut states = Vec::new();
        match tab.state {
            TabState::Ready => {}
            TabState::Loading => states.push("Loading"),
            TabState::Failed => states.push("Not shown"),
            TabState::Closing => states.push("Closing"),
            TabState::Asleep => states.push("Asleep"),
            TabState::NotLoaded => states.push("Not loaded"),
        }
        for (on, name) in [
            (tab.private, "Private"),
            (tab.pinned, "Pinned"),
            (tab.awake, "Kept awake"),
        ] {
            if on {
                states.push(name);
            }
        }
        let states = states.join(", ");
        let mut name = tab.title.clone();
        if selected {
            name.push_str(", selected");
        }
        let mut hint = tab.title.clone();
        if !tab.site.is_empty() {
            hint = format!("{hint}\n{}", tab.site);
        }
        if !states.is_empty() {
            name = format!("{name}. {states}");
            hint = format!("{hint}\n{states}");
        }
        label(&self.main, &tab.title, &name);
        if let Some(close) = self.chrome.close.borrow().as_ref() {
            label(close, "", &format!("Close {}", tab.title));
        }
        self.main
            .set_tooltip_text(Some(&CefString::from(hint.as_str())));
        self.chrome.select(selected);
        self.shown.replace(shown);
    }
}

impl Drop for Row {
    // The close button's delegate also owns the chrome.
    fn drop(&mut self) {
        self.chrome.close.take();
    }
}

wrap_panel_delegate! {
    struct List { places: surface::Places, fill: Rc<Cell<u32>> }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(self.fill.get()); }
        }
        fn on_layout_changed(&self, view: Option<&mut View>, _bounds: Option<&Rect>) {
            if let Some(panel) = view.and_then(|view| view.as_panel()) {
                surface::spread(&panel, &self.places.borrow());
            }
        }
    }
    impl PanelDelegate {}
}

pub(super) struct Tabs {
    pub panel: Panel,
    new_tab: Row,
    pub scroll: Scroller,
    list: Panel,
    places: surface::Places,
    fill: Rc<Cell<u32>>,
    row_width: Rc<Cell<i32>>,
    /// In the order of the list, starting at `first`.
    rows: RefCell<VecDeque<Row>>,
    first: Cell<usize>,
    tabs: RefCell<Vec<TabItem>>,
    active: Cell<Option<u64>>,
    colors: Cell<Option<Palette>>,
    shapes: RefCell<[Shape; 2]>,
    revealed: Cell<Option<(u64, usize)>>,
}

impl Tabs {
    pub fn install() -> Option<Self> {
        let (panel, layout) = stack(false, edges(0, 0, 0, 0), 0, AxisAlignment::STRETCH)?;
        let new_tab = Row::new(&Rc::new(Cell::new(ROW_WIDTH)), false)?;
        label(&new_tab.main, "New tab", "New tab");
        new_tab
            .main
            .set_tooltip_text(Some(&CefString::from("New tab (Ctrl+T)")));
        new_tab.target.replace(Some(Command::New));
        add_panel(&panel, &new_tab.panel);
        let places = surface::Places::default();
        let fill = Rc::<Cell<u32>>::default();
        let list = panel_create(Some(&mut List::new(places.clone(), fill.clone())))?;
        let scroll = Scroller::new(&list)?;
        let mut view = View::from(&scroll.panel);
        panel.add_child_view(Some(&mut view));
        layout.set_flex_for_view(Some(&mut view), 1);
        Some(Self {
            panel,
            new_tab,
            scroll,
            list,
            places,
            fill,
            row_width: Rc::new(Cell::new(ROW_WIDTH)),
            rows: RefCell::default(),
            first: Cell::default(),
            tabs: RefCell::default(),
            active: Cell::default(),
            colors: Cell::default(),
            shapes: RefCell::default(),
            revealed: Cell::new(None),
        })
    }

    fn shapes(&self, width: i32, colors: &Palette) -> [Shape; 2] {
        let shape = |fill, edge| Shape {
            fill: blend(colors.ground, fill),
            frame: art::Surface {
                width,
                height: ROW_HEIGHT,
                radius: 10.0,
                fill: 0,
                edge,
            }
            .frame(colors.ground),
        };
        [
            shape(colors.row_hover, 0),
            shape(colors.selected, colors.selected_edge),
        ]
    }

    pub fn theme(&self, colors: &Palette) {
        self.fill.set(colors.ground);
        self.list.set_background_color(colors.ground);
        self.scroll.theme(&colors.shell());
        self.new_tab.theme(colors, &self.shapes(ROW_WIDTH, colors));
        set_text(&self.new_tab.main, colors.muted);
        let plus = art::leading(
            LEADING,
            0.0,
            18.0,
            0,
            Glyph::Icon(Icon::Add),
            16.0,
            colors.muted,
        );
        self.new_tab
            .main
            .set_image(ButtonState::NORMAL, plus.clone().as_mut());
        self.restyle(colors);
    }

    fn restyle(&self, colors: &Palette) {
        self.shapes
            .replace(self.shapes(self.row_width.get(), colors));
        for row in self.rows.borrow().iter() {
            row.theme(colors, &self.shapes.borrow());
        }
    }

    pub fn update(&self, tabs: &[TabItem], active: Option<u64>, colors: &Palette) {
        let visible = self.scroll.panel.size().height;
        let height = (tabs.len() as i32 * PITCH - ROW_GAP).max(1);
        // The position mark takes its own strip beside the rows.
        let bar = if height > visible && visible > 0 {
            MARK_ROOM
        } else {
            0
        };
        let width = ROW_WIDTH - bar;
        let resized = self.row_width.replace(width) != width;
        if resized {
            self.restyle(colors);
        }
        self.scroll.fit(ROW_WIDTH, visible, height);
        // Follow the selection, but never fight the user's own scrolling.
        let current = active.and_then(|id| {
            tabs.iter()
                .position(|t| t.id == id)
                .map(|index| (id, index))
        });
        if visible > 0
            && self.revealed.replace(current) != current
            && let Some((_, index)) = current
        {
            let top = index as i32 * PITCH;
            self.scroll.reveal(top, top + ROW_HEIGHT);
        }
        if *self.tabs.borrow() != tabs {
            self.tabs.replace(tabs.to_vec());
        }
        self.active.set(active);
        self.colors.set(Some(*colors));
        self.fill();
    }

    /// Gives the rows on screen, and one on each side, to their tabs. The side
    /// rows let the Tab key continue past the edge of the list.
    pub fn fill(&self) {
        let Some(colors) = self.colors.get() else {
            return;
        };
        let tabs = self.tabs.borrow();
        let mut rows = self.rows.borrow_mut();
        let (offset, visible) = self.scroll.position();
        let (first, count) = window_of(offset, visible, tabs.len());
        while rows.len() > count {
            if let Some(row) = rows.pop_back() {
                self.list
                    .remove_child_view(Some(&mut View::from(&row.panel)));
            }
        }
        while rows.len() < count {
            let Some(row) = Row::new(&self.row_width, true) else {
                break;
            };
            row.theme(&colors, &self.shapes.borrow());
            add_panel(&self.list, &row.panel);
            rows.push_back(row);
        }
        // A row that leaves one end serves the other, so the rest keep their
        // tab, their focus and their pointer state.
        let last = rows.len() as i32 - 1;
        let moved = first as isize - self.first.replace(first) as isize;
        if last > 0 && moved.unsigned_abs() < rows.len() {
            for _ in 0..moved.unsigned_abs() {
                let (row, index) = if moved > 0 {
                    (rows.pop_front(), last)
                } else {
                    (rows.pop_back(), 0)
                };
                let Some(row) = row else { break };
                self.list
                    .reorder_child_view(Some(&mut View::from(&row.panel)), index);
                if moved > 0 {
                    rows.push_back(row);
                } else {
                    rows.push_front(row);
                }
            }
        }
        let width = self.row_width.get();
        let places: Vec<_> = (0..rows.len())
            .map(|index| place((first + index) as i32, width))
            .collect();
        for (row, tab) in rows.iter().zip(&tabs[first..]) {
            row.show(tab, self.active.get() == Some(tab.id), &colors);
        }
        surface::spread(&self.list, &places);
        self.places.replace(places);
    }

    /// The tab whose visible row contains a point of the screen.
    pub fn at(&self, x: i32, y: i32) -> Option<u64> {
        if self.panel.is_drawn() == 0 || !contains(&self.scroll.panel.bounds_in_screen(), x, y) {
            return None;
        }
        self.rows
            .borrow()
            .iter()
            .find(|row| contains(&row.panel.bounds_in_screen(), x, y))
            .and_then(|row| row.shown.borrow().as_ref().map(|(tab, _)| tab.id))
    }

    /// Focuses the selected tab, or else the first one in sight.
    pub fn focus(&self) -> bool {
        let rows = self.rows.borrow();
        let active = rows.iter().find(|row| {
            matches!(&*row.shown.borrow(), Some((tab, _)) if self.active.get() == Some(tab.id))
        });
        let Some(row) = active.or(rows.front()) else {
            return false;
        };
        row.main.request_focus();
        true
    }

    /// Where a menu for this tab opens when no pointer is involved.
    pub fn place_of(&self, id: u64) -> Option<Point> {
        let bounds = self.row_of(id)?;
        Some(Point {
            x: bounds.x + 40,
            y: bounds.y + bounds.height,
        })
    }

    /// Where the row of a tab is on the screen.
    pub fn row_of(&self, id: u64) -> Option<Rect> {
        let rows = self.rows.borrow();
        let row = rows
            .iter()
            .find(|row| matches!(&*row.shown.borrow(), Some((tab, _)) if tab.id == id))?;
        Some(row.panel.bounds_in_screen())
    }
}

/// First tab that needs a row, and how many do.
fn window_of(offset: i32, visible: i32, tabs: usize) -> (usize, usize) {
    if visible <= 0 {
        return (0, 0);
    }
    let first = ((offset / PITCH - 1).max(0) as usize).min(tabs);
    let end = ((offset + visible) / PITCH + 2).max(0) as usize;
    (first, end.min(tabs) - first)
}

fn place(index: i32, width: i32) -> Rect {
    Rect {
        x: 0,
        y: index * PITCH,
        width,
        height: ROW_HEIGHT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_cover_the_visible_part_of_the_list() {
        assert_eq!(window_of(0, 0, 9), (0, 0));
        assert_eq!(window_of(0, 5 * PITCH, 3), (0, 3));
        assert_eq!(window_of(0, 5 * PITCH, 900), (0, 7));
        assert_eq!(window_of(10 * PITCH, 5 * PITCH, 900), (9, 8));
        let end = 900 * PITCH - 5 * PITCH;
        assert_eq!(window_of(end, 5 * PITCH, 900), (894, 6));
    }
}
