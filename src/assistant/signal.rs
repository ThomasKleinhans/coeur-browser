//! Named Windows events shared by the processes of the same Windows session.
//! The one that stops the pages also says that some are open.
use super::wide;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, SetLastError, WAIT_OBJECT_0},
    System::Threading::{
        CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
    },
};

/// `tools/setup.ps1` raises it, so that idle processes free the program files.
pub const UPDATE: &str = r"Local\CoeurBrowser.Update";

/// One name for each profile, so that a test never stops the real one.
pub fn stop_name() -> Option<String> {
    let path = crate::profile_path()?;
    let text = path.to_string_lossy().to_lowercase();
    // FNV-1a: the name only has to differ from one folder to another.
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    Some(format!(r"Local\CoeurBrowser.Assistant.{hash:016x}"))
}

pub struct Event(OwnedHandle);

impl Event {
    /// Also tells whether another process had it already.
    pub fn open(name: &str) -> Option<(Self, bool)> {
        let name = wide(name);
        // SAFETY: The name is a null-terminated string that outlives the call.
        // The default security limits the event to this user. A valid handle is
        // owned once.
        unsafe {
            SetLastError(0);
            let handle = CreateEventW(std::ptr::null(), 1, 0, name.as_ptr());
            let shared = GetLastError() == ERROR_ALREADY_EXISTS;
            (!handle.is_null()).then(|| (Self(OwnedHandle::from_raw_handle(handle)), shared))
        }
    }

    pub fn wait(&self) -> bool {
        // SAFETY: The handle is open for as long as self is borrowed.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), INFINITE) == WAIT_OBJECT_0 }
    }
}

fn existing(name: &str) -> Option<OwnedHandle> {
    let name = wide(name);
    // SAFETY: As above. The call never creates the event.
    unsafe {
        let handle = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
        (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle))
    }
}

pub fn exists(name: &str) -> bool {
    existing(name).is_some()
}

pub fn raise(name: &str) {
    if let Some(event) = existing(name) {
        // SAFETY: The handle is open and allows this change.
        unsafe { SetEvent(event.as_raw_handle()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_exists_while_somebody_holds_it() {
        let name = format!(r"Local\CoeurBrowser.Test.{}", std::process::id());
        assert!(!exists(&name));
        raise(&name);
        let (event, shared) = Event::open(&name).unwrap();
        assert!(!shared && exists(&name));
        assert!(Event::open(&name).unwrap().1);
        raise(&name);
        assert!(event.wait());
        drop(event);
        assert!(!exists(&name));
    }
}
