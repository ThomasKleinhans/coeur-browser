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
    ads: LabelButton,
    allow_ads: LabelButton,
    blocking: LabelButton,
    ads_shown: Cell<Option<(u32, bool, bool)>>,
}

impl PrivacySettings {
    pub fn install() -> Option<Self> {
        let (panel, _) = group(false, 0)?;
        let site = readout("Site permissions")?;
        add_button(&panel, &site);
        let ads = readout("Ads and trackers")?;
        let allow_ads = button("", ButtonAction::Fixed(Action::AllowAds))?;
        let blocking = button("", ButtonAction::Fixed(Action::ToggleBlocking))?;
        let (ads_row, _) = group(true, 0)?;
        add_button(&ads_row, &allow_ads);
        add_button(&ads_row, &blocking);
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
        add_button(&panel, &ads);
        add_panel(&panel, &ads_row);
        Some(Self {
            panel,
            site,
            erase: erase.clone(),
            buttons: vec![reset, history, erase, allow_ads.clone(), blocking.clone()],
            confirming: Cell::new(None),
            ads,
            allow_ads,
            blocking,
            ads_shown: Cell::new(None),
        })
    }

    pub fn theme(&self, colors: &Palette) {
        for text in [&self.site, &self.ads] {
            text.set_text_color(ButtonState::DISABLED, colors.text);
        }
        for button in &self.buttons {
            colors.button(button);
        }
    }

    pub fn update_ads(&self, blocked: u32, allowed: bool, off: bool) {
        let shown = Some((blocked, allowed, off));
        if self.ads_shown.replace(shown) == shown {
            return;
        }
        let text = match (off, allowed, blocked) {
            (true, ..) => "Ad and tracker blocking is off".to_owned(),
            (_, true, _) => "Ads and trackers are allowed on this site".to_owned(),
            (.., 1) => "1 ad or tracker request blocked on this page".to_owned(),
            (.., n) => format!("{n} ad and tracker requests blocked on this page"),
        };
        label(&self.ads, &text, &text);
        let site = if allowed {
            "Block ads on this site"
        } else {
            "Allow ads on this site"
        };
        label(&self.allow_ads, site, site);
        self.allow_ads.set_enabled(i32::from(!off));
        let all = if off {
            "Turn ad blocking on"
        } else {
            "Turn ad blocking off"
        };
        label(&self.blocking, all, all);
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
