use cef::{ButtonState, ImplLabelButton, ImplWindow, LabelButton, Window, sys::cef_color_id_t::*};

use crate::core::Theme;

pub(super) const UI_FONT: &str = "Segoe UI, 13px";
pub(super) const PADDING: i32 = 8;
pub(super) const GAP: i32 = 4;
pub(super) const SIDEBAR_ITEM_WIDTH: i32 = 222;
pub(super) const TAB_HEIGHT: i32 = 32;

pub(super) struct Palette {
    base: u32,
    pub sidebar: u32,
    pub field: u32,
    pub text: u32,
    muted: u32,
    accent: u32,
    pub selected: u32,
}

impl Palette {
    pub fn of(theme: Theme) -> Self {
        match theme {
            Theme::Light => Self {
                base: 0xfff6f9f8,
                sidebar: 0xffe6f1ed,
                field: 0xffffffff,
                text: 0xff182f2a,
                muted: 0xff486058,
                accent: 0xff08735b,
                selected: 0xffc7e6da,
            },
            Theme::Dark => Self {
                base: 0xff291b20,
                sidebar: 0xff2a1b20,
                field: 0xff38292e,
                text: 0xfff2dfe4,
                muted: 0xffbd99a3,
                accent: 0xffdf8fa9,
                selected: 0xff49383e,
            },
        }
    }

    pub fn button(&self, button: &LabelButton) {
        for state in [
            ButtonState::NORMAL,
            ButtonState::HOVERED,
            ButtonState::PRESSED,
        ] {
            button.set_text_color(state, self.text);
        }
        button.set_text_color(ButtonState::DISABLED, self.muted);
    }

    pub fn install(&self, window: &Window) {
        for (key, color) in [
            (CEF_ColorPrimaryBackground, self.base),
            (CEF_ColorPrimaryForeground, self.text),
            (CEF_ColorSecondaryForeground, self.muted),
            (CEF_ColorButtonForeground, self.text),
            (CEF_ColorTextfieldForeground, self.text),
            (CEF_ColorTextfieldForegroundPlaceholder, self.muted),
            (CEF_ColorTextfieldBackground, self.field),
            (CEF_ColorFocusableBorderFocused, self.accent),
            (CEF_ColorTextfieldSelectionBackground, self.selected),
            (CEF_ColorTextfieldSelectionForeground, self.text),
        ] {
            window.set_theme_color(key as i32, color);
        }
        window.theme_changed();
    }
}

pub(super) fn page_start(index: usize, count: usize) -> usize {
    index / count * count
}

// A URL scheme is not a certificate, trust or permission verdict.
pub(super) fn scheme_label(url: &str, loading: bool) -> &'static str {
    if loading {
        "Loading"
    } else if url.starts_with("https://") {
        "HTTPS"
    } else if url.starts_with("http://") {
        "HTTP"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_pages_cover_the_active_index() {
        for (index, first) in [(0, 0), (6, 0), (7, 7), (49, 49), (100, 98)] {
            assert_eq!(page_start(index, 7), first);
        }
    }

    #[test]
    fn scheme_indicator_remains_neutral() {
        assert_eq!(scheme_label("https://example.com/", true), "Loading");
        assert_eq!(scheme_label("https://example.com/", false), "HTTPS");
        assert_eq!(scheme_label("http://example.com/", false), "HTTP");
        assert_eq!(scheme_label("about:blank", false), "");
    }
}
