//! Copies secrets, and takes them back.
use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, OpenClipboard,
            RegisterClipboardFormatW, SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
};
use windows_sys::core::w;
use zeroize::Zeroizing;

/// Windows changes this number each time the clipboard changes.
pub fn number() -> u32 {
    // SAFETY: The call has no argument and only reads a counter.
    unsafe { GetClipboardSequenceNumber() }
}

/// Empties the clipboard if nothing was copied since `number`.
pub fn clear(owner: HWND, number: u32) {
    // SAFETY: The clipboard is closed on the path that opened it.
    unsafe {
        if self::number() == number && OpenClipboard(owner) != 0 {
            EmptyClipboard();
            CloseClipboard();
        }
    }
}

/// Replaces the content of the clipboard with something secret.
pub fn copy(owner: HWND, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let text = Zeroizing::new(text.encode_utf16().chain([0]).collect::<Vec<u16>>());
    // SAFETY: The movable block has the size of the text and is written once
    // while locked. Windows owns it after SetClipboardData succeeds, and it is
    // freed here otherwise. The clipboard is closed on every path that opened it.
    unsafe {
        if OpenClipboard(owner) == 0 {
            return false;
        }
        let block = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()));
        let place = if block.is_null() {
            std::ptr::null_mut()
        } else {
            GlobalLock(block)
        };
        let mut copied = false;
        if !place.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), place.cast(), text.len());
            GlobalUnlock(block);
            copied = EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT, block).is_null();
            // Secrets stay out of the history of the clipboard.
            let private = w!("ExcludeClipboardContentFromMonitorProcessing");
            let mark = GlobalAlloc(GMEM_MOVEABLE, 4);
            if !mark.is_null()
                && SetClipboardData(RegisterClipboardFormatW(private), mark).is_null()
            {
                GlobalFree(mark);
            }
        }
        if !copied && !block.is_null() {
            GlobalFree(block);
        }
        CloseClipboard();
        copied
    }
}
