use super::*;
use crate::core::{Download, Downloads, Progress, VISIBLE_DOWNLOADS};

/// What a row's button does to its download.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Target {
    Cancel(u32),
    Reveal(u32),
}

struct Row {
    panel: Panel,
    text: LabelButton,
    action: LabelButton,
    target: Rc<Cell<Option<Target>>>,
}

pub(super) struct DownloadList {
    pub panel: Panel,
    empty: LabelButton,
    rows: Vec<Row>,
    clear: LabelButton,
    close: LabelButton,
    shown: RefCell<Option<Vec<Download>>>,
}

impl DownloadList {
    pub fn install() -> Option<Self> {
        let (panel, _) = group(false, 8)?;
        let empty = readout("Downloads")?;
        label(
            &empty,
            "No downloads since the browser started.",
            "No downloads since the browser started.",
        );
        add_button(&panel, &empty);
        let mut rows = Vec::with_capacity(VISIBLE_DOWNLOADS);
        for _ in 0..VISIBLE_DOWNLOADS {
            let (row, layout) = group(true, 0)?;
            let target = Rc::new(Cell::new(None));
            let text = readout("Download")?;
            let action = button("", ButtonAction::Download(target.clone()))?;
            let mut view = View::from(&text);
            row.add_child_view(Some(&mut view));
            layout.set_flex_for_view(Some(&mut view), 1);
            add_button(&row, &action);
            row.set_visible(0);
            add_panel(&panel, &row);
            rows.push(Row {
                panel: row,
                text,
                action,
                target,
            });
        }
        let (actions, _) = group(true, 0)?;
        let clear = button("Clear list", ButtonAction::Fixed(Action::ClearDownloads))?;
        let close = button("Close downloads", ButtonAction::Fixed(Action::Downloads))?;
        add_button(&actions, &clear);
        add_button(&actions, &close);
        add_panel(&panel, &actions);
        panel.set_visible(0);
        Some(Self {
            panel,
            empty,
            rows,
            clear,
            close,
            shown: RefCell::default(),
        })
    }

    pub fn theme(&self, colors: &Palette) {
        self.empty
            .set_text_color(ButtonState::DISABLED, colors.text);
        for row in &self.rows {
            row.text.set_text_color(ButtonState::DISABLED, colors.text);
            colors.button(&row.action);
        }
        colors.button(&self.clear);
        colors.button(&self.close);
    }

    /// Returns true when the panel opened.
    pub fn toggle(&self) -> bool {
        let open = self.panel.is_visible() == 0;
        self.panel.set_visible(i32::from(open));
        if open {
            self.close.request_focus();
        }
        open
    }

    /// Costs nothing while the panel is closed. Returns true when rows moved.
    pub fn update(&self, downloads: &Downloads) -> bool {
        if self.panel.is_visible() == 0 {
            return false;
        }
        let items: Vec<_> = downloads.visible().cloned().collect();
        if self.shown.borrow().as_ref() == Some(&items) {
            return false;
        }
        let rows_before = self.shown.borrow().as_ref().map(Vec::len);
        self.empty.set_visible(i32::from(items.is_empty()));
        for (index, row) in self.rows.iter().enumerate() {
            let item = items.get(index);
            row.panel.set_visible(i32::from(item.is_some()));
            let Some(item) = item else {
                row.target.set(None);
                continue;
            };
            let text = item.summary();
            label(&row.text, &text, &text);
            let (target, name) = match item.progress {
                Progress::Active => (Some(Target::Cancel(item.id)), "Cancel"),
                Progress::Done => (Some(Target::Reveal(item.id)), "Show in folder"),
                Progress::Canceled | Progress::Failed(_) => (None, ""),
            };
            row.action.set_visible(i32::from(target.is_some()));
            if row.target.replace(target) != target {
                label(&row.action, name, &format!("{name}: {}", item.name));
            }
        }
        let moved = rows_before != Some(items.len());
        self.shown.replace(Some(items));
        moved
    }
}
