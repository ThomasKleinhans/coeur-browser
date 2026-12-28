//! Native menus: right click on a tab and short lists of values.
use super::*;
use crate::core::{Id, Session, Tab, TabAct};

/// First identifier of the entries. Lower ones belong to the toolkit.
const FIRST: i32 = 2000;

pub(super) enum Entry {
    Line {
        label: String,
        command: Command,
        /// None when the entry has no state.
        checked: Option<bool>,
        /// Shortcut shown for this command.
        keys: Option<Command>,
        enabled: bool,
    },
    Sub(&'static str, Vec<Entry>),
    Separator,
}

impl Entry {
    fn new(label: impl Into<String>, command: Command) -> Self {
        Self::Line {
            label: label.into(),
            command,
            checked: None,
            keys: None,
            enabled: true,
        }
    }

    fn with_keys(self, shown: Command) -> Self {
        match self {
            Self::Line {
                label,
                command,
                checked,
                enabled,
                ..
            } => Self::Line {
                label,
                command,
                checked,
                keys: Some(shown),
                enabled,
            },
            other => other,
        }
    }

    fn state(self, on: Option<bool>, usable: bool) -> Self {
        match self {
            Self::Line {
                label,
                command,
                keys,
                ..
            } => Self::Line {
                label,
                command,
                checked: on,
                keys,
                enabled: usable,
            },
            other => other,
        }
    }
}

wrap_menu_model_delegate! {
    struct Run { commands: Rc<RefCell<Vec<Command>>> }
    impl MenuModelDelegate {
        fn execute_command(&self, _menu: Option<&mut MenuModel>, id: i32, _flags: EventFlags) {
            let index = id.checked_sub(FIRST).and_then(|index| usize::try_from(index).ok());
            if let Some(chosen) = index.and_then(|index| self.commands.borrow().get(index).cloned()) {
                command(chosen);
            }
        }
    }
}

fn fill(menu: &MenuModel, entries: Vec<Entry>, commands: &Rc<RefCell<Vec<Command>>>) {
    for entry in entries {
        match entry {
            Entry::Separator => {
                menu.add_separator();
            }
            Entry::Sub(name, entries) => {
                commands.borrow_mut().push(Command::Dismiss);
                let id = FIRST + commands.borrow().len() as i32 - 1;
                if let Some(sub) = menu.add_sub_menu(id, Some(&CefString::from(name))) {
                    fill(&sub, entries, commands);
                }
            }
            Entry::Line {
                label,
                command,
                checked,
                keys,
                enabled,
            } => {
                commands.borrow_mut().push(command);
                let id = FIRST + commands.borrow().len() as i32 - 1;
                let label = CefString::from(label.as_str());
                match checked {
                    Some(on) => {
                        menu.add_check_item(id, Some(&label));
                        menu.set_checked(id, i32::from(on));
                    }
                    None => {
                        menu.add_item(id, Some(&label));
                    }
                }
                menu.set_enabled(id, i32::from(enabled));
                // Shown next to the label. The window handles the keys.
                if let Some(keys) = keys.and_then(|command| shortcut_for(&command)) {
                    menu.set_accelerator(
                        id,
                        keys.key,
                        i32::from(keys.shift),
                        i32::from(keys.ctrl),
                        i32::from(keys.alt),
                    );
                }
            }
        }
    }
}

pub(super) fn show(
    window: &Window,
    entries: Vec<Entry>,
    point: Point,
    anchor: MenuAnchorPosition,
) -> Option<()> {
    let commands = Rc::new(RefCell::new(Vec::new()));
    let menu = menu_model_create(Some(&mut Run::new(commands.clone())))?;
    fill(&menu, entries, &commands);
    window.show_menu(Some(&mut menu.clone()), Some(&point), anchor);
    Some(())
}

pub(super) fn choices(
    session: &Session,
    desk: Option<&crate::vault::Desk>,
    choice: crate::core::Choice,
) -> Vec<Entry> {
    let (names, current) = screens::choices(session, desk, choice);
    names
        .into_iter()
        .enumerate()
        .map(|(index, name)| {
            Entry::new(name, Command::Chosen(choice, index)).state(Some(index == current), true)
        })
        .collect()
}

/// What can be done with one tab. `sleeping` tabs have nothing left to unload.
pub(super) fn tab(session: &Session, tab: &Tab, sleeping: bool) -> Vec<Entry> {
    let act = |act| Command::Tab(tab.id, act);
    let line = |name: &str, what| Entry::new(name, act(what));
    let known = |name: &str, what| line(name, what).with_keys(Command::Active(what));
    let saved = session.favorite(&tab.url);
    let mut places = vec![
        known("Up", TabAct::Up).state(None, tab.listed()),
        known("Down", TabAct::Down).state(None, tab.listed()),
        Entry::Separator,
    ];
    let others = session
        .workspaces
        .iter()
        .filter(|w| w.id != tab.workspace)
        .map(|w| Entry::new(format!("To {}", w.name), act(TabAct::To(w.id))));
    places.extend(others);
    places.push(
        line("To a new workspace", TabAct::ToNew)
            .state(None, session.workspaces.len() < crate::core::MAX_WORKSPACES),
    );
    let page = !tab.url.is_empty();
    vec![
        line(
            if tab.pinned { "Unpin tab" } else { "Pin tab" },
            TabAct::Pin,
        )
        .state(None, tab.listed()),
        known(
            if saved {
                "Remove from favourites"
            } else {
                "Add to favourites"
            },
            TabAct::Favourite,
        )
        .state(None, page),
        Entry::Sub("Move", places),
        Entry::Separator,
        line("Put to sleep", TabAct::Sleep).state(None, page && !sleeping),
        line("Keep awake", TabAct::KeepAwake).state(Some(tab.protected), page),
        Entry::Separator,
        line("Close tab", TabAct::Close).with_keys(Command::Close),
        Entry::new("Reopen closed tab", Command::Reopen)
            .with_keys(Command::Reopen)
            .state(None, session.recently_closed().next().is_some()),
    ]
}

/// The entries of the menu of one tab, by its ID.
pub(super) fn for_tab(session: &Session, id: Id, sleeping: bool) -> Option<Vec<Entry>> {
    let found = session.tabs.iter().find(|t| t.id == id)?;
    Some(tab(session, found, sleeping))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(entries: &[Entry]) -> Vec<String> {
        entries
            .iter()
            .flat_map(|entry| match entry {
                Entry::Line { label, .. } => vec![label.clone()],
                Entry::Sub(name, entries) => {
                    let mut all = vec![(*name).to_owned()];
                    all.extend(names(entries));
                    all
                }
                Entry::Separator => Vec::new(),
            })
            .collect()
    }

    #[test]
    fn a_tab_can_move_to_the_other_workspaces() {
        let mut session = Session::fresh("https://example.com/");
        session.add_workspace("Work", 1);
        let id = session.active;
        let shown = names(&for_tab(&session, id, false).unwrap());
        assert!(shown.contains(&"To Work".to_owned()));
        assert!(!shown.contains(&"To Personal".to_owned()));
        assert!(for_tab(&session, 99, false).is_none());
    }

    #[test]
    fn exactly_one_value_of_a_setting_is_checked() {
        let session = Session::fresh("https://example.com/");
        for choice in [
            crate::core::Choice::Search,
            crate::core::Choice::Idle,
            crate::core::Choice::Memory,
            crate::core::Choice::Loaded,
        ] {
            let on = choices(&session, None, choice)
                .iter()
                .filter(|e| {
                    matches!(
                        e,
                        Entry::Line {
                            checked: Some(true),
                            ..
                        }
                    )
                })
                .count();
            assert_eq!(on, 1, "{choice:?}");
        }
    }
}
