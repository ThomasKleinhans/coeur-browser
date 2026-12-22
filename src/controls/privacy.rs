use super::*;
use crate::core::Answer;

/// Question from the selected page, above its content and outside its reach.
pub(super) struct PermissionBar {
    pub panel: Panel,
    text: LabelButton,
    buttons: [LabelButton; 3],
}

impl PermissionBar {
    pub fn install() -> Option<Self> {
        let (panel, layout) = group(true, 8)?;
        let text = readout("Permission request")?;
        let mut view = View::from(&text);
        panel.add_child_view(Some(&mut view));
        layout.set_flex_for_view(Some(&mut view), 1);
        let answer = |name, answer| button(name, ButtonAction::Fixed(Action::Permission(answer)));
        let buttons = [
            answer("Allow", Answer::Allow)?,
            answer("Block", Answer::Block)?,
            answer("Not now", Answer::Dismiss)?,
        ];
        for button in &buttons {
            add_button(&panel, button);
        }
        panel.set_visible(0);
        Some(Self {
            panel,
            text,
            buttons,
        })
    }

    pub fn theme(&self, colors: &Palette) {
        self.text.set_text_color(ButtonState::DISABLED, colors.text);
        for button in &self.buttons {
            colors.button(button);
        }
    }

    pub fn update(&self, question: Option<&str>) {
        self.panel.set_visible(i32::from(question.is_some()));
        let question = question.unwrap_or_default();
        if CefString::from(&self.text.text()).to_string() != question {
            label(&self.text, question, question);
        }
    }
}

/// Rows of the settings panel about the current site and stored data.
pub(super) struct PrivacySettings {
    pub panel: Panel,
    site: LabelButton,
    erase: LabelButton,
    buttons: Vec<LabelButton>,
    confirming: Cell<Option<bool>>,
}

impl PrivacySettings {
    pub fn install() -> Option<Self> {
        let (panel, _) = group(false, 0)?;
        let site = readout("Site permissions")?;
        add_button(&panel, &site);
        let (row, _) = group(true, 0)?;
        let reset = button(
            "Reset site permissions",
            ButtonAction::Fixed(Action::ResetSite),
        )?;
        let history = button("Erase history", ButtonAction::Fixed(Action::EraseHistory))?;
        let erase = button("", ButtonAction::Fixed(Action::EraseData))?;
        for button in [&reset, &history, &erase] {
            add_button(&row, button);
        }
        add_panel(&panel, &row);
        Some(Self {
            panel,
            site,
            erase: erase.clone(),
            buttons: vec![reset, history, erase],
            confirming: Cell::new(None),
        })
    }

    pub fn theme(&self, colors: &Palette) {
        self.site.set_text_color(ButtonState::DISABLED, colors.text);
        for button in &self.buttons {
            colors.button(button);
        }
    }

    pub fn update(&self, site: &str, confirming: bool) {
        if CefString::from(&self.site.text()).to_string() != site {
            label(&self.site, site, site);
        }
        if self.confirming.replace(Some(confirming)) != Some(confirming) {
            let name = if confirming {
                "Confirm: erase history, cookies and site data"
            } else {
                "Erase browsing data"
            };
            label(&self.erase, name, name);
        }
    }
}
