//! Scrolling area with a thin position mark. The scroll bar of the toolkit
//! follows the Windows colors, not ours. Its scroll view is used only to clip:
//! what it holds has its exact size, and the content moves inside.
use super::surface::{Places, spread};
use super::*;

/// Room to leave at the right of the content for the mark.
pub(super) const MARK_ROOM: i32 = 8;
const MARK_WIDTH: i32 = 3;
const MIN_MARK: i32 = 28;

wrap_panel_delegate! {
    struct Clip { places: Places, fill: Rc<Cell<u32>> }
    impl ViewDelegate {
        fn on_theme_changed(&self, view: Option<&mut View>) {
            if let Some(view) = view { view.set_background_color(self.fill.get()); }
        }
        fn on_layout_changed(&self, view: Option<&mut View>, _bounds: Option<&Rect>) {
            if let Some(panel) = view.and_then(|view| view.as_panel()) {
                spread(&panel, &self.places.borrow());
            }
        }
    }
    impl PanelDelegate {}
}

/// A plain panel whose color can change.
struct Paint(Panel, Rc<Cell<u32>>);

impl Paint {
    fn new() -> Option<Self> {
        let color = Rc::<Cell<u32>>::default();
        Some(Self(filled(Rc::default(), 0, color.clone())?, color))
    }

    fn set(&self, color: u32) {
        if self.1.replace(color) != color {
            self.0.set_background_color(color);
        }
    }
}

pub(super) struct Scroller {
    pub panel: ScrollView,
    clip: Panel,
    content: Panel,
    mark: Paint,
    /// Lines shown where the content continues above and below.
    edges: [Paint; 2],
    places: Places,
    fill: Rc<Cell<u32>>,
    /// Visible size and height of the content.
    size: Cell<(i32, i32, i32)>,
    offset: Cell<i32>,
}

impl Scroller {
    pub fn new(content: &Panel) -> Option<Self> {
        let places = Places::default();
        let fill = Rc::<Cell<u32>>::default();
        let clip = panel_create(Some(&mut Clip::new(places.clone(), fill.clone())))?;
        let panel = scroll_view_create(None)?;
        panel.set_content_view(Some(&mut View::from(&clip)));
        clip.add_child_view(Some(&mut View::from(content)));
        let mark = Paint::new()?;
        let edges = [Paint::new()?, Paint::new()?];
        for paint in [&mark, &edges[0], &edges[1]] {
            clip.add_child_view(Some(&mut View::from(&paint.0)));
        }
        Some(Self {
            panel,
            clip,
            content: content.clone(),
            mark,
            edges,
            places,
            fill,
            size: Cell::default(),
            offset: Cell::default(),
        })
    }

    pub fn theme(&self, look: &Look) {
        if self.fill.replace(look.ground) != look.ground {
            self.panel.set_background_color(look.ground);
            self.clip.set_background_color(look.ground);
        }
        self.mark.set(look.scroll_mark());
        for edge in &self.edges {
            edge.set(look.line);
        }
    }

    /// Adapts to the visible size and to the height of the content.
    pub fn fit(&self, width: i32, height: i32, content: i32) {
        self.size.set((width, height, content));
        self.clip.set_size(Some(&Size { width, height }));
        self.move_to(self.offset.get());
    }

    /// How far the content has moved, and the visible height.
    pub fn position(&self) -> (i32, i32) {
        (self.offset.get(), self.size.get().1)
    }

    /// Shows lines of the content.
    pub fn reveal(&self, top: i32, bottom: i32) {
        let (_, visible, _) = self.size.get();
        let offset = self.offset.get();
        if top < offset {
            self.move_to(top);
        } else if bottom > offset + visible {
            self.move_to(bottom - visible);
        }
    }

    /// Scrolls by a number of pixels when the point is over this list.
    pub fn wheel(&self, x: i32, y: i32, distance: i32) -> bool {
        let over = self.panel.is_drawn() != 0 && contains(&self.panel.bounds_in_screen(), x, y);
        if over {
            self.move_to(self.offset.get() + distance);
        }
        over
    }

    /// Keeps the focused control visible when it belongs to this list.
    pub fn follow(&self, focused: &View) {
        let content = View::from(&self.content);
        let mut parent = focused.parent_view();
        while let Some(view) = parent {
            if view.is_same(Some(&mut content.clone())) != 0 {
                let top = focused.bounds_in_screen().y - self.content.bounds_in_screen().y;
                self.reveal(top, top + focused.size().height);
                return;
            }
            parent = view.parent_view();
        }
    }

    fn move_to(&self, offset: i32) {
        let (width, visible, height) = self.size.get();
        let offset = offset.clamp(0, (height - visible).max(0));
        self.offset.set(offset);
        let (y, length) = mark(visible, height, offset);
        let line = |y, hidden| Rect {
            x: 0,
            y,
            width,
            height: i32::from(hidden > 0),
        };
        let places = vec![
            Rect {
                x: 0,
                y: -offset,
                width,
                height: height.max(visible),
            },
            Rect {
                x: width - MARK_WIDTH - 1,
                y,
                width: MARK_WIDTH,
                height: length,
            },
            line(0, offset),
            line(visible - 1, height - visible - offset),
        ];
        spread(&self.clip, &places);
        self.places.replace(places);
    }
}

/// Start and length of the mark. No length when everything is visible.
fn mark(visible: i32, height: i32, offset: i32) -> (i32, i32) {
    if visible <= 0 || height <= visible {
        return (0, 0);
    }
    let square = i64::from(visible) * i64::from(visible) / i64::from(height);
    let length = (square as i32).clamp(MIN_MARK.min(visible), visible);
    let hidden = height - visible;
    let y = i64::from(visible - length) * i64::from(offset.clamp(0, hidden)) / i64::from(hidden);
    (y as i32, length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_spans_the_track() {
        assert_eq!(mark(500, 400, 0), (0, 0));
        assert_eq!(mark(500, 1000, 0), (0, 250));
        assert_eq!(mark(500, 1000, 500), (250, 250));
        assert_eq!(mark(500, 1000, 9000), (250, 250));
        let (y, length) = mark(500, 40_000, 39_500);
        assert_eq!((y, length), (500 - MIN_MARK, MIN_MARK));
    }
}
