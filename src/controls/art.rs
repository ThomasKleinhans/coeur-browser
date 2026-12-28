use cef::{
    AlphaType, ButtonState, ColorType, Image, ImplImage, ImplLabelButton, LabelButton, image_create,
};

use super::text_mask::Letter;
use crate::{
    core::Favicon,
    engine::{Pixels, decode_icon},
};
use std::cell::Cell;

const SIDE: usize = 96;
const ICONS: usize = 28;
const MASKS: &[u8; ICONS * SIDE * SIDE] = include_bytes!("../../assets/shell/masks.bin");

/// Order of the SVG files in `assets/shell`, see `tools/render-icons.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Icon {
    Back,
    Calendar,
    Camera,
    Down,
    Up,
    Close,
    Command,
    Download,
    Folder,
    Forward,
    Globe,
    Key,
    Lock,
    Mail,
    Menu,
    Microphone,
    Minus,
    Music,
    Notes,
    Pin,
    Add,
    Private,
    Reload,
    Search,
    Sidebar,
    StarFilled,
    Star,
    Warning,
}

/// Window commands use one-pixel strokes at every display scale.
#[derive(Clone, Copy)]
pub(super) enum Caption {
    Minimize,
    Maximize,
    Restore,
    Close,
}

#[derive(Clone, Copy)]
pub(super) enum Glyph<'a> {
    Icon(Icon),
    Letter(&'a Letter),
}

impl Glyph<'_> {
    fn coverage(self, x: f32, y: f32, size: f32, px: f32) -> f32 {
        match self {
            Self::Icon(icon) => {
                let start = icon as usize * SIDE * SIDE;
                area(&MASKS[start..start + SIDE * SIDE], SIDE, x, y, size, px)
            }
            Self::Letter(letter) => area(&letter.alpha, letter.side, x, y, size, px),
        }
    }
}

/// Averages the mask texels under one output pixel centered on (x, y).
fn area(mask: &[u8], side: usize, x: f32, y: f32, size: f32, px: f32) -> f32 {
    if x + px <= 0.0 || y + px <= 0.0 || x - px >= size || y - px >= size {
        return 0.0;
    }
    let ratio = side as f32 / size;
    let (left, right) = ((x - px / 2.0) * ratio, (x + px / 2.0) * ratio);
    let (top, bottom) = ((y - px / 2.0) * ratio, (y + px / 2.0) * ratio);
    let texels =
        |low: f32, high: f32| low.max(0.0) as usize..(high.max(0.0).ceil() as usize).min(side);
    let mut sum = 0.0;
    for row in texels(top, bottom) {
        let h = (row as f32 + 1.0).min(bottom) - (row as f32).max(top);
        for column in texels(left, right) {
            let w = (column as f32 + 1.0).min(right) - (column as f32).max(left);
            sum += f32::from(mask[row * side + column]) * w * h;
        }
    }
    sum / 255.0 / ((right - left) * (bottom - top))
}

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
}

/// Sets the scale of the display. Images are drawn for this one only, so they
/// have to be drawn again when it changes.
pub(super) fn set_scale(scale: f32) {
    SCALE.set(scale);
}

/// `draw` receives a pixel center and the pixel size, in logical units, and
/// composes premultiplied color.
fn raster(width: i32, height: i32, draw: impl Fn(f32, f32, f32, &mut Pixel)) -> Option<Image> {
    let image = image_create()?;
    let scale = SCALE.get();
    let w = (width as f32 * scale).ceil() as i32;
    let h = (height as f32 * scale).ceil() as i32;
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut pixel = Pixel::default();
            draw(
                (x as f32 + 0.5) / scale,
                (y as f32 + 0.5) / scale,
                1.0 / scale,
                &mut pixel,
            );
            pixels.extend(pixel.0.map(|c| (c * 255.0).round() as u8));
        }
    }
    let added = image.add_bitmap(
        scale,
        w,
        h,
        ColorType::RGBA_8888,
        AlphaType::PREMULTIPLIED,
        Some(&pixels),
    );
    (added != 0).then_some(image)
}

#[derive(Default)]
struct Pixel([f32; 4]);

impl Pixel {
    fn over(&mut self, color: u32, coverage: f32) {
        let [a, r, g, b] = color.to_be_bytes().map(|c| f32::from(c) / 255.0);
        let alpha = a * coverage;
        for (under, over) in self.0.iter_mut().zip([r, g, b, 1.0]) {
            *under = over * alpha + *under * (1.0 - alpha);
        }
    }
}

/// Signed distance to a rounded rectangle, turned into pixel coverage.
fn rounded(x: f32, y: f32, w: f32, h: f32, radius: f32, px: f32) -> f32 {
    let dx = (x - w / 2.0).abs() - (w / 2.0 - radius);
    let dy = (y - h / 2.0).abs() - (h / 2.0 - radius);
    let distance = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
    (0.5 - distance / px).clamp(0.0, 1.0)
}

fn segment(x: f32, y: f32, from: (f32, f32), to: (f32, f32), width: f32, px: f32) -> f32 {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let t = (((x - from.0) * dx + (y - from.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    let distance = (x - from.0 - t * dx).hypot(y - from.1 - t * dy) - width / 2.0;
    (0.5 - distance / px).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Default)]
pub(super) struct Surface {
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub fill: u32,
    /// One-pixel inner outline.
    pub edge: u32,
}

impl Surface {
    fn paint(&self, x: f32, y: f32, px: f32, pixel: &mut Pixel) {
        let (w, h) = (self.width as f32, self.height as f32);
        if self.fill >> 24 == 0 {
            return;
        }
        let outer = rounded(x, y, w, h, self.radius, px);
        pixel.over(self.fill, outer);
        if self.edge >> 24 != 0 {
            let inner = rounded(x - 1.0, y - 1.0, w - 2.0, h - 2.0, self.radius - 1.0, px);
            pixel.over(self.edge, (outer - inner).max(0.0));
        }
    }

    /// Rounds a rectangular panel already painted with `fill`: covers what lies
    /// outside the shape with `ground` and draws the outline.
    pub fn frame(&self, ground: u32) -> Option<Image> {
        let (w, h) = (self.width as f32, self.height as f32);
        raster(self.width, self.height, |x, y, px, pixel| {
            let outer = rounded(x, y, w, h, self.radius, px);
            if self.edge >> 24 != 0 {
                let inner = rounded(x - 1.0, y - 1.0, w - 2.0, h - 2.0, self.radius - 1.0, px);
                pixel.over(self.edge, 1.0 - inner);
            }
            pixel.over(ground, 1.0 - outer);
        })
    }

    pub fn with(&self, glyph: Glyph, size: f32, color: u32) -> Option<Image> {
        let left = (self.width as f32 - size) / 2.0;
        let top = (self.height as f32 - size) / 2.0;
        raster(self.width, self.height, |x, y, px, pixel| {
            self.paint(x, y, px, pixel);
            pixel.over(color, glyph.coverage(x - left, y - top, size, px));
        })
    }
}

/// A leading row image: `size` pixels of artwork after `left`, padded so the
/// native label that follows starts at `width` plus the toolkit spacing.
pub(super) fn leading(
    width: i32,
    left: f32,
    size: f32,
    fill: u32,
    glyph: Glyph,
    glyph_size: f32,
    color: u32,
) -> Option<Image> {
    let inset = (size - glyph_size) / 2.0;
    raster(width, size as i32, |x, y, px, pixel| {
        if fill >> 24 != 0 {
            pixel.over(fill, rounded(x - left, y, size, size, 5.0, px));
        }
        pixel.over(
            color,
            glyph.coverage(x - left - inset, y - inset, glyph_size, px),
        );
    })
}

/// Average of the pixels under one output pixel centered on (x, y), for a
/// picture whose longer side is `size`, centered in a square.
fn sample(icon: &Pixels, x: f32, y: f32, size: f32, px: f32) -> [f32; 4] {
    let (w, h) = (icon.width as f32, icon.height as f32);
    let ratio = w.max(h) / size;
    // A picture smaller than its place is smoothed over a whole pixel.
    let reach = (px * ratio).max(1.0) / 2.0;
    let (x, y) = (
        x * ratio - (h - w).max(0.0) / 2.0,
        y * ratio - (w - h).max(0.0) / 2.0,
    );
    let texels = |center: f32, side: usize| {
        (center - reach).max(0.0) as usize..((center + reach).max(0.0).ceil() as usize).min(side)
    };
    let overlap = |index: usize, center: f32| {
        (index as f32 + 1.0).min(center + reach) - (index as f32).max(center - reach)
    };
    let mut sum = [0.0; 4];
    for row in texels(y, icon.height) {
        for column in texels(x, icon.width) {
            let weight = overlap(row, y) * overlap(column, x);
            let start = (row * icon.width + column) * 4;
            for (sum, value) in sum.iter_mut().zip(&icon.rgba[start..start + 4]) {
                *sum += f32::from(*value) * weight;
            }
        }
    }
    sum.map(|value| value / 255.0 / (4.0 * reach * reach))
}

/// Whether a picture almost disappears on this color, such as a black sign on
/// a dark window.
fn lost(icon: &Pixels, ground: u32) -> bool {
    let light = |r: f32, g: f32, b: f32| 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let [_, r, g, b] = ground.to_be_bytes().map(f32::from);
    let under = light(r, g, b);
    let (mut all, mut seen) = (0.0, 0.0);
    for pixel in icon.rgba.as_chunks::<4>().0 {
        let [r, g, b, a] = [pixel[0], pixel[1], pixel[2], pixel[3]].map(f32::from);
        all += a;
        // The colors are premultiplied, so this is the change on screen. A
        // vivid color shows even when it is as dark as what is under it.
        let vivid = r.max(g).max(b) - r.min(g).min(b);
        if (light(r, g, b) - under * a / 255.0).abs().max(vivid / 2.0) > 40.0 {
            seen += a;
        }
    }
    seen < all * 0.15
}

/// The icon of a site, `size` wide in the middle of its place. One that would
/// not show on `ground` gets a plate under it.
pub(super) fn site(
    icon: &Favicon,
    place: (i32, i32),
    size: f32,
    alpha: u32,
    ground: u32,
) -> Option<Image> {
    let icon = decode_icon(&icon.png)?;
    let [_, _, green, _] = ground.to_be_bytes();
    let plate = lost(&icon, ground).then_some(if green < 128 { 0xfff1f1f4 } else { 0xff2b2a33 });
    let (left, top) = ((place.0 as f32 - size) / 2.0, (place.1 as f32 - size) / 2.0);
    let inset = if plate.is_some() { size / 9.0 } else { 0.0 };
    let alpha = alpha as f32 / 255.0;
    raster(place.0, place.1, |x, y, px, pixel| {
        let (x, y) = (x - left, y - top);
        if let Some(plate) = plate {
            pixel.over(plate, rounded(x, y, size, size, size / 4.5, px));
        }
        let over = sample(&icon, x - inset, y - inset, size - 2.0 * inset, px);
        let left_through = 1.0 - over[3];
        for (under, over) in pixel.0.iter_mut().zip(over) {
            *under = (over + *under * left_through).min(1.0) * alpha;
        }
    })
}

pub(super) fn divider(width: i32, height: i32, color: u32) -> Option<Image> {
    raster(width, height, |x, _, px, pixel| {
        let left = (width / 2) as f32;
        pixel.over(color, rounded(x - left, 0.5, 1.0, 1.0, 0.0, px));
    })
}

pub(super) fn caption(
    kind: Caption,
    width: i32,
    height: i32,
    color: u32,
    fill: u32,
) -> Option<Image> {
    let (left, top) = ((width - 10) as f32 / 2.0, (height - 10) as f32 / 2.0);
    raster(width, height, |x, y, px, pixel| {
        pixel.over(fill, 1.0);
        // Snap the artwork so straight strokes cover whole device pixels.
        let snap = |v: f32| (v / px).round() * px;
        let (x, y) = (x - snap(left), y - snap(top));
        let stroke = (1.0 / px).round().max(1.0) * px;
        let frame = |x: f32, y: f32, side: f32| {
            (rounded(x, y, side, side, 1.5, px)
                - rounded(
                    x - stroke,
                    y - stroke,
                    side - 2.0 * stroke,
                    side - 2.0 * stroke,
                    0.5,
                    px,
                ))
            .max(0.0)
        };
        let coverage = match kind {
            Caption::Minimize => {
                let row = snap(5.0);
                f32::from((0.0..10.0).contains(&x) && (row..row + stroke).contains(&y))
            }
            Caption::Maximize => frame(x, y, snap(10.0)),
            Caption::Restore => {
                let (offset, side) = (snap(2.0), snap(8.0));
                let front = rounded(x, y - offset, side, side, 1.5, px);
                (frame(x - offset, y, side) * (1.0 - front)).max(frame(x, y - offset, side))
            }
            Caption::Close => segment(x, y, (0.5, 0.5), (9.5, 9.5), 1.0, px).max(segment(
                x,
                y,
                (9.5, 0.5),
                (0.5, 9.5),
                1.0,
                px,
            )),
        };
        pixel.over(color, coverage);
    })
}

/// Covers one square corner of the page with the window color and redraws the
/// rounded part of the one-pixel outline around it.
pub(super) fn corner(
    radius: i32,
    right: bool,
    bottom: bool,
    ground: u32,
    line: u32,
) -> Option<Image> {
    let r = radius as f32;
    raster(radius, radius, |x, y, px, pixel| {
        let x = if right { r - x } else { x };
        let y = if bottom { r - y } else { y };
        let outer = rounded(x, y, 4.0 * r, 4.0 * r, r, px);
        let inner = rounded(x - 1.0, y - 1.0, 4.0 * r, 4.0 * r, r - 1.0, px);
        pixel.over(line, 1.0 - inner);
        pixel.over(ground, 1.0 - outer);
    })
}

/// One corner of a floating panel: transparent outside, then edge and fill.
pub(super) fn popup_corner(
    side: i32,
    right: bool,
    bottom: bool,
    fill: u32,
    edge: u32,
) -> Option<Image> {
    let r = side as f32;
    raster(side, side, |x, y, px, pixel| {
        let x = if right { r - x } else { x };
        let y = if bottom { r - y } else { y };
        pixel.over(edge, rounded(x, y, 4.0 * r, 4.0 * r, r, px));
        pixel.over(
            fill,
            rounded(x - 1.0, y - 1.0, 4.0 * r, 4.0 * r, r - 1.0, px),
        );
    })
}

/// A rounded tint that lets what is below show through. With `ground`, what
/// lies outside the rounded shape is covered by that color.
pub(super) fn tint(size: (i32, i32), radius: f32, tint: u32, ground: Option<u32>) -> Option<Image> {
    let (w, h) = (size.0 as f32, size.1 as f32);
    raster(size.0, size.1, |x, y, px, pixel| {
        let inside = rounded(x, y, w, h, radius, px);
        pixel.over(tint, inside);
        if let Some(ground) = ground {
            pixel.over(ground, 1.0 - inside);
        }
    })
}

/// Concentric discs, from the outside in: radius and color of each.
pub(super) fn discs(side: (i32, i32), discs: &[(f32, u32)]) -> Option<Image> {
    let center = (side.0 as f32 / 2.0, side.1 as f32 / 2.0);
    raster(side.0, side.1, |x, y, px, pixel| {
        let distance = (x - center.0).hypot(y - center.1);
        for &(radius, color) in discs {
            pixel.over(color, (0.5 + (radius - distance) / px).clamp(0.0, 1.0));
        }
    })
}

pub(super) const LOGO: (i32, i32) = (170, 36);

/// Made by `tools/render-logo.py`.
pub(super) fn logo(dark: bool) -> Option<Image> {
    let (once, twice): (&[u8], &[u8]) = if dark {
        (
            include_bytes!("../../assets/brand/settings-dark-1x.png"),
            include_bytes!("../../assets/brand/settings-dark-2x.png"),
        )
    } else {
        (
            include_bytes!("../../assets/brand/settings-light-1x.png"),
            include_bytes!("../../assets/brand/settings-light-2x.png"),
        )
    };
    let image = image_create()?;
    (image.add_png(1.0, Some(once)) != 0 && image.add_png(2.0, Some(twice)) != 0).then_some(image)
}

/// Rounded rectangles painted in order: position, size, radius and color.
pub(super) type Block = ((f32, f32), (f32, f32), f32, u32);

pub(super) fn blocks(size: (i32, i32), blocks: &[Block]) -> Option<Image> {
    raster(size.0, size.1, |x, y, px, pixel| {
        for &((left, top), (w, h), radius, color) in blocks {
            pixel.over(color, rounded(x - left, y - top, w, h, radius, px));
        }
    })
}

/// Rest, hover and pressed backgrounds of an icon-only control.
#[derive(Clone, Copy)]
pub(super) struct Fills {
    pub rest: u32,
    pub hover: u32,
    pub pressed: u32,
}

pub(super) fn set_states(button: &LabelButton, fills: Fills, draw: impl Fn(u32) -> Option<Image>) {
    for (state, fill) in [
        (ButtonState::NORMAL, fills.rest),
        (ButtonState::HOVERED, fills.hover),
        (ButtonState::PRESSED, fills.pressed),
    ] {
        button.set_image(state, draw(fill).as_mut());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_coverage_separates_center_edge_and_corner() {
        assert_eq!(rounded(29.0, 24.0, 58.0, 48.0, 12.0, 1.0), 1.0);
        assert_eq!(rounded(0.5, 24.0, 58.0, 48.0, 12.0, 1.0), 1.0);
        assert_eq!(rounded(0.5, 0.5, 58.0, 48.0, 12.0, 1.0), 0.0);
        assert_eq!(rounded(-0.5, 24.0, 58.0, 48.0, 12.0, 1.0), 0.0);
    }

    fn plain(width: usize, height: usize, color: [u8; 4]) -> Pixels {
        Pixels {
            width,
            height,
            rgba: color.repeat(width * height),
        }
    }

    #[test]
    fn a_site_icon_keeps_its_color_and_its_shape() {
        let icon = plain(32, 32, [200, 100, 0, 255]);
        for (size, px) in [(18.0, 1.0), (18.0, 0.5), (24.0, 0.8), (48.0, 1.0)] {
            let [r, g, b, a] = sample(&icon, size / 2.0, size / 2.0, size, px);
            assert!((r - 200.0 / 255.0).abs() < 0.01 && (g - 100.0 / 255.0).abs() < 0.01);
            assert!(b == 0.0 && (a - 1.0).abs() < 0.01);
            assert_eq!(sample(&icon, size + 2.0, 1.0, size, px)[3], 0.0);
        }
        let wide = plain(32, 16, [255; 4]);
        assert!(sample(&wide, 16.0, 16.0, 32.0, 1.0)[3] > 0.99);
        assert_eq!(sample(&wide, 16.0, 4.0, 32.0, 1.0)[3], 0.0);
    }

    #[test]
    fn only_an_icon_that_would_not_show_gets_a_plate() {
        let (dark, light) = (0xff1b1a22, 0xfff3f2f6);
        let black = plain(32, 32, [10, 10, 10, 255]);
        assert!(lost(&black, dark) && !lost(&black, light));
        let white = plain(32, 32, [255; 4]);
        assert!(lost(&white, light) && !lost(&white, dark));
        for vivid in [[190, 0, 0, 255], [0, 0, 200, 255], [240, 180, 0, 255]] {
            let icon = plain(32, 32, vivid);
            assert!(!lost(&icon, dark) && !lost(&icon, light), "{vivid:?}");
        }
    }

    #[test]
    fn icon_atlas_matches_the_declared_order() {
        let at = |icon, x, y| Glyph::Icon(icon).coverage(x, y, 24.0, 1.0);
        assert!(at(Icon::Add, 12.0, 12.0) > 0.9);
        assert!(at(Icon::Close, 12.0, 12.0) > 0.9 && at(Icon::Close, 12.0, 6.0) < 0.1);
        assert!(at(Icon::StarFilled, 12.0, 12.0) > 0.9);
        assert!(at(Icon::Star, 12.0, 12.0) < 0.1);
        assert!(at(Icon::Sidebar, 9.0, 12.0) > 0.9);
    }
}
