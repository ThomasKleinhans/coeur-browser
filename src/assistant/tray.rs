//! The icon near the clock while an assistant has pages open. It says who uses
//! Coeur and where, and stops it.
use super::{host, line, wide};
use std::{
    ptr::{null, null_mut},
    sync::{
        Once,
        atomic::{AtomicIsize, Ordering},
    },
    thread,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Shell::{
            NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME,
            NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
        },
        WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
            DispatchMessageW, GetCursorPos, GetMessageW, IDI_APPLICATION, LoadIconW, MF_GRAYED,
            MF_SEPARATOR, MF_STRING, MSG, PostMessageW, RegisterClassW, RegisterWindowMessageW,
            SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
            WM_APP, WM_CONTEXTMENU, WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
        },
    },
};
use windows_sys::core::w;

const CLICKED: u32 = WM_APP + 1;
const CHANGED: u32 = WM_APP + 2;
const STOP: usize = 1;
/// Number given to the icon by `tools/brand-exe.ps1`.
const PROGRAM: usize = 32512;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Adds the icon, or updates its text.
pub fn show(client: &str) {
    static START: Once = Once::new();
    let mut first = false;
    START.call_once(|| {
        first = true;
        let client = client.to_owned();
        thread::spawn(move || run(&client));
    });
    let window = WINDOW.load(Ordering::Acquire);
    if !first && window != 0 {
        // SAFETY: Posting to a window that is gone only fails.
        unsafe { PostMessageW(window as HWND, CHANGED, 0, 0) };
    }
}

pub fn hide() {
    let window = WINDOW.swap(0, Ordering::AcqRel);
    if window != 0 {
        let data = data(window as HWND);
        // SAFETY: The structure is complete and names this window's own icon.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
    }
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

/// Copies what fits and keeps the final zero.
fn fill(place: &mut [u16], text: &str) {
    let text = wide(text);
    let length = text.len().min(place.len()) - 1;
    place[..length].copy_from_slice(&text[..length]);
    place[length] = 0;
}

fn lines() -> (String, String) {
    host::with(|pages| {
        let site = pages.list.get(&pages.current).map(|page| page.url.clone());
        (
            format!("{} is using Coeur", pages.client),
            site.map(|url| host::site(&url)).unwrap_or_default(),
        )
    })
}

fn paint(window: HWND, action: u32, notice: Option<&str>) {
    let mut data = data(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = CLICKED;
    let (who, place) = lines();
    fill(
        &mut data.szTip,
        line(&format!("{who}: {place}"), 120).as_str(),
    );
    if let Some(client) = notice {
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
        fill(&mut data.szInfoTitle, &format!("{client} is using Coeur"));
        fill(
            &mut data.szInfo,
            "It works without a window, in a profile apart from yours. Click the Coeur icon near the clock to stop it.",
        );
    }
    // SAFETY: The icon is a shared resource of the program or of Windows and is
    // never destroyed. The structure is complete for this call.
    unsafe {
        let icon = LoadIconW(GetModuleHandleW(null()), PROGRAM as *const u16);
        data.hIcon = if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        };
        Shell_NotifyIconW(action, &data);
    }
}

fn menu(window: HWND) {
    let (who, place) = lines();
    let (who, place) = (
        wide(&who.replace('&', "&&")),
        wide(&place.replace('&', "&&")),
    );
    let mut at = POINT::default();
    // SAFETY: The menu lives from its creation to DestroyMenu, on the thread of
    // its window. The texts outlive the calls that copy them.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, who.as_ptr());
        if place.len() > 1 {
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, place.as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, STOP, w!("Stop it now"));
        GetCursorPos(&mut at);
        // Otherwise the menu stays open after a click elsewhere.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        DestroyMenu(menu);
        chosen
    };
    if chosen as usize == STOP {
        super::stop();
    }
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        CLICKED if matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP | WM_CONTEXTMENU) => menu(window),
        CHANGED => paint(window, NIM_MODIFY, None),
        // Explorer started again and lost the icon.
        // SAFETY: The name is static.
        _ if message == unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) } => {
            paint(window, NIM_ADD, None);
        }
        // SAFETY: These are the arguments that Windows gave.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}

fn run(client: &str) {
    let name = w!("CoeurBrowserAssistant");
    // SAFETY: The class and the hidden window belong to this thread, which reads
    // its messages until the process ends. All names are static.
    unsafe {
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: module,
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassW(&class);
        // Never shown. A message-only window would miss the news of Explorer.
        let window = CreateWindowExW(
            0,
            name,
            name,
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if window.is_null() {
            return;
        }
        WINDOW.store(window as isize, Ordering::Release);
        // Windows chooses the display of its notices, so checks go without.
        let notice = std::env::var_os(crate::SCREEN).is_none().then_some(client);
        paint(window, NIM_ADD, notice);
        let mut message = MSG::default();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}
