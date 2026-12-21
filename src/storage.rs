//! Windows profile protection. Called on startup and after the CEF loop exits.
use std::ptr::{null, null_mut};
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
