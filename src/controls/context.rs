//! Right and middle clicks, the wheel, and clicks beside the address field. The
//! toolkit does not report them for its own views, so the messages of this
//! thread are observed. They always continue to Chromium unchanged.
use crate::{core::Command, ui::command};
use cef::{Point, display_convert_screen_point_from_pixels};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::ClientToScreen,
    System::Threading::GetCurrentThreadId,
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            CallNextHookEx, GA_ROOT, GetAncestor, HC_ACTION, MSG, PM_REMOVE,
            SPI_GETWHEELSCROLLLINES, SetWindowsHookExW, SystemParametersInfoW, WH_GETMESSAGE,
            WM_CONTEXTMENU, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEWHEEL,
            WM_NCDESTROY, WM_NCLBUTTONDOWN, WM_POINTERDOWN, WM_RBUTTONDOWN, WM_RBUTTONUP,
        },
    },
};

const ID: usize = 1;
/// Pixels for one line of the Windows wheel setting.
const LINE: i32 = 34;

thread_local! {
    static WINDOW: std::cell::Cell<HWND> = const { std::cell::Cell::new(std::ptr::null_mut()) };
    static PRESSES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether to tell when a mouse button goes down anywhere in the window.
pub(super) fn report_presses(wanted: bool) {
    PRESSES.set(wanted);
}

/// Position sent when the menu key is pressed, where no pointer is involved.
pub const KEYBOARD: i32 = i32::MIN;

/// Starts observing the top-level window, which this thread owns. If Windows
/// refuses, only the right-click menus, the middle click and the wheel in
/// lists are missing.
pub(crate) fn watch(window: HWND) {
    WINDOW.set(window);
    // SAFETY: The window belongs to this thread. Both procedures stay loaded
    // for the life of the process. The hook sees this thread only and Windows
    // removes it when the thread ends.
    unsafe {
        SetWindowSubclass(window, Some(observe), ID, 0);
        SetWindowsHookExW(
            WH_GETMESSAGE,
            Some(retrieved),
            std::ptr::null_mut(),
            GetCurrentThreadId(),
        );
    }
}

fn low(value: isize) -> i32 {
    i32::from(value as i16)
}

fn to_view(point: POINT) -> Point {
    let point = Point {
        x: point.x,
        y: point.y,
    };
    display_convert_screen_point_from_pixels(Some(&point))
}

/// The wheel goes to the window under the pointer, which can be the one that
/// Chromium puts over a page. A window procedure alone would miss it.
///
/// SAFETY: Called by Windows with the parameters of a WH_GETMESSAGE hook.
unsafe extern "system" fn retrieved(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam == PM_REMOVE as usize {
        // SAFETY: For this hook, `lparam` points to a live MSG.
        let message = unsafe { &*(lparam as *const MSG) };
        if PRESSES.get() {
            report_press(message);
        }
        if message.message == WM_MOUSEWHEEL {
            // SAFETY: GetAncestor accepts any window handle.
            let root = unsafe { GetAncestor(message.hwnd, GA_ROOT) };
            if !root.is_null() && root == WINDOW.get() {
                let mut lines = 3u32;
                // SAFETY: `lines` is a live u32, as this setting requires.
                unsafe {
                    SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0);
                }
                // The setting can also ask for a whole page.
                let step = LINE * lines.min(12) as i32;
                let turn = low((message.wParam >> 16) as isize);
                let point = to_view(POINT {
                    x: low(message.lParam),
                    y: low(message.lParam >> 16),
                });
                command(Command::Wheel(point.x, point.y, -turn * step / 120));
            }
        }
    }
    // SAFETY: The unchanged parameters go to the next hook.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// The click still reaches what is under the pointer.
fn report_press(message: &MSG) {
    let mut point = POINT {
        x: low(message.lParam),
        y: low(message.lParam >> 16),
    };
    match message.message {
        WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN => {
            // SAFETY: `point` is a live POINT. A window that is gone is refused.
            if unsafe { ClientToScreen(message.hwnd, &mut point) } == 0 {
                return;
            }
        }
        // These are in screen coordinates.
        WM_NCLBUTTONDOWN | WM_POINTERDOWN => {}
        _ => return,
    }
    // SAFETY: GetAncestor accepts any window handle.
    let root = unsafe { GetAncestor(message.hwnd, GA_ROOT) };
    if !root.is_null() && root == WINDOW.get() {
        let point = to_view(point);
        command(Command::Pressed(point.x, point.y));
    }
}

/// SAFETY: Called by Windows with a valid window and message only.
unsafe extern "system" fn observe(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // Nothing here can panic: values are only converted and queued.
    match message {
        WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let mut point = POINT {
                x: low(lparam),
                y: low(lparam >> 16),
            };
            // SAFETY: `point` is a live POINT and `window` is valid here.
            if unsafe { ClientToScreen(window, &mut point) } != 0 {
                let point = to_view(point);
                command(if message == WM_RBUTTONUP {
                    Command::Context(point.x, point.y)
                } else {
                    Command::Middle(point.x, point.y, message == WM_MBUTTONDOWN)
                });
            }
        }
        WM_CONTEXTMENU if lparam == -1 => command(Command::Context(KEYBOARD, KEYBOARD)),
        // SAFETY: This removes exactly what `watch` installed.
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(window, Some(observe), ID);
        },
        _ => {}
    }
    // SAFETY: The unchanged message goes to the next window procedure.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
