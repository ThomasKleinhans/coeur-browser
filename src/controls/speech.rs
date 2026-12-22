//! Words for screen readers. The toolkit already gives them the buttons, the
//! fields and the focus. This tells what appears without taking the focus.
use super::{scene::Item, screens::Sheet};
use cef::{ImplWindow, Window};
use std::{
    ffi::c_void,
    mem::transmute,
    ptr::null_mut,
    sync::atomic::{AtomicPtr, Ordering},
};
use windows_sys::Win32::{
    Foundation::{E_NOINTERFACE, HWND, S_OK},
    System::LibraryLoader::{GetModuleHandleW, GetProcAddress},
    UI::Accessibility::{
        NotificationKind_Other, NotificationProcessing_MostRecent,
        ProviderOptions_ServerSideProvider,
    },
};
use windows_sys::core::{BOOL, BSTR, GUID, HRESULT, s, w};

const LONGEST: usize = 400;

/// Text of a panel, without what its buttons already say. None when a field
/// takes the focus, because its name is read then.
pub(super) fn words(sheet: &Sheet) -> Option<String> {
    let mut parts = Vec::new();
    let typed = collect(&sheet.items, &mut parts);
    let text: String = parts.join(" ").chars().take(LONGEST).collect();
    (!typed && !text.is_empty()).then_some(text)
}

fn collect(items: &[Item], parts: &mut Vec<String>) -> bool {
    let mut typed = false;
    for item in items {
        match item {
            Item::Entry(..) => typed = true,
            Item::Scroll { items, .. } => typed |= collect(items, parts),
            Item::Text(place, text, ..) => {
                let repeated = items.iter().any(|other| {
                    matches!(other, Item::Press(button, _)
                        if button.x <= place.x && button.y <= place.y
                            && place.x + place.w <= button.x + button.w
                            && place.y + place.h <= button.y + button.h)
                });
                if !repeated {
                    parts.push(text.clone());
                }
            }
            _ => {}
        }
    }
    typed
}

/// The functions of UI Automation. Windows loads that library when a program
/// reads the interface. Importing it would load it in every process of Coeur.
struct Automation {
    listening: Listening,
    notify: Notify,
    host: Host,
}

impl Automation {
    fn loaded() -> Option<Self> {
        // SAFETY: The names are null-terminated. The types are those of the
        // functions in the documentation of Windows. Nothing unloads the
        // library while the window is open.
        unsafe {
            let library = GetModuleHandleW(w!("uiautomationcore.dll"));
            if library.is_null() {
                return None;
            }
            let find = |name| GetProcAddress(library, name);
            Some(Self {
                listening: transmute::<Function, Listening>(find(s!("UiaClientsAreListening"))?),
                notify: transmute::<Function, Notify>(find(s!("UiaRaiseNotificationEvent"))?),
                host: transmute::<Function, Host>(find(s!("UiaHostProviderFromHwnd"))?),
            })
        }
    }
}

type Function = unsafe extern "system" fn() -> isize;
type Listening = unsafe extern "system" fn() -> BOOL;
type Notify = unsafe extern "system" fn(This, i32, i32, BSTR, BSTR) -> HRESULT;
type Host = unsafe extern "system" fn(HWND, *mut *mut c_void) -> HRESULT;

/// Has a running screen reader say this.
pub(crate) fn say(window: &Window, text: &str) {
    let Some(automation) = Automation::loaded() else {
        return;
    };
    // Narrator does not set the system flag of screen readers. This one is true
    // as soon as any program listens to an interface.
    // SAFETY: The call takes no argument and only reads a state.
    if unsafe { (automation.listening)() } == 0 {
        return;
    }
    let (words, source) = (automation_text(text), automation_text("coeur"));
    WINDOW.store(window.window_handle().0.cast(), Ordering::Relaxed);
    // SAFETY: Both texts are kept until the call returns, and start after their
    // length. The source of the event is a static object with the functions that Windows
    // expects, and stays valid if Windows keeps it.
    unsafe {
        (automation.notify)(
            (&raw const SOURCE).cast_mut().cast(),
            NotificationKind_Other,
            NotificationProcessing_MostRecent,
            words.as_ptr().add(2),
            source.as_ptr().add(2),
        );
    }
}

/// A BSTR: the length in bytes on 32 bits, the text and a null. Made here,
/// because its library would also load in every process.
fn automation_text(text: &str) -> Vec<u16> {
    let mut all: Vec<u16> = [0, 0].into_iter().chain(text.encode_utf16()).collect();
    let bytes = (all.len() - 2) * 2;
    all[0] = bytes as u16;
    all[1] = (bytes >> 16) as u16;
    all.push(0);
    all
}

/// The window that speaks.
static WINDOW: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

/// An `IRawElementProviderSimple` that only names the window. The one of the
/// toolkit is out of reach.
#[repr(C)]
struct Source(&'static Table);
static SOURCE: Source = Source(&Table {
    query,
    add: count,
    release: count,
    options,
    pattern,
    property,
    host,
});

type This = *mut c_void;
/// The 24 bytes of a VARIANT.
type Variant = [u64; 3];

#[repr(C)]
struct Table {
    query: unsafe extern "system" fn(This, *const GUID, *mut *mut c_void) -> HRESULT,
    add: unsafe extern "system" fn(This) -> u32,
    release: unsafe extern "system" fn(This) -> u32,
    options: unsafe extern "system" fn(This, *mut i32) -> HRESULT,
    pattern: unsafe extern "system" fn(This, i32, *mut *mut c_void) -> HRESULT,
    property: unsafe extern "system" fn(This, i32, *mut Variant) -> HRESULT,
    host: unsafe extern "system" fn(This, *mut *mut c_void) -> HRESULT,
}

// SAFETY: Windows calls these with pointers that it can read and write, as the
// interface says. They keep no state and cannot panic.
unsafe extern "system" fn query(this: This, id: *const GUID, out: *mut *mut c_void) -> HRESULT {
    const UNKNOWN: u128 = 0x00000000_0000_0000_c000_000000000046;
    const PROVIDER: u128 = 0xd6dd68d1_86fd_4332_8666_9abedea2d24c;
    // SAFETY: As above.
    unsafe {
        let id = &*id;
        let known = [UNKNOWN, PROVIDER].map(GUID::from_u128).iter().any(|k| {
            (k.data1, k.data2, k.data3, k.data4) == (id.data1, id.data2, id.data3, id.data4)
        });
        *out = if known { this } else { null_mut() };
        if known { S_OK } else { E_NOINTERFACE }
    }
}

/// The object is static: nobody counts who uses it.
unsafe extern "system" fn count(_this: This) -> u32 {
    1
}

unsafe extern "system" fn options(_this: This, out: *mut i32) -> HRESULT {
    // SAFETY: As above.
    unsafe { *out = ProviderOptions_ServerSideProvider };
    S_OK
}

unsafe extern "system" fn pattern(_this: This, _id: i32, out: *mut *mut c_void) -> HRESULT {
    // SAFETY: As above.
    unsafe { *out = null_mut() };
    S_OK
}

unsafe extern "system" fn property(_this: This, _id: i32, out: *mut Variant) -> HRESULT {
    // SAFETY: As above. A zeroed VARIANT is an empty one.
    unsafe { *out = [0; 3] };
    S_OK
}

unsafe extern "system" fn host(_this: This, out: *mut *mut c_void) -> HRESULT {
    let Some(automation) = Automation::loaded() else {
        return E_NOINTERFACE;
    };
    // SAFETY: As above. Windows checks the handle.
    unsafe { (automation.host)(WINDOW.load(Ordering::Relaxed), out) }
}

#[cfg(test)]
mod tests {
    use super::super::scene::{Align, Font, area};
    use super::*;
    use crate::core::Command;

    #[test]
    fn a_panel_says_its_text_once() {
        let text = |x, y, words: &str| {
            Item::Text(area(x, y, 50, 20), words.into(), Font::Body, 0, Align::Left)
        };
        let press = Item::Press(
            area(0, 40, 100, 30),
            super::super::scene::Press {
                command: Command::Dismiss,
                name: "Quit".into(),
                tip: String::new(),
                radius: 0.0,
                rest: 0,
                hover: 0,
                ground: None,
            },
        );
        let sheet = Sheet {
            w: 100,
            h: 80,
            items: vec![
                text(0, 0, "A download"),
                text(0, 20, "is running."),
                text(10, 45, "Quit"),
                press,
            ],
        };
        assert_eq!(words(&sheet).as_deref(), Some("A download is running."));
    }

    #[test]
    fn a_text_starts_after_its_length_in_bytes() {
        assert_eq!(automation_text("ab"), [4, 0, 97, 98, 0]);
        let long = automation_text(&"a".repeat(40_000));
        assert_eq!((long[0], long[1]), ((80_000 % 65_536) as u16, 1));
    }
}
