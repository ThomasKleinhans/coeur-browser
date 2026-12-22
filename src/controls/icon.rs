//! The icon of the window. Without it, Windows shows the one of the CEF library.
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, IMAGE_ICON, LoadImageW, SM_CXICON, SM_CXSMICON, SendMessageW,
            WM_SETICON,
        },
    },
};

/// Number given to the icon by `tools/brand-exe.ps1`.
const PROGRAM: usize = 32512;

/// Uses the icon of the program, in the sizes of the current display. The two
/// icons live until the program ends, like its only window.
pub fn set_window_icon(window: HWND) {
    if window.is_null() {
        return;
    }
    for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        // SAFETY: `window` belongs to this thread. The module of the program
        // stays loaded, and a number is a valid resource name. Each result is
        // checked before use, and nothing destroys the icon.
        unsafe {
            let side = GetSystemMetricsForDpi(metric, GetDpiForWindow(window));
            let icon = LoadImageW(
                GetModuleHandleW(std::ptr::null()),
                PROGRAM as *const u16,
                IMAGE_ICON,
                side,
                side,
                0,
            );
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}
