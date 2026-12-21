use super::*;
use crate::core::{Id, MAX_WORKSPACES, Session};

const RESULT_LIMIT: usize = 6;
#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ResultAction {
    Select(Id),
    Open(String),
}

#[derive(Clone, PartialEq, Eq)]
struct SearchResult {
    label: String,
    action: ResultAction,
}

wrap_textfield_delegate! {
    struct SearchEntry {}
    impl ViewDelegate {}
    impl TextfieldDelegate {
        fn on_after_user_action(&self, field: Option<&mut Textfield>) {
            if let Some(field) = field {
                command(Command::PaletteQuery(field_text(field)));
            }
        }

        fn on_keyboard_event(&self, field: Option<&mut Textfield>, event: Option<&KeyboardInputEvent>) -> i32 {
            let (Some(field), Some(event)) = (field, event) else { return 0 };
            if !matches!(event.type_, KeyEventType::RAWKEYDOWN | KeyEventType::KEYDOWN) { return 0 }
            match event.windows_key_code {
                0x0d => { command(Command::PaletteRun(field_text(field))); 1 }
                0x1b => { command(Command::Palette); 1 }
                _ => 0,
            }
        }
    }
}

/// Active workspace, then each workspace and its name.
type DotsKey = (Id, Vec<(Id, String)>);

pub(super) struct Productivity {
    pub footer: Panel,
    pub palette: Panel,
    search: Textfield,
    workspaces: Vec<TabButton>,
    slots: Vec<(LabelButton, Rc<RefCell<Option<ResultAction>>>)>,
    rendered: RefCell<Vec<SearchResult>>,
    dots: RefCell<Option<DotsKey>>,
    query: RefCell<String>,
    actions: Vec<LabelButton>,
    downloads: LabelButton,
    add: LabelButton,
}

fn action_row(
    parent: &Panel,
    actions: &[(&str, Action)],
    buttons: &mut Vec<LabelButton>,
) -> Option<()> {
    let (row, _) = group(true, 0)?;
    for (name, action) in actions {
        let control = button(name, ButtonAction::Fixed(*action))?;
        add_button(&row, &control);
        buttons.push(control);
    }
    parent.add_child_view(Some(&mut View::from(&row)));
    Some(())
}

impl Productivity {
    pub fn install() -> Option<Self> {
        let (footer, layout) = stack(true, edges(0, 2, 0, 2), 0, AxisAlignment::CENTER)?;
        let downloads = icon_control(
            "Téléchargements · bientôt disponibles",
            ButtonAction::Readout,
            34,
            34,
        )?;
        downloads.set_enabled(0);
        add_button(&footer, &downloads);
        let spacer = || {
            let mut space = View::from(&panel_create(None)?);
            footer.add_child_view(Some(&mut space));
            layout.set_flex_for_view(Some(&mut space), 1);
            Some(())
        };
        spacer()?;
        let mut workspaces = Vec::new();
        for _ in 0..MAX_WORKSPACES {
            let dot = TabButton::workspace()?;
            add_button(&footer, &dot.button);
            workspaces.push(dot);
        }
        spacer()?;
        let add = icon_control(
            "Nouvel espace",
            ButtonAction::Fixed(Action::NewWorkspace),
            34,
            34,
        )?;
        add_button(&footer, &add);

        let (palette, _) = group(false, 8)?;
        let search = textfield_create(Some(&mut SearchEntry::new()))?;
        search.set_font_list(Some(&CefString::from(UI_FONT)));
        search.set_placeholder_text(Some(&CefString::from(
            "Rechercher dans les onglets, favoris et historique",
        )));
        search.set_accessible_name(Some(&CefString::from("Recherche et commandes")));
        palette.add_child_view(Some(&mut View::from(&search)));
        let mut actions = Vec::new();
        action_row(
            &palette,
            &[
                ("Nouvel espace", Action::NewWorkspace),
                ("Déplacer au suivant", Action::MoveWorkspace),
                ("Renommer", Action::Rename),
                ("Épingler", Action::Pin),
                ("Rouvrir", Action::Reopen),
            ],
            &mut actions,
        )?;
        action_row(
            &palette,
            &[
                ("Espace ‹", Action::WorkspaceEarlier),
                ("Espace ›", Action::WorkspaceLater),
                ("Onglet ↑", Action::TabEarlier),
                ("Onglet ↓", Action::TabLater),
            ],
            &mut actions,
        )?;
        let mut slots = Vec::new();
        for _ in 0..RESULT_LIMIT {
            let target = Rc::new(RefCell::new(None));
            let slot = button("", ButtonAction::Search(Rc::clone(&target)))?;
            slot.set_horizontal_alignment(HorizontalAlignment::LEFT);
            slot.set_visible(0);
            add_button(&palette, &slot);
            slots.push((slot, target));
        }
        palette.set_visible(0);
        Some(Self {
            footer,
            palette,
            search,
            workspaces,
            slots,
            rendered: RefCell::default(),
            dots: RefCell::default(),
            query: RefCell::default(),
            actions,
            downloads,
            add,
        })
    }

    pub fn theme(&self, colors: &Palette) {
        set_icon(
            &self.downloads,
            Icon::Download,
            17.0,
            (34, 34),
            8.0,
            colors,
            colors.muted,
        );
        set_icon(
            &self.add,
            Icon::Add,
            16.0,
            (34, 34),
            8.0,
            colors,
            colors.muted,
        );
        self.dots.take();
        self.search.set_background_color(colors.field);
        for button in self
            .actions
            .iter()
            .chain(self.slots.iter().map(|(slot, _)| slot))
        {
            colors.button(button);
        }
    }

    pub fn toggle(&self, initial: &str) -> bool {
        let open = self.palette.is_visible() == 0;
        self.palette.set_visible(i32::from(open));
        if open {
            self.open(initial);
        }
        open
    }

    pub fn open(&self, text: &str) {
        self.palette.set_visible(1);
        self.search.set_text(Some(&CefString::from(text)));
        self.query.replace(text.to_owned());
        self.search.request_focus();
        let end = text.encode_utf16().count() as u32;
        self.search
            .select_range(Some(&Range { from: end, to: end }));
    }

    pub fn set_query(&self, query: String) {
        self.query.replace(query);
    }

    pub fn update(&self, session: &Session, theme: Theme, colors: &Palette) {
        self.update_dots(session, theme, colors);
        if self.palette.is_visible() == 0 {
            return;
        }
        let entries = results(session, &self.query.borrow());
        if *self.rendered.borrow() == entries {
            return;
        }
        for (index, (button, target)) in self.slots.iter().enumerate() {
            let entry = entries.get(index);
            button.set_visible(i32::from(entry.is_some()));
            target.replace(entry.map(|entry| entry.action.clone()));
            if let Some(entry) = entry {
                label(button, &entry.label, &entry.label);
            }
        }
        self.rendered.replace(entries);
    }

    fn update_dots(&self, session: &Session, theme: Theme, colors: &Palette) {
        let current = session.current_workspace();
        let names: Vec<_> = session
            .workspaces
            .iter()
            .map(|w| (w.id, w.name.clone()))
            .collect();
        let look = Some((current, names));
        if *self.dots.borrow() == look {
            return;
        }
        // Six workspaces still fit between the two footer buttons.
        let width = if session.workspaces.len() < MAX_WORKSPACES {
            34
        } else {
            30
        };
        for (index, dot) in self.workspaces.iter().enumerate() {
            let workspace = session.workspaces.get(index);
            dot.set_target(workspace.map(|w| w.id));
            dot.button.set_visible(i32::from(workspace.is_some()));
            let Some(workspace) = workspace else { continue };
            let active = workspace.id == current;
            bare(&dot.button, width, 30);
            let color = workspace_dot(theme, workspace.id);
            art::set_states(&dot.button, colors.controls(), |fill| {
                art::dot((width, 30), active, color, colors.ring, fill)
            });
            let name = format!(
                "Espace {}{}",
                workspace.name,
                if active { " (actif)" } else { "" }
            );
            label(&dot.button, "", &name);
            dot.button
                .set_tooltip_text(Some(&CefString::from(name.as_str())));
        }
        self.dots.replace(look);
    }

    pub fn first(&self, session: &Session, query: &str) -> Option<ResultAction> {
        results(session, query)
            .into_iter()
            .next()
            .map(|entry| entry.action)
    }
}

fn results(session: &Session, query: &str) -> Vec<SearchResult> {
    let query = query.trim().to_lowercase();
    let matches = |title: &str, url: &str| {
        title.to_lowercase().contains(&query) || url.to_lowercase().contains(&query)
    };
    let name = |title: &str, url: &str| {
        crate::core::clean_label(if title.is_empty() { url } else { title }, 92)
    };
    let mut entries = Vec::new();
    if !query.starts_with("favoris:") && !query.starts_with("historique:") {
        entries.extend(
            session
                .tabs
                .iter()
                .filter(|t| matches(&t.title, &t.url))
                .take(RESULT_LIMIT)
                .map(|t| SearchResult {
                    label: format!("Onglet · {}", name(&t.title, &t.url)),
                    action: ResultAction::Select(t.id),
                }),
        );
    }
    let sections = [
        ("favoris:", "Favori", &session.favorites),
        ("historique:", "Historique", &session.history),
    ];
    for (prefix, section, records) in sections {
        let filter = query.strip_prefix(prefix).map(str::trim).unwrap_or(&query);
        if sections
            .iter()
            .any(|(prefix, _, _)| query.starts_with(prefix))
            && !query.starts_with(prefix)
        {
            continue;
        }
        entries.extend(
            records
                .iter()
                .filter(|p| {
                    p.title.to_lowercase().contains(filter) || p.url.to_lowercase().contains(filter)
                })
                .take(RESULT_LIMIT.saturating_sub(entries.len()))
                .map(|p| SearchResult {
                    label: format!("{section} · {}", name(&p.title, &p.url)),
                    action: ResultAction::Open(p.url.clone()),
                }),
        );
    }
    entries
}
