//! Icons that pages announce. Chromium downloads them without cookies and
//! decodes them in the process of the page, inside the sandbox. This process
//! only reads the small PNG that Chromium makes of the result.
use super::*;

/// Side of the icons that are kept, in pixels.
const SIDE: u32 = 32;
/// Largest side read. Chromium gives an icon for a display at 200% too.
const LARGEST: usize = 256;
/// Addresses read from one announcement.
const MOST: usize = 8;
/// An icon can be written inside its own address.
const LONGEST: usize = 64 * 1024;

/// Copies the addresses and frees each string, which the list iterator of the
/// binding does not do. Some pages change their icon every second.
pub(super) fn addresses(list: &mut CefStringList) -> Vec<String> {
    let list: *mut sys::_cef_string_list_t = list.into();
    if list.is_null() {
        return Vec::new();
    }
    // SAFETY: CEF lends a valid list for the duration of the callback.
    let count = unsafe { sys::cef_string_list_size(list) };
    (0..count.min(MOST))
        .filter_map(|index| {
            // SAFETY: A zeroed string is the empty string. CEF then stores a
            // copy that this function owns and clears once, after reading it.
            unsafe {
                let mut value: sys::cef_string_t = std::mem::zeroed();
                let found = sys::cef_string_list_value(list, index, &mut value) != 0
                    && value.length <= LONGEST;
                let text = found.then(|| CefString::from(std::ptr::from_ref(&value)).to_string());
                sys::cef_string_utf16_clear(&mut value);
                text
            }
        })
        .collect()
}

/// The order to try them in. Sizes are not announced, but many names tell.
pub fn ranked(mut addresses: Vec<String>) -> Vec<String> {
    addresses.retain(|address| {
        ["https://", "http://", "data:image/"]
            .iter()
            .any(|scheme| address.starts_with(scheme))
    });
    addresses.sort_by_key(|address| match address {
        a if a.starts_with("data:") => 1,
        a if a.contains("32x32") => 0,
        a if a.contains("16x16") => 2,
        _ => 1,
    });
    addresses
}

wrap_download_image_callback! {
    struct Downloaded { id: Id, page: String, address: String }
    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self, _address: Option<&CefString>, _status: i32, image: Option<&mut Image>,
        ) {
            event(self.id, Event::Icon {
                page: self.page.clone(),
                address: self.address.clone(),
                png: image.and_then(|image| compressed(image)),
            });
        }
    }
}

/// Asks for one icon of a page. The answer is an `Event::Icon`.
pub fn download_icon(host: &BrowserHost, id: Id, page: String, address: String) {
    let wanted = CefString::from(address.as_str());
    let mut callback = Downloaded::new(id, page, address);
    host.download_image(Some(&wanted), 1, SIDE, 0, Some(&mut callback));
}

fn compressed(image: &Image) -> Option<Vec<u8>> {
    let icon = pixels(image)?.within(SIDE as usize);
    if !icon.rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 32) {
        return None;
    }
    let small = image_create()?;
    let (mut width, mut height) = (icon.width as i32, icon.height as i32);
    let added = small.add_bitmap(
        1.0,
        width,
        height,
        ColorType::RGBA_8888,
        AlphaType::PREMULTIPLIED,
        Some(&icon.rgba),
    );
    if added == 0 {
        return None;
    }
    let png = small.as_png(1.0, 1, Some(&mut width), Some(&mut height))?;
    Some(bytes(&png))
}

fn bytes(value: &BinaryValue) -> Vec<u8> {
    let mut bytes = vec![0; value.size()];
    let read = value.data(Some(&mut bytes), 0);
    bytes.truncate(read);
    bytes
}

/// A decoded icon, with premultiplied colors.
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Pixels {
    /// Each side divided by the smallest whole number that makes it fit. A
    /// point of the result is the average of those it covers.
    fn within(self, side: usize) -> Self {
        let step = self.width.max(self.height).div_ceil(side);
        if step <= 1 {
            return self;
        }
        let (width, height) = (self.width.div_ceil(step), self.height.div_ceil(step));
        let mut rgba = Vec::with_capacity(width * height * 4);
        let source = self.rgba.as_chunks::<4>().0;
        for y in 0..height {
            for x in 0..width {
                let (mut sum, mut count) = ([0u32; 4], 0);
                for row in y * step..((y + 1) * step).min(self.height) {
                    for column in x * step..((x + 1) * step).min(self.width) {
                        let pixel = source[row * self.width + column];
                        for (total, value) in sum.iter_mut().zip(pixel) {
                            *total += u32::from(value);
                        }
                        count += 1;
                    }
                }
                rgba.extend(sum.map(|total| (total / count) as u8));
            }
        }
        Self {
            width,
            height,
            rgba,
        }
    }
}

fn pixels(image: &Image) -> Option<Pixels> {
    let (mut width, mut height) = (0, 0);
    let bitmap = image.as_bitmap(
        1.0,
        ColorType::RGBA_8888,
        AlphaType::PREMULTIPLIED,
        Some(&mut width),
        Some(&mut height),
    )?;
    let side = 1..=LARGEST as i32;
    let rgba = bytes(&bitmap);
    (side.contains(&width) && side.contains(&height) && rgba.len() == (width * height * 4) as usize)
        .then_some(Pixels {
            width: width as usize,
            height: height as usize,
            rgba,
        })
}

pub fn decode_icon(png: &[u8]) -> Option<Pixels> {
    let image = image_create()?;
    (image.add_png(1.0, Some(png)) != 0).then(|| pixels(&image))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_icon_is_reduced_to_the_size_kept() {
        let icon = |width: usize, height: usize| Pixels {
            width,
            height,
            // Columns of white and of nothing.
            rgba: (0..width * height)
                .flat_map(|i| {
                    [if (i % width).is_multiple_of(2) {
                        255
                    } else {
                        0
                    }; 4]
                })
                .collect(),
        };
        let small = icon(64, 64).within(32);
        assert_eq!((small.width, small.height), (32, 32));
        assert!(small.rgba.iter().all(|&value| value == 127));
        let odd = icon(65, 20).within(32);
        assert_eq!((odd.width, odd.height, odd.rgba.len()), (22, 7, 616));
        assert_eq!(icon(32, 16).within(32).width, 32);
    }

    #[test]
    fn addresses_with_a_better_size_come_first() {
        let list = |items: &[&str]| items.iter().map(|&i| i.to_owned()).collect();
        assert_eq!(
            ranked(list(&[
                "https://a.test/icon-16x16.png",
                "chrome://favicon/1",
                "https://a.test/icon.svg",
                "file:///C:/icon.png",
                "https://a.test/icon-32x32.png",
                "data:image/png;base64,16x16",
                "data:text/html,1",
            ])),
            [
                "https://a.test/icon-32x32.png",
                "https://a.test/icon.svg",
                "data:image/png;base64,16x16",
                "https://a.test/icon-16x16.png",
            ]
        );
    }
}
