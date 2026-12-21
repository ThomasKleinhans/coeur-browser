use super::*;
use crate::core::{Id, MAX_WORKSPACES, Session};

const RESULT_LIMIT: usize = 6;
const WORKSPACE_COLORS: [u32; MAX_WORKSPACES] = [
    0xff8f98f5, 0xff77c7a2, 0xffdd8aa1, 0xffe6bc82, 0xff9faced, 0xffbb95d1,
];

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

pub(super) struct Productivity {
    pub footer: Panel,
    pub palette: Panel,
    search: Textfield,
    workspaces: Vec<TabButton>,
    workspace_name: LabelButton,
    slots: Vec<(LabelButton, Rc<RefCell<Option<ResultAction>>>)>,
    rendered: RefCell<Vec<SearchResult>>,
    query: RefCell<String>,
    actions: Vec<LabelButton>,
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
        let (footer, _) = group(false, 0)?;
        let workspace_name = readout("Espace actif")?;
        add_button(&footer, &workspace_name);
        let (dots, layout) = group(true, 0)?;
        let downloads = button("↓", ButtonAction::Readout)?;
        label(&downloads, "↓", "Téléchargements · indisponible");
        downloads.set_tooltip_text(Some(&CefString::from("Téléchargements · indisponible")));
        downloads.set_enabled(0);
        add_button(&dots, &downloads);
        let mut workspaces = Vec::new();
        for _ in 0..MAX_WORKSPACES {
            let dot = TabButton::workspace()?;
            dot.button.set_maximum_size(Some(&Size {
                width: 27,
                height: 30,
            }));
            add_button(&dots, &dot.button);
            workspaces.push(dot);
        }
        let add = button("+", ButtonAction::Fixed(Action::NewWorkspace))?;
        label(&add, "+", "Nouvel espace");
        let spacer = panel_create(None)?;
        let mut space = View::from(&spacer);
        dots.add_child_view(Some(&mut space));
        layout.set_flex_for_view(Some(&mut space), 1);
        add_button(&dots, &add);
        footer.add_child_view(Some(&mut View::from(&dots)));

        let (palette, _) = group(false, PADDING)?;
        let search = textfield_create(Some(&mut SearchEntry::new()))?;
        search.set_font_list(Some(&CefString::from(UI_FONT)));
        search.set_placeholder_text(Some(&CefString::from(
            "Rechercher dans les onglets, favoris et historique",
        )));
        search.set_accessible_name(Some(&CefString::from("Recherche et commandes")));
        palette.add_child_view(Some(&mut View::from(&search)));
        let mut actions = vec![add, downloads];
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
            workspace_name,
            slots,
            rendered: RefCell::default(),
            query: RefCell::default(),
            actions,
        })
    }

    pub fn theme(&self, colors: &Palette) {
        self.search.set_background_color(colors.field);
        self.workspace_name
            .set_text_color(ButtonState::DISABLED, colors.text);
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

    pub fn update(&self, session: &Session) {
        let current = session.current_workspace();
        for (index, button) in self.workspaces.iter().enumerate() {
            let workspace = session.workspaces.get(index);
            button.set_target(workspace.map(|w| w.id));
            button.button.set_visible(i32::from(workspace.is_some()));
            if let Some(workspace) = workspace {
                let active = workspace.id == current;
                let glyph = if active { "◉" } else { "●" };
                label(
                    &button.button,
                    glyph,
                    &format!("{}{}", workspace.name, if active { " · actif" } else { "" }),
                );
                for state in [
                    ButtonState::NORMAL,
                    ButtonState::HOVERED,
                    ButtonState::PRESSED,
                ] {
                    button.button.set_text_color(state, WORKSPACE_COLORS[index]);
                }
                button
                    .button
                    .set_tooltip_text(Some(&CefString::from(workspace.name.as_str())));
                if active {
                    label(
                        &self.workspace_name,
                        &workspace.name,
                        &format!("Espace actif : {}", workspace.name),
                    );
                }
            }
        }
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
