//! Windows profile protection, called on startup and after the CEF loop exits,
//! and the few shell calls that downloads need.
use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
        UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    },
    core::w,
};

#[cfg(not(feature = "tab-smoke"))]
use std::{ffi::OsString, os::windows::ffi::OsStringExt};
#[cfg(not(feature = "tab-smoke"))]
use windows_sys::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath},
};

pub fn protect(bytes: &[u8]) -> Result<Vec<u8>, String> {
    transform(bytes, true)
}

pub fn unprotect(bytes: &[u8]) -> Result<Vec<u8>, String> {
    transform(bytes, false)
}

fn transform(bytes: &[u8], protect: bool) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into().map_err(|_| "Session too large")?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Both synchronous calls read only the borrowed input slice and
    // initialize output on success. All optional parameters are omitted. No
    // machine-wide scope or interactive key prompts are requested.
    let success = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if success == 0 || output.pbData.is_null() {
        return Err("Windows could not protect or restore the session".into());
    }
    // SAFETY: On Windows x64 the DWORD length fits isize. DPAPI owns a
    // LocalAlloc buffer of this length, copied before exactly one LocalFree.
    let result = unsafe {
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        data
    };
    Ok(result)
}

const ERASE_MARK: &str = "erase.pending";
/// Older versions let Chromium keep visited addresses in the second folder.
const BROWSING_DATA: [&str; 2] = ["Default", "segmentation_platform"];

/// Asks for the site data to be removed once Chromium has released it.
pub fn request_erase(profile: &Path) -> io::Result<()> {
    fs::write(profile.join(ERASE_MARK), b"")
}

/// Removes Chromium's data folder when an erase was requested. Call it before
/// CEF starts and after it stops. The rename fails while another process uses
/// the folder, so a running browser never loses files under its feet.
pub fn erase_pending(profile: &Path) {
    let mark = profile.join(ERASE_MARK);
    if !mark.is_file() {
        return;
    }
    // A link would lead outside the profile. Leave it alone.
    let folder = |path: &Path| fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_dir());
    for name in BROWSING_DATA {
        let data = profile.join(name);
        let doomed = profile.join(format!("{name}.erasing"));
        if folder(&doomed) && fs::remove_dir_all(&doomed).is_err() {
            return;
        }
        if folder(&data)
            && (fs::rename(&data, &doomed).is_err() || fs::remove_dir_all(&doomed).is_err())
        {
            return;
        }
    }
    let _ = fs::remove_file(mark);
}

/// The user's Downloads folder, wherever Windows says it is.
pub fn downloads_folder() -> Option<PathBuf> {
    // The integration build must never write to the real folder.
    #[cfg(feature = "tab-smoke")]
    return std::env::var_os("COEUR_BROWSER_DOWNLOADS").map(PathBuf::from);
    #[cfg(not(feature = "tab-smoke"))]
    known_downloads_folder()
}

#[cfg(not(feature = "tab-smoke"))]
fn known_downloads_folder() -> Option<PathBuf> {
    let mut path = null_mut();
    // SAFETY: The folder ID is a static and `path` is writable. The shell
    // allocates a null-terminated string, freed once below even on failure.
    unsafe {
        let found = SHGetKnownFolderPath(&FOLDERID_Downloads, 0, null_mut(), &mut path) >= 0;
        let folder = (found && !path.is_null()).then(|| {
            let length = (0..).take_while(|&i| *path.add(i) != 0).count();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(
                path, length,
            )))
        });
        CoTaskMemFree(path.cast());
        folder.filter(|folder| folder.is_dir())
    }
}

/// Selects the file in Explorer. The file itself is never opened.
pub fn show_in_folder(path: &Path) -> bool {
    let Some(text) = path.to_str().filter(|p| !p.contains('"')) else {
        return false;
    };
    let explorer = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("explorer.exe"))
        .filter(|program| program.is_absolute());
    path.is_file()
        && explorer.is_some_and(|program| {
            Command::new(program)
                .raw_arg(format!("/select,\"{text}\""))
                .spawn()
                .is_ok()
        })
}

pub fn report_failure(window_failed: bool) {
    // SAFETY: No owner window survives shutdown. The strings are static
    // null-terminated UTF-16 literals with no page or user-controlled data.
    unsafe {
        MessageBoxW(
            null_mut(),
            if window_failed {
                w!(
                    "Unable to create the native browser window. Check the CEF runtime and resources."
                )
            } else {
                w!(
                    "Coeur Browser could not load or save your tabs. Check the Windows account, free disk space and profile access. To start fresh, close the browser and move tabs.dat to a safe backup location in your profile."
                )
            },
            w!("Coeur Browser — Startup or shutdown error"),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erase_waits_for_the_folder_and_spares_everything_else() {
        let root = std::env::temp_dir().join(format!("coeur-erase-{}", std::process::id()));
        let data = root.join(BROWSING_DATA[0]);
        fs::create_dir_all(data.join("Network")).unwrap();
        fs::create_dir_all(root.join(BROWSING_DATA[1])).unwrap();
        fs::write(root.join("tabs.dat"), b"session").unwrap();
        fs::write(data.join("Network/Cookies"), b"cookie").unwrap();
        erase_pending(&root);
        assert!(data.is_dir(), "nothing was requested");
        request_erase(&root).unwrap();
        let open = fs::File::open(data.join("Network/Cookies")).unwrap();
        erase_pending(&root);
        assert!(data.join("Network/Cookies").is_file(), "still in use");
        assert!(root.join(ERASE_MARK).is_file(), "the request is kept");
        drop(open);
        erase_pending(&root);
        let mut left: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["tabs.dat"]);
        fs::remove_dir_all(&root).unwrap();
    }
}
