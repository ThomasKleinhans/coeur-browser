//! Vertical tab rows and favourite tiles.
use super::*;

/// One tab as shown in the sidebar.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct TabItem {
    pub id: u64,
    pub label: String,
    pub site: String,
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
    hidden: Cell<bool>,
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
            hidden: Cell::new(false),
            shapes: RefCell::default(),
        }))
    }

    pub fn refresh(&self) {
        let shapes = self.shapes.borrow();
        let shape = if self.hidden.get() {
            &Shape::default()
        } else if self.selected.get() {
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

    pub fn hide(&self, hidden: bool) {
        self.hidden.set(hidden);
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

/// A full-width sidebar row: background, main button and optional close.
struct Row {
    panel: Panel,
    main: LabelButton,
    chrome: Rc<RowChrome>,
}

impl Row {
    fn new(action: ButtonAction, close: Option<ButtonAction>) -> Option<Self> {
        let fill = Rc::default();
        let panel = filled(Rc::new(Cell::new(ROW_WIDTH)), ROW_HEIGHT, Rc::clone(&fill))?;
        panel.set_to_fill_layout()?;
        let chrome = RowChrome::new(&panel, fill)?;
        if let Some(action) = close {
            let close = button_with_chrome("", action, Some((chrome.clone(), 2)))?;
            bare(&close, 28, 28);
            label(&close, "", "Fermer cet onglet");
            close.set_tooltip_text(Some(&CefString::from("Fermer l’onglet (Ctrl+W)")));
            close.set_visible(0);
            chrome.close.replace(Some(close));
        }
        let (line, layout) = stack(true, edges(0, 4, 0, 0), 0, AxisAlignment::CENTER)?;
        let main = button_with_chrome("", action, Some((chrome.clone(), 1)))?;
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
        if let Some(close) = chrome.close.borrow().as_ref() {
            add_button(&line, close);
        }
        panel.add_child_view(Some(&mut View::from(&line)));
        Some(Self {
            panel,
            main,
            chrome,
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
    }
}

impl Drop for Row {
    // The close button's delegate also owns the chrome.
    fn drop(&mut self) {
        self.chrome.close.take();
    }
}

/// Side of a row's leading image. The toolkit adds the space before the label.
const LEADING: i32 = 18;

#[derive(PartialEq, Eq)]
struct TabPage {
    active: u64,
    start: usize,
    total: usize,
    tabs: Vec<TabItem>,
}

#[derive(Clone, PartialEq, Eq)]
struct Badge {
    glyph: String,
    color: u32,
    faded: bool,
}

/// A row, the tab it shows and the badge last drawn on it.
type Slot = (Row, Rc<Cell<Option<u64>>>, RefCell<Option<Badge>>);

pub(super) struct Tabs {
    pub panel: Panel,
    new_tab: Row,
    rows: Vec<Slot>,
    pager: Panel,
    earlier: TabButton,
    later: TabButton,
    rendered: RefCell<Option<TabPage>>,
}

impl Tabs {
    pub fn install() -> Option<Self> {
        let (panel, _) = stack(false, edges(0, 0, 0, 0), ROW_GAP, AxisAlignment::START)?;
        let new_tab = Row::new(ButtonAction::Fixed(Action::New), None)?;
        label(&new_tab.main, "Nouvel onglet", "Nouvel onglet");
        new_tab
            .main
            .set_tooltip_text(Some(&CefString::from("Nouvel onglet (Ctrl+T)")));
        panel.add_child_view(Some(&mut View::from(&new_tab.panel)));
        let mut rows = Vec::with_capacity(MAX_ROWS);
        for _ in 0..MAX_ROWS {
            let target = Rc::new(Cell::new(None));
            let row = Row::new(
                ButtonAction::Tab(target.clone()),
                Some(ButtonAction::CloseTab(target.clone())),
            )?;
            row.panel.set_visible(0);
            panel.add_child_view(Some(&mut View::from(&row.panel)));
            rows.push((row, target, RefCell::new(None)));
        }
        let (pager, _) = stack(true, edges(0, 0, 0, 0), 4, AxisAlignment::CENTER)?;
        let earlier = TabButton::new("‹ Précédents")?;
        let later = TabButton::new("Suivants ›")?;
        add_button(&pager, &earlier.button);
        add_button(&pager, &later.button);
        pager.set_visible(0);
        panel.add_child_view(Some(&mut View::from(&pager)));
        Some(Self {
            panel,
            new_tab,
            rows,
            pager,
            earlier,
            later,
            rendered: RefCell::new(None),
        })
    }

    pub fn theme(&self, colors: &Palette) {
        let shape = |fill, edge| Shape {
            fill: blend(colors.ground, fill),
            frame: art::Surface {
                width: ROW_WIDTH,
                height: ROW_HEIGHT,
                radius: 10.0,
                fill: 0,
                edge,
            }
            .frame(colors.ground),
        };
        let shapes = [
            shape(colors.row_hover, 0),
            shape(colors.selected, colors.selected_edge),
        ];
        self.new_tab.theme(colors, &shapes);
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
        for (row, _, badge) in &self.rows {
            row.theme(colors, &shapes);
            badge.take();
        }
        for pager in [&self.earlier, &self.later] {
            colors.button(&pager.button);
        }
        self.rendered.take();
    }

    pub fn update(&self, tabs: &[TabItem], active: u64, height: i32, colors: &Palette) {
        let capacity = row_capacity(height, tabs.len());
        let current = tabs.iter().position(|tab| tab.id == active).unwrap_or(0);
        let start = page_start(current, capacity);
        let visible = &tabs[start..tabs.len().min(start + capacity)];
        let page = TabPage {
            active,
            start,
            total: tabs.len(),
            tabs: visible.to_vec(),
        };
        if self.rendered.borrow().as_ref() == Some(&page) {
            return;
        }
        self.rendered.replace(Some(page));
        for (offset, (row, target, badge)) in self.rows.iter().enumerate() {
            let tab = visible.get(offset);
            target.set(tab.map(|tab| tab.id));
            row.panel.set_visible(i32::from(tab.is_some()));
            let Some(tab) = tab else { continue };
            let selected = tab.id == active;
            let (state, title) = tab.label.split_once(' ').unwrap_or(("", &tab.label));
            let title = page_title(title);
            let title = if title.is_empty() {
                tab.site.clone()
            } else {
                title
            };
            // A page that is not in memory has a quieter badge.
            let faded = matches!(state, "[Z]" | "[-]") && !selected;
            let (text, spoken) = match state {
                "[…]" => (title.clone(), "Chargement en cours"),
                "[!]" => (format!("Erreur · {title}"), "Erreur"),
                "[?]" => (format!("Fermeture · {title}"), "Fermeture en cours"),
                "[•]" => (format!("Épinglé · {title}"), "Épinglé"),
                "[Z]" => (title.clone(), "En veille"),
                "[-]" => (title.clone(), "Non chargé"),
                "[P]" => (title.clone(), "Protégé de la veille"),
                "[A]" => (title.clone(), "Veille automatique autorisée"),
                _ => (title.clone(), ""),
            };
            let look = Badge {
                glyph: if state == "[…]" {
                    "…".to_owned()
                } else {
                    initial(&tab.site)
                },
                color: site_color(&tab.site),
                faded,
            };
            if badge.borrow().as_ref() != Some(&look) {
                let fade = |color: u32| {
                    if faded {
                        (color & 0x00ffffff) | 0x99000000
                    } else {
                        color
                    }
                };
                let image = text_mask::letter(&look.glyph, 11).and_then(|letter| {
                    art::leading(
                        LEADING,
                        0.0,
                        18.0,
                        fade(look.color),
                        Glyph::Letter(&letter),
                        letter.size(),
                        0xffffffff,
                    )
                });
                row.main
                    .set_image(ButtonState::NORMAL, image.clone().as_mut());
                set_text(&row.main, colors.text);
                badge.replace(Some(look));
            }
            let position = format!("Onglet {} sur {}", start + offset + 1, tabs.len());
            let mut name = format!("{title}. {position}");
            if selected {
                name.push_str(", sélectionné");
            }
            if !spoken.is_empty() {
                name = format!("{name}. {spoken}");
            }
            label(&row.main, &text, &name);
            let hint = if spoken.is_empty() {
                format!("{title}\n{}", tab.site)
            } else {
                format!("{title}\n{} · {spoken}", tab.site)
            };
            row.main
                .set_tooltip_text(Some(&CefString::from(hint.as_str())));
            row.chrome.select(selected);
        }

        let earlier = start
            .checked_sub(capacity)
            .and_then(|index| tabs.get(index));
        let later = tabs.get(start + capacity);
        self.pager
            .set_visible(i32::from(earlier.is_some() || later.is_some()));
        self.earlier.set_target(earlier.map(|tab| tab.id));
        self.later.set_target(later.map(|tab| tab.id));
    }
}

const TILES: usize = 4;

/// The four most recent favourites. A free slot offers to add the page.
pub(super) struct Tiles {
    pub panel: Panel,
    tiles: Vec<(LabelButton, Rc<RefCell<Option<String>>>)>,
    rendered: RefCell<Option<Vec<(String, String, bool)>>>,
}

impl Tiles {
    pub fn install() -> Option<Self> {
        let panel = sized(Rc::new(Cell::new(ROW_WIDTH)), 52)?;
        panel.set_to_box_layout(Some(&BoxLayoutSettings {
            horizontal: 1,
            between_child_spacing: 8,
            cross_axis_alignment: AxisAlignment::STRETCH,
            ..Default::default()
        }))?;
        let mut tiles = Vec::with_capacity(TILES);
        for index in 0..TILES {
            let target = Rc::new(RefCell::new(None));
            let tile = button("", ButtonAction::Tile(target.clone()))?;
            bare(&tile, tile_width(index), 52);
            tile.set_visible(0);
            add_button(&panel, &tile);
            tiles.push((tile, target));
        }
        Some(Self {
            panel,
            tiles,
            rendered: RefCell::new(None),
        })
    }

    pub fn theme(&self) {
        self.rendered.take();
    }

    pub fn update(&self, session: &crate::core::Session, colors: &Palette) {
        let current = &session.active().url;
        let mut entries: Vec<_> = session
            .favorites
            .iter()
            .take(TILES)
            .map(|page| (page.url.clone(), page.title.clone(), page.url == *current))
            .collect();
        if entries.len() < TILES && !session.favorite(current) {
            entries.push(Default::default());
        }
        if self.rendered.borrow().as_ref() == Some(&entries) {
            return;
        }
        for (index, (tile, target)) in self.tiles.iter().enumerate() {
            let entry = entries.get(index);
            tile.set_visible(i32::from(entry.is_some()));
            let Some((url, title, selected)) = entry else {
                continue;
            };
            let surface = |fill| art::Surface {
                width: tile_width(index),
                height: 52,
                radius: 12.0,
                fill,
                edge: 0,
            };
            if url.is_empty() {
                target.replace(None);
                let name = "Ajouter cette page aux favoris";
                label(tile, "", name);
                tile.set_tooltip_text(Some(&CefString::from(name)));
                let fills = Fills {
                    rest: 0,
                    ..colors.controls()
                };
                art::set_states(tile, fills, |fill| {
                    surface(fill).with(Glyph::Icon(Icon::Star), 21.0, colors.muted)
                });
                continue;
            }
            target.replace(Some(url.clone()));
            let site = site(url);
            let title = page_title(title);
            let title = if title.is_empty() { &site } else { &title };
            label(tile, "", &format!("Favori : {title}"));
            tile.set_tooltip_text(Some(&CefString::from(format!("{title}\n{site}").as_str())));
            let fills = Fills {
                rest: if *selected {
                    colors.tile_selected
                } else {
                    colors.tile
                },
                hover: if *selected {
                    colors.tile_selected
                } else {
                    colors.control_hover
                },
                pressed: colors.tile_selected,
            };
            if let Some((icon, accent)) = service(&site) {
                let color = tint(accent, colors.dark);
                art::set_states(tile, fills, |fill| {
                    surface(fill).with(Glyph::Icon(icon), 21.0, color)
                });
            } else if let Some(letter) = text_mask::letter(&initial(&site), 20) {
                let color = tint(site_color(&site), colors.dark);
                art::set_states(tile, fills, |fill| {
                    surface(fill).with(Glyph::Letter(&letter), letter.size(), color)
                });
            }
        }
        self.rendered.replace(Some(entries));
    }
}

/// Four tiles and three 8px gaps fill the 262px row exactly.
fn tile_width(index: usize) -> i32 {
    [60, 59, 59, 60][index]
}
