use cef::{ButtonState, ImplLabelButton, ImplWindow, LabelButton, Window, sys::cef_color_id_t::*};
use url::Url;

use super::art::{Fills, Icon};
use crate::core::{Id, MAX_WORKSPACES, Theme, clean_label};

// Text sizes are whole pixels in CEF. 14px is the Windows 11 body size and the
// closest match for the 13.5px labels of the reference design.
pub(super) const UI_FONT: &str = "Segoe UI Variable Text, Segoe UI, 14px";
pub(super) const UI_FONT_MEDIUM: &str = "Segoe UI Variable Text, Segoe UI, Medium 14px";
pub(super) const SIDEBAR_WIDTH: i32 = 274;
pub(super) const ROW_WIDTH: i32 = 262;
pub(super) const ROW_HEIGHT: i32 = 36;
pub(super) const ROW_GAP: i32 = 2;
pub(super) const BAR_HEIGHT: i32 = 40;
pub(super) const PAGE_RADIUS: i32 = 10;
pub(super) const ADDRESS_WIDTH: i32 = 560;
pub(super) const ADDRESS_HEIGHT: i32 = 30;
pub(super) const MAX_ROWS: usize = 28;
const SITE_LIMIT: usize = 40;

const CLEAR: u32 = 0;
const WHITE: u32 = 0xffffffff;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub dark: bool,
    pub ground: u32,
    pub text: u32,
    pub muted: u32,
    pub focus: u32,
    pub star: u32,
    /// Divider between page actions and window commands.
    pub line: u32,
    /// Opaque outline around the page.
    pub outline: u32,
    pub row_hover: u32,
    pub selected: u32,
    pub selected_edge: u32,
    pub tile: u32,
    pub tile_selected: u32,
    pub control_hover: u32,
    pub control_pressed: u32,
    pub caption_hover: u32,
    /// Opaque because a native text field paints over it.
    pub field: u32,
    pub field_hover: u32,
    pub ring: u32,
}

// Ground, text, muted text and indicator of each workspace. The first three
// rows of each theme come from the reference design; the light green and
// pink indicators are slightly darker to keep a 3:1 contrast.
const DARK: [[u32; 4]; MAX_WORKSPACES] = [
    [0xff1d2033, 0xffe4e7f8, 0xffa7aed6, 0xff8393f2],
    [0xff19241c, 0xffddebe0, 0xff9cbba4, 0xff6dc287],
    [0xff2a1a20, 0xfff3dee3, 0xffcfa1ad, 0xffe7819a],
    [0xff282016, 0xfff3e8d7, 0xffc9b08a, 0xffe0ae63],
    [0xff152528, 0xffd9ecef, 0xff93b9c0, 0xff62b9c4],
    [0xff251c31, 0xffece2f7, 0xffb9a4d2, 0xffb58be0],
];
const LIGHT: [[u32; 4]; MAX_WORKSPACES] = [
    [0xffcbd3f0, 0xff1a1f3d, 0xff3a426e, 0xff4c5fc9],
    [0xffcfdcca, 0xff17281c, 0xff33503b, 0xff3a8551],
    [0xffebd0d3, 0xff3a1a22, 0xff6a3442, 0xffbb556b],
    [0xffecdcbf, 0xff33240e, 0xff614a24, 0xffa06c1c],
    [0xffc6dfe2, 0xff12292d, 0xff2c5058, 0xff2b7f8b],
    [0xffdccfeb, 0xff29193a, 0xff533b6c, 0xff8450b8],
];

const fn white(alpha: u32) -> u32 {
    (alpha << 24) | 0x00ffffff
}

/// Composites `over` on an opaque color.
pub(super) fn blend(under: u32, over: u32) -> u32 {
    let alpha = over >> 24;
    let mut out = 0xff000000;
    for shift in [0, 8, 16] {
        let (u, o) = ((under >> shift) & 255, (over >> shift) & 255);
        out |= ((o * alpha + u * (255 - alpha) + 127) / 255) << shift;
    }
    out
}

/// Workspace IDs are stable, so a workspace keeps its color when reordered.
pub(super) fn workspace_dot(theme: Theme, workspace: Id) -> u32 {
    tones(theme, workspace)[3]
}

fn tones(theme: Theme, workspace: Id) -> [u32; 4] {
    let index = (workspace % MAX_WORKSPACES as Id) as usize;
    match theme {
        Theme::Dark => DARK[index],
        Theme::Light => LIGHT[index],
    }
}

impl Palette {
    pub fn of(theme: Theme, workspace: Id) -> Self {
        let [ground, text, muted, _] = tones(theme, workspace);
        let common = Self {
            dark: true,
            ground,
            text,
            muted,
            focus: 0xff8fb0ff,
            star: 0xfff2c14e,
            line: white(31),
            outline: blend(ground, white(18)),
            row_hover: white(15),
            selected: white(28),
            selected_edge: white(18),
            tile: white(15),
            tile_selected: white(41),
            control_hover: white(23),
            control_pressed: white(36),
            caption_hover: white(20),
            field: blend(ground, white(18)),
            field_hover: blend(ground, white(28)),
            ring: white(46),
        };
        match theme {
            Theme::Dark => common,
            Theme::Light => Self {
                dark: false,
                focus: 0xff1b4dd8,
                star: 0xff8a5a00,
                line: (41 << 24) | (text & 0x00ffffff),
                outline: blend(ground, (31 << 24) | (text & 0x00ffffff)),
                row_hover: white(102),
                selected: white(219),
                selected_edge: CLEAR,
                tile: white(102),
                tile_selected: white(235),
                control_hover: white(115),
                control_pressed: white(166),
                caption_hover: white(115),
                field: blend(ground, white(128)),
                field_hover: blend(ground, white(166)),
                ring: white(191),
                ..common
            },
        }
    }

    pub fn controls(&self) -> Fills {
        Fills {
            rest: CLEAR,
            hover: self.control_hover,
            pressed: self.control_pressed,
        }
    }

    /// Unavailable icons keep their color at 45% opacity.
    pub fn disabled(&self) -> u32 {
        (115 << 24) | (self.text & 0x00ffffff)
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
            (CEF_ColorPrimaryBackground, self.ground),
            (CEF_ColorPrimaryForeground, self.text),
            (CEF_ColorSecondaryForeground, self.muted),
            (CEF_ColorButtonForeground, self.text),
            (CEF_ColorTextfieldForeground, self.text),
            (CEF_ColorTextfieldForegroundPlaceholder, self.muted),
            (CEF_ColorTextfieldBackground, self.field),
            (CEF_ColorTextfieldOutline, self.field),
            (CEF_ColorFocusableBorderFocused, self.focus),
            (CEF_ColorTextfieldSelectionBackground, self.focus),
            (
                CEF_ColorTextfieldSelectionForeground,
                if self.dark { 0xff10131f } else { WHITE },
            ),
            (CEF_ColorMenuBackground, self.field),
            (CEF_ColorMenuBorder, self.outline),
            (CEF_ColorMenuSeparator, blend(self.field, self.line)),
            (CEF_ColorMenuItemForeground, self.text),
            (CEF_ColorMenuItemForegroundSecondary, self.muted),
            (CEF_ColorMenuItemForegroundDisabled, self.muted),
            (CEF_ColorMenuItemForegroundSelected, self.text),
            (
                CEF_ColorMenuItemBackgroundSelected,
                blend(self.field, self.control_hover),
            ),
        ] {
            window.set_theme_color(key as i32, color);
        }
        window.theme_changed();
    }
}

pub(super) fn page_start(index: usize, count: usize) -> usize {
    index / count * count
}

/// Rows that fit between the fixed parts of the sidebar. The pager takes one
/// row when the tabs do not all fit.
pub(super) fn row_capacity(window_height: i32, tabs: usize) -> usize {
    let fixed = 6 + BAR_HEIGHT + 14 + 52 + 14 + ROW_HEIGHT + 14 + BAR_HEIGHT + 10;
    let rows = ((window_height - fixed) / (ROW_HEIGHT + ROW_GAP)).max(2) as usize;
    if tabs <= rows.min(MAX_ROWS) {
        rows.min(MAX_ROWS)
    } else {
        (rows - 1).min(MAX_ROWS)
    }
}

pub(super) fn address_width(window_width: i32, compact: bool) -> i32 {
    let left = if compact { 8 + 142 } else { SIDEBAR_WIDTH + 8 } + 2;
    let actions = 66 + 13 + 3 * 46;
    // Always leave a strip that can move the window.
    (window_width - left - actions - 24).clamp(120, ADDRESS_WIDTH)
}

/// Host shown next to the page title. Long hosts keep their end, the part that
/// identifies who controls the page.
pub(crate) fn site(url: &str) -> String {
    let Ok(url) = Url::parse(url) else {
        return String::new();
    };
    let Some(host) = url.host_str() else {
        return String::new();
    };
    let host = host.strip_prefix("www.").unwrap_or(host);
    let site = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let length = site.chars().count();
    if length <= SITE_LIMIT {
        site
    } else {
        let tail: String = site.chars().skip(length - SITE_LIMIT + 1).collect();
        format!("…{tail}")
    }
}

pub(super) fn initial(site: &str) -> String {
    site.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "•".to_owned(), |c| c.to_uppercase().collect())
}

/// Site color from the reference design, stable for a given host.
pub(super) fn site_color(site: &str) -> u32 {
    const COLORS: [u32; 10] = [
        0xff2b4a7e, 0xff6a3a1e, 0xff3a6636, 0xff62489a, 0xff2d6585, 0xff8a3550, 0xff2b6b66,
        0xff9c4122, 0xff7f3a84, 0xff35559a,
    ];
    let hash = site.bytes().fold(0x811c9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x01000193)
    });
    COLORS[hash as usize % COLORS.len()]
}

/// Icon and accent of a favourite whose host names a common service.
pub(super) fn service(site: &str) -> Option<(Icon, u32)> {
    let named = |names: &[&str]| site.split('.').any(|part| names.contains(&part));
    if named(&["mail", "gmail", "webmail", "outlook", "courrier"]) {
        Some((Icon::Mail, 0xff2c55a8))
    } else if named(&["calendar", "calendrier", "agenda"]) {
        Some((Icon::Calendar, 0xffa0442a))
    } else if named(&["music", "musique", "spotify", "deezer", "soundcloud"]) {
        Some((Icon::Music, 0xff6a3f9a))
    } else if named(&["notes", "keep", "notion"]) {
        Some((Icon::Notes, 0xff2f6a55))
    } else {
        None
    }
}

/// Accents are lightened on dark grounds, as in the reference design.
pub(super) fn tint(accent: u32, dark: bool) -> u32 {
    if dark {
        blend(accent, white(115))
    } else {
        accent
    }
}

pub(super) fn page_title(title: &str) -> String {
    clean_label(title, 160)
}

// A URL scheme is not a certificate, trust or permission verdict.
pub(super) fn scheme_label(url: &str) -> &'static str {
    if url.starts_with("https://") {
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

    fn contrast(a: u32, b: u32) -> f64 {
        let luminance = |color: u32| {
            [(16, 0.2126), (8, 0.7152), (0, 0.0722)]
                .map(|(shift, weight)| {
                    let c = f64::from((color >> shift) & 255) / 255.0;
                    weight
                        * if c <= 0.04045 {
                            c / 12.92
                        } else {
                            ((c + 0.055) / 1.055).powf(2.4)
                        }
                })
                .iter()
                .sum::<f64>()
        };
        let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_workspace_palette_meets_wcag_aa() {
        for theme in [Theme::Dark, Theme::Light] {
            for workspace in 0..MAX_WORKSPACES as Id {
                let p = Palette::of(theme, workspace);
                for (name, color, surface, minimum) in [
                    ("text", p.text, p.ground, 4.5),
                    (
                        "text on selection",
                        p.text,
                        blend(p.ground, p.selected),
                        4.5,
                    ),
                    ("text on hover", p.text, blend(p.ground, p.row_hover), 4.5),
                    ("muted", p.muted, p.ground, 4.5),
                    ("muted on hover", p.muted, blend(p.ground, p.row_hover), 4.5),
                    ("muted in field", p.muted, p.field, 4.5),
                    ("muted in hovered field", p.muted, p.field_hover, 4.5),
                    ("focus", p.focus, p.ground, 3.0),
                    ("star", p.star, p.ground, 3.0),
                    ("dot", workspace_dot(theme, workspace), p.ground, 3.0),
                ] {
                    let ratio = contrast(color, surface);
                    assert!(ratio >= minimum, "{theme:?} {workspace} {name}: {ratio:.2}");
                }
            }
        }
    }

    #[test]
    fn site_badges_keep_white_letters_readable() {
        for host in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"] {
            assert!(contrast(site_color(host), WHITE) >= 4.5);
        }
    }

    #[test]
    fn sidebar_pages_cover_the_active_index() {
        for (index, first) in [(0, 0), (6, 0), (7, 7), (49, 49), (100, 98)] {
            assert_eq!(page_start(index, 7), first);
        }
    }

    #[test]
    fn rows_fill_the_sidebar_and_reserve_the_pager() {
        assert_eq!(row_capacity(760, 3), 14);
        assert_eq!(row_capacity(760, 15), 13);
        assert_eq!(row_capacity(470, 50), 5);
        assert_eq!(row_capacity(100, 50), 1);
        assert_eq!(row_capacity(4000, 500), MAX_ROWS);
    }

    #[test]
    fn address_leaves_room_for_window_commands() {
        assert_eq!(address_width(1100, false), 560);
        assert_eq!(address_width(900, false), 375);
        assert_eq!(address_width(900, true), 507);
        assert_eq!(address_width(3000, true), 560);
    }

    #[test]
    fn site_keeps_the_end_of_long_hosts() {
        assert_eq!(site("https://www.example.com/a?b"), "example.com");
        assert_eq!(site("http://127.0.0.1:8000/x"), "127.0.0.1:8000");
        assert_eq!(site("about:blank"), "");
        let long = site(&format!("https://bank.com.{}.evil.test/", "a".repeat(50)));
        assert!(long.starts_with('…') && long.ends_with(".evil.test"));
        assert_eq!(long.chars().count(), SITE_LIMIT);
        assert_eq!(initial("interfaces.blog"), "I");
        assert_eq!(initial(""), "•");
    }

    #[test]
    fn scheme_indicator_remains_neutral() {
        assert_eq!(scheme_label("https://example.com/"), "HTTPS");
        assert_eq!(scheme_label("http://example.com/"), "HTTP");
        assert_eq!(scheme_label("about:blank"), "");
    }
}
