//! Panels and pages described as flat lists of positioned items. Building one
//! touches no native view, so every screen can be checked by unit tests.
use super::design::{DANGER, Look, ON_DANGER, initial, page_title, site, site_color};
use super::*;
use crate::core::Field;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Font {
    Small,
    Body,
    Medium,
    Strong,
    Heading,
    Dialog,
    Figure,
    Title,
    Hero,
}

impl Font {
    pub const ALL: [Self; 9] = [
        Self::Small,
        Self::Body,
        Self::Medium,
        Self::Strong,
        Self::Heading,
        Self::Dialog,
        Self::Figure,
        Self::Title,
        Self::Hero,
    ];

    pub fn description(self) -> &'static str {
        match self {
            Self::Small => "Segoe UI Variable Text, Segoe UI, 13px",
            Self::Body => UI_FONT,
            Self::Medium => UI_FONT_MEDIUM,
            Self::Strong => "Segoe UI Variable Text, Segoe UI, Semi-Bold 14px",
            Self::Heading => "Segoe UI Variable Text, Segoe UI, Semi-Bold 15px",
            Self::Dialog => "Segoe UI Variable Text, Segoe UI, Semi-Bold 17px",
            Self::Figure => "Segoe UI Variable Display, Segoe UI, Semi-Bold 22px",
            Self::Title => "Segoe UI Variable Display, Segoe UI, Semi-Bold 24px",
            Self::Hero => "Segoe UI Variable Display, Segoe UI, Semi-Bold 30px",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub(super) const fn area(x: i32, y: i32, w: i32, h: i32) -> Area {
    Area { x, y, w, h }
}

/// Artwork drawn at the size of its item.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Art {
    Icon(Icon, f32, u32),
    /// First letter of a site on its color, or an icon.
    Badge(String, u32),
    /// Icon of a site: its side and the color it is shown on.
    Site(Favicon, i32, u32),
    /// One letter alone: its size and color.
    Letter(String, i32, u32),
    /// Discs from the outside in.
    Discs(Vec<(f32, u32)>),
    Corner {
        right: bool,
        bottom: bool,
        fill: u32,
        edge: u32,
    },
    /// Covers what lies outside a rounded rectangle.
    Cut(f32, u32),
    /// Rounded rectangles: position, size, radius and color.
    Blocks(Vec<art::Block>),
    /// The logo with the name, for a dark or a light ground.
    Logo(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Press {
    pub command: Command,
    pub name: String,
    pub tip: String,
    pub radius: f32,
    /// Translucent tints over what is below.
    pub rest: u32,
    pub hover: u32,
    /// Surface color that covers the corners of a filled button.
    pub ground: Option<u32>,
}

#[derive(Clone, Debug)]
pub(super) struct Entry {
    pub field: Field,
    pub hint: std::borrow::Cow<'static, str>,
    /// Text when the field appears. Later the field owns its text.
    pub text: String,
    pub select: bool,
    pub fill: u32,
    pub large: bool,
    /// Shows dots.
    pub hidden: bool,
    /// Changes when `text` replaces what the field holds.
    pub fresh: u32,
}

// What was typed since is not a difference that needs drawing.
impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        (self.field, self.fill, self.hidden, self.fresh)
            == (other.field, other.fill, other.hidden, other.fresh)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    Fill(Area, u32),
    Text(Area, String, Font, u32, Align),
    Art(Area, Art),
    Press(Area, Press),
    Entry(Area, Entry),
    /// A window over taller content. `show` keeps that part in view.
    Scroll {
        area: Area,
        height: i32,
        items: Vec<Item>,
        look: Look,
        show: Option<(i32, i32)>,
    },
}

impl Item {
    pub fn area(&self) -> Area {
        match self {
            Self::Fill(area, ..)
            | Self::Text(area, ..)
            | Self::Art(area, ..)
            | Self::Press(area, ..)
            | Self::Entry(area, ..)
            | Self::Scroll { area, .. } => *area,
        }
    }
}

impl Item {
    /// The same item `down` pixels lower.
    pub fn shifted(mut self, down: i32) -> Self {
        match &mut self {
            Self::Fill(area, ..)
            | Self::Text(area, ..)
            | Self::Art(area, ..)
            | Self::Press(area, ..)
            | Self::Entry(area, ..)
            | Self::Scroll { area, .. } => area.y += down,
        }
        self
    }
}

/// Width of a text in logical pixels.
pub(super) type Measure<'a> = &'a dyn Fn(Font, &str) -> i32;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Plain,
    Main,
    Danger,
    /// No background until the pointer is over it.
    Quiet,
}

/// Room kept on the right of scrolled content for its scroll bar.
pub(super) const SCROLL_BAR: i32 = super::scroll::MARK_ROOM;

pub(super) struct Scene<'a> {
    pub items: Vec<Item>,
    pub look: Look,
    pub measure: Measure<'a>,
}

/// A line of a list or of a menu.
pub(super) struct Line {
    pub lead: Option<Art>,
    pub before: String,
    pub title: String,
    pub font: Font,
    pub detail: String,
    /// Right-aligned, such as a shortcut.
    pub note: String,
    pub actions: Vec<LineAction>,
    pub hot: bool,
    pub radius: f32,
}

pub(super) enum LineAction {
    Text(&'static str, Command),
    Icon(Icon, f32, &'static str, Command),
}

impl Default for Line {
    fn default() -> Self {
        Self {
            lead: None,
            before: String::new(),
            title: String::new(),
            font: Font::Body,
            detail: String::new(),
            note: String::new(),
            actions: Vec::new(),
            hot: false,
            radius: 7.0,
        }
    }
}

impl Line {
    /// A page with its badge, title and site.
    pub fn page(title: &str, url: &str, icon: Option<Favicon>) -> Self {
        let host = site(url);
        let title = page_title(title);
        let title = if title.is_empty() {
            if host.is_empty() {
                page_title(url)
            } else {
                host.clone()
            }
        } else {
            title
        };
        Self {
            lead: Some(match icon {
                // The scene fills in the ground.
                Some(icon) => Art::Site(icon, 18, 0),
                None => Art::Badge(initial(&host), site_color(&host)),
            }),
            detail: if title == host { String::new() } else { host },
            title,
            ..Self::default()
        }
    }
}

impl<'a> Scene<'a> {
    pub fn new(look: Look, measure: Measure<'a>) -> Self {
        Self {
            items: Vec::new(),
            look,
            measure,
        }
    }

    /// Another scene with the same look, for the content of a scroll area.
    pub fn inner(&self) -> Self {
        Self::new(self.look, self.measure)
    }

    pub fn width(&self, font: Font, text: &str) -> i32 {
        (self.measure)(font, text)
    }

    pub fn text(&mut self, area: Area, text: impl Into<String>, font: Font, color: u32) {
        self.items
            .push(Item::Text(area, text.into(), font, color, Align::Left));
    }

    pub fn aligned(
        &mut self,
        area: Area,
        text: impl Into<String>,
        font: Font,
        color: u32,
        align: Align,
    ) {
        self.items
            .push(Item::Text(area, text.into(), font, color, align));
    }

    /// Splits at spaces so that each line fits. A longer word is cut short by
    /// its own line.
    pub fn wrap(&self, font: Font, text: &str, width: i32) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_whitespace() {
            if let Some(line) = lines.last_mut() {
                let longer = format!("{line} {word}");
                if self.width(font, &longer) <= width {
                    *line = longer;
                    continue;
                }
            }
            lines.push(word.to_owned());
        }
        lines
    }

    /// Returns the height used.
    pub fn paragraph(
        &mut self,
        (x, y, w): (i32, i32, i32),
        line: i32,
        text: &str,
        font: Font,
        color: u32,
    ) -> i32 {
        let lines = self.wrap(font, text, w);
        let count = lines.len() as i32;
        for (index, text) in lines.into_iter().enumerate() {
            self.text(area(x, y + index as i32 * line, w, line), text, font, color);
        }
        count * line
    }

    pub fn rule(&mut self, x: i32, y: i32, w: i32) {
        self.items
            .push(Item::Fill(area(x, y, w, 1), self.look.line));
    }

    pub fn art(&mut self, area: Area, art: Art) {
        self.items.push(Item::Art(area, art));
    }

    pub fn press(&mut self, area: Area, radius: f32, name: impl Into<String>, command: Command) {
        self.items.push(Item::Press(
            area,
            Press {
                command,
                name: name.into(),
                tip: String::new(),
                radius,
                rest: 0,
                hover: self.look.hover,
                ground: None,
            },
        ));
    }

    pub fn icon_button(
        &mut self,
        area: Area,
        (icon, size): (Icon, f32),
        color: u32,
        name: &str,
        command: Command,
    ) {
        self.art(area, Art::Icon(icon, size, color));
        self.press(area, 8.0, name, command);
        if let Some(Item::Press(_, press)) = self.items.last_mut() {
            name.clone_into(&mut press.tip);
        }
    }

    pub fn button_width(&self, label: &str, kind: Kind) -> i32 {
        self.width(Font::Medium, label) + if kind == Kind::Quiet { 20 } else { 28 }
    }

    /// Returns the width used from `x`.
    pub fn button(
        &mut self,
        (x, y, h): (i32, i32, i32),
        label: &str,
        kind: Kind,
        color: Option<u32>,
        command: Command,
    ) -> i32 {
        let w = self.button_width(label, kind);
        let place = area(x, y, w, h);
        let (fill, ink) = match kind {
            Kind::Main => (Some(self.look.dot), self.look.on_dot),
            Kind::Danger => (Some(DANGER), ON_DANGER),
            Kind::Plain | Kind::Quiet => (None, self.look.ink),
        };
        if let Some(fill) = fill {
            self.items.push(Item::Fill(place, fill));
        }
        self.aligned(
            place,
            label,
            Font::Medium,
            color.unwrap_or(ink),
            Align::Center,
        );
        self.items.push(Item::Press(
            place,
            Press {
                command,
                name: label.to_owned(),
                tip: String::new(),
                radius: 8.0,
                rest: if kind == Kind::Plain {
                    self.look.hover
                } else {
                    0
                },
                hover: match kind {
                    Kind::Plain => stronger(self.look.hover),
                    _ => self.look.hover,
                },
                ground: fill.map(|_| self.look.ground),
            },
        ));
        w
    }

    /// Places buttons from the right edge, the last one outermost.
    pub fn buttons_right(
        &mut self,
        (right, y, h): (i32, i32, i32),
        buttons: Vec<(&str, Kind, Command)>,
    ) {
        let mut x = right;
        for (label, kind, _) in &buttons {
            x -= self.button_width(label, *kind) + 8;
        }
        x += 8;
        for (label, kind, command) in buttons {
            x += self.button((x, y, h), label, kind, None, command) + 8;
        }
    }

    pub fn switch(&mut self, x: i32, y: i32, on: bool, name: &str, command: Command) {
        let (track, knob, left) = if on {
            (self.look.dot, self.look.on_dot, 19.0)
        } else {
            (self.look.track, 0xffffffff, 3.0)
        };
        let place = area(x, y, 38, 22);
        self.art(
            place,
            Art::Blocks(vec![
                ((0.0, 0.0), (38.0, 22.0), 11.0, track),
                ((left, 3.0), (16.0, 16.0), 8.0, knob),
            ]),
        );
        let state = if on { "on" } else { "off" };
        self.press(place, 11.0, format!("{name}, {state}"), command);
    }

    /// A value with its list, aligned on the right.
    pub fn select(&mut self, right: i32, y: i32, name: &str, value: &str, command: Command) {
        let w = self.width(Font::Body, value) + 12 + 32;
        let place = area(right - w, y, w, 32);
        self.text(
            area(place.x + 12, y, w - 40, 32),
            value,
            Font::Body,
            self.look.ink,
        );
        self.art(
            area(right - 25, y + 8, 16, 16),
            Art::Icon(Icon::Down, 13.0, self.look.ink),
        );
        self.press(place, 8.0, format!("{name}: {value}"), command);
        if let Some(Item::Press(_, press)) = self.items.last_mut() {
            press.rest = self.look.hover;
        }
    }

    /// A field with its rounded background and an optional icon.
    pub fn entry(&mut self, place: Area, icon: Option<Icon>, entry: Entry) {
        let fill = entry.fill;
        let ground = self.look.ground;
        if fill != ground {
            self.items.push(Item::Fill(place, fill));
        }
        let mut inner = place;
        if let Some(icon) = icon {
            self.art(
                area(place.x + 12, place.y + (place.h - 18) / 2, 18, 18),
                Art::Icon(icon, 15.0, self.look.muted),
            );
            let height = (place.h - 6).min(32);
            inner = area(
                place.x + 36,
                place.y + (place.h - height) / 2,
                place.w - 42,
                height,
            );
        }
        if fill != ground {
            self.art(place, Art::Cut(8.0, ground));
        }
        self.items.push(Item::Entry(inner, entry));
    }

    /// A pressable line. Its texts share the width left by the actions.
    pub fn line(&mut self, place: Area, line: Line, command: Command) {
        let Area { x, y, w, h } = place;
        let subject = line.title.clone();
        let mut right = x + w - if line.actions.is_empty() { 10 } else { 4 };
        let mut actions = Vec::new();
        for action in line.actions.into_iter().rev() {
            let width = match &action {
                LineAction::Text(label, _) => self.button_width(label, Kind::Quiet),
                LineAction::Icon(..) => 32,
            };
            right -= width;
            actions.push((right, action));
            right -= 2;
        }
        let mut left = x + 10;
        let muted = self.look.muted;
        if !line.before.is_empty() {
            self.text(area(left, y, 44, h), &line.before, Font::Small, muted);
            left += 50;
        }
        if let Some(mut lead) = line.lead {
            if let Art::Site(_, _, ground) = &mut lead {
                *ground = self.look.ground;
            }
            self.art(area(left, y + (h - 18) / 2, 18, 18), lead);
            left += 28;
        }
        if !line.note.is_empty() {
            let width = self.width(Font::Small, &line.note).min((right - left) / 2);
            self.aligned(
                area(right - width, y, width, h),
                &line.note,
                Font::Small,
                muted,
                Align::Right,
            );
            right -= width + 16;
        }
        let room = (right - left).max(0);
        let wanted = self.width(line.font, &line.title);
        let title = if line.detail.is_empty() {
            room
        } else {
            // A long title leaves at least a third of the line to the site.
            let detail = self.width(Font::Small, &line.detail) + 10;
            wanted.min(room - detail.min(room / 3))
        };
        let mut name = line.title.clone();
        self.text(
            area(left, y, title, h),
            &line.title,
            line.font,
            self.look.ink,
        );
        if !line.detail.is_empty() {
            self.text(
                area(left + title + 10, y, (room - title - 10).max(0), h),
                &line.detail,
                Font::Small,
                muted,
            );
            name = format!("{name}, {}", line.detail);
        }
        for part in [&line.before, &line.note] {
            if !part.is_empty() {
                name = format!("{name}, {part}");
            }
        }
        let tip = if wanted > title {
            line.title
        } else {
            String::new()
        };
        self.press(place, line.radius, name.as_str(), command);
        if let Some(Item::Press(_, press)) = self.items.last_mut() {
            press.tip = tip;
            if line.hot {
                press.rest = press.hover;
            }
        }
        for (x, action) in actions {
            match action {
                LineAction::Text(label, command) => {
                    self.button(
                        (x, y + (h - 30) / 2, 30),
                        label,
                        Kind::Quiet,
                        Some(muted),
                        command,
                    );
                }
                LineAction::Icon(icon, size, name, command) => self.icon_button(
                    area(x, y + (h - 32) / 2, 32, 32),
                    (icon, size),
                    muted,
                    name,
                    command,
                ),
            }
            // Every line has the same buttons: say which line this one is for.
            if let Some(Item::Press(_, press)) = self.items.last_mut() {
                press.name = format!("{}, {subject}", press.name);
            }
        }
    }
}

/// Hover color of what already has the tint at rest.
fn stronger(tint: u32) -> u32 {
    ((tint >> 24) * 2).min(255) << 24 | (tint & 0x00ffffff)
}

/// Background, edge and rounded corners of a floating panel.
pub(super) fn chrome(w: i32, h: i32, look: &Look) -> Vec<Item> {
    const R: i32 = 12;
    let mut items = vec![
        Item::Fill(area(R, 0, w - 2 * R, h), look.edge),
        Item::Fill(area(0, R, w, h - 2 * R), look.edge),
        Item::Fill(area(R, 1, w - 2 * R, h - 2), look.ground),
        Item::Fill(area(1, R, w - 2, h - 2 * R), look.ground),
    ];
    for (right, bottom) in [(false, false), (true, false), (false, true), (true, true)] {
        items.push(Item::Art(
            area(
                if right { w - R } else { 0 },
                if bottom { h - R } else { 0 },
                R,
                R,
            ),
            Art::Corner {
                right,
                bottom,
                fill: look.ground,
                edge: look.edge,
            },
        ));
    }
    items
}

#[cfg(test)]
pub(super) mod check {
    use super::*;

    /// Stands in for the native text measure.
    pub fn measure(font: Font, text: &str) -> i32 {
        let unit = match font {
            Font::Small => 7,
            Font::Dialog => 9,
            Font::Figure | Font::Title => 13,
            Font::Hero => 16,
            _ => 8,
        };
        text.chars().count() as i32 * unit
    }

    /// Every item stays inside the surface and has a size, and everything that
    /// can be pressed or filled in has a name.
    pub fn assert_fits(items: &[Item], w: i32, h: i32) {
        for item in items {
            let a = item.area();
            assert!(
                a.x >= 0 && a.y >= 0 && a.w > 0 && a.h > 0 && a.x + a.w <= w && a.y + a.h <= h,
                "outside {w}x{h}: {item:?}"
            );
            match item {
                Item::Press(_, press) => assert!(!press.name.is_empty(), "{press:?}"),
                Item::Entry(_, entry) => assert!(!entry.hint.is_empty()),
                Item::Scroll { height, items, .. } => assert_fits(items, a.w, *height),
                _ => {}
            }
        }
    }

    pub fn texts(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .flat_map(|item| match item {
                Item::Text(_, text, ..) => vec![text.clone()],
                Item::Scroll { items, .. } => texts(items),
                _ => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn a_line_shares_its_width_between_title_site_and_actions() {
        let look = Palette::of(Theme::Dark, 0).page();
        let mut scene = Scene::new(look, &measure);
        let line = Line {
            before: "10:12".into(),
            note: "Ctrl+K".into(),
            actions: vec![
                LineAction::Text("Show in sidebar", Command::Dismiss),
                LineAction::Icon(Icon::Close, 14.0, "Delete", Command::Dismiss),
            ],
            ..Line::page(&"long ".repeat(60), "https://www.example.com/a", None)
        };
        scene.line(area(0, 0, 640, 44), line, Command::Dismiss);
        assert_fits(&scene.items, 640, 44);
        assert!(texts(&scene.items).contains(&"example.com".to_owned()));
        let presses = scene
            .items
            .iter()
            .filter(|i| matches!(i, Item::Press(..)))
            .count();
        assert_eq!(presses, 3);
    }

    #[test]
    fn paragraphs_wrap_without_losing_words() {
        let look = Palette::of(Theme::Light, 1).panel();
        let scene = Scene::new(look, &measure);
        let text = "one two three four five six";
        let lines = scene.wrap(Font::Body, text, 80);
        assert!(lines.iter().all(|l| measure(Font::Body, l) <= 80));
        assert_eq!(lines.join(" "), text);
        assert_eq!(scene.wrap(Font::Body, "unbreakable", 8).len(), 1);
        assert!(scene.wrap(Font::Body, "", 80).is_empty());
    }
}
