use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::Gdi::{
        ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, CreateCompatibleDC, CreateDIBSection, CreateFontW,
        DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject,
        DrawTextW, GdiFlush, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    },
};

use std::{ptr, slice};

const SCALE: i32 = 8;

/// One bold capital, oversampled so every display scale can be averaged from it.
pub(super) struct Letter {
    pub alpha: Vec<u8>,
    pub side: usize,
}

impl Letter {
    /// Side of the mask in logical pixels.
    pub fn size(&self) -> f32 {
        self.side as f32 / SCALE as f32
    }
}

/// `size` is the font size in logical pixels and also the side of the mask.
pub(super) fn letter(text: &str, size: i32) -> Option<Letter> {
    let side = (size + 4) * SCALE;
    let mut name: Vec<u16> = "Segoe UI Semibold\0".encode_utf16().collect();
    let mut text: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: All GDI objects belong to this UI thread. The top-down DIB's
    // storage is valid until deletion and selected objects are restored first.
    unsafe {
        let dc = CreateCompatibleDC(ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of_val(&info.bmiHeader) as u32;
        info.bmiHeader.biWidth = side;
        info.bmiHeader.biHeight = -side;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits = ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
        let font = CreateFontW(
            -size * SCALE,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            1,
            0,
            0,
            u32::from(ANTIALIASED_QUALITY),
            0,
            name.as_mut_ptr(),
        );
        let mask = if bitmap.is_null() || bits.is_null() || font.is_null() {
            None
        } else {
            let previous_bitmap = SelectObject(dc, bitmap);
            let previous_font = SelectObject(dc, font);
            // A 32-bit DIB has exactly four bytes per pixel.
            let bytes = (side * side) as usize * 4;
            ptr::write_bytes(bits.cast::<u8>(), 0, bytes);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, 0x00ffffff);
            let mut bounds = RECT {
                left: 0,
                top: 0,
                right: side,
                bottom: side,
            };
            DrawTextW(
                dc,
                text.as_mut_ptr(),
                text.len() as i32,
                &mut bounds,
                DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX,
            );
            GdiFlush();
            let alpha = slice::from_raw_parts(bits.cast::<u8>(), bytes)
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[0])
                .collect();
            SelectObject(dc, previous_font);
            SelectObject(dc, previous_bitmap);
            Some(Letter {
                alpha,
                side: side as usize,
            })
        };
        if !font.is_null() {
            DeleteObject(font);
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        mask
    }
}
