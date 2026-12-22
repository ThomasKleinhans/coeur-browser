//! The switch in the settings, the key given to assistants, and what to paste in
//! each of them. The access is on when the file with the key exists.
use crate::storage::{protect, unprotect};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};
use windows_sys::Win32::{
    Foundation::{GlobalFree, HWND},
    Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
    System::{
        DataExchange::{
            CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW,
            SetClipboardData,
        },
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
    },
};

use windows_sys::core::w;

const FILE: &str = "assistants.dat";
pub const KEY: &str = "COEUR_ASSISTANT_KEY";

/// Browsing data of the assistants, apart from the user's.
pub fn profile(root: &Path) -> PathBuf {
    root.join("Assistants")
}

fn read(root: &Path) -> Option<String> {
    let bytes = unprotect(&fs::read(root.join(FILE)).ok()?).ok()?;
    let key = String::from_utf8(bytes).ok()?;
    valid(&key).then_some(key)
}

fn valid(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn is_on(root: &Path) -> bool {
    read(root).is_some()
}

/// Keeps the key that assistants already have.
pub fn turn_on(root: &Path) -> io::Result<()> {
    if is_on(root) { Ok(()) } else { new_key(root) }
}

/// Assistants that have the previous key are refused from now on.
pub fn new_key(root: &Path) -> io::Result<()> {
    let mut bytes = [0u8; 16];
    // SAFETY: Windows fills exactly the writable bytes given. No algorithm
    // handle is needed with its preferred generator.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status < 0 {
        return Err(io::Error::other("Windows gave no random number"));
    }
    let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let data = protect(key.as_bytes()).map_err(io::Error::other)?;
    let draft = root.join("assistants.tmp");
    fs::write(&draft, data)?;
    fs::rename(&draft, root.join(FILE))
}

pub fn turn_off(root: &Path) -> io::Result<()> {
    match fs::remove_file(root.join(FILE)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Why this process may not go on, in words for the assistant.
pub fn check() -> Result<(), &'static str> {
    let given = env::var(KEY).unwrap_or_default();
    match crate::profile_path().and_then(|root| read(&root)) {
        None => Err(
            "Access for AI assistants is off in Coeur. The user can turn it on in Settings > AI assistants.",
        ),
        Some(key) if same(&key, &given) => Ok(()),
        Some(_) => Err(
            "Coeur refused the key of this assistant. The user has to copy the setup again from Settings > AI assistants.",
        ),
    }
}

/// Takes the same time wherever the first difference is.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// Assistants whose setup can be copied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Setup {
    ClaudeCode,
    ClaudeDesktop,
    ChatGpt,
}

/// What to paste, or None when the access is off.
pub fn setup_text(root: &Path, setup: Setup) -> Option<String> {
    let program = env::current_exe().ok()?;
    Some(text(setup, program.to_str()?, &read(root)?))
}

fn text(setup: Setup, program: &str, key: &str) -> String {
    let json = |text: &str| serde_json::Value::from(text).to_string();
    match setup {
        // Single quotes in PowerShell and double quotes in TOML and JSON.
        Setup::ClaudeCode => format!(
            "claude mcp add coeur --scope user --env {KEY}={key} '--' '{}' {}",
            program.replace('\'', "''"),
            super::FRONT
        ),
        Setup::ClaudeDesktop => format!(
            "{{\n  \"mcpServers\": {{\n    \"coeur\": {{\n      \"command\": {},\n      \"args\": [\"{}\"],\n      \"env\": {{ \"{KEY}\": \"{key}\" }}\n    }}\n  }}\n}}\n",
            json(program),
            super::FRONT
        ),
        Setup::ChatGpt => format!(
            "[mcp_servers.coeur]\ncommand = {}\nargs = [\"{}\"]\nenv = {{ {KEY} = \"{key}\" }}\ntool_timeout_sec = 120\n",
            json(program),
            super::FRONT
        ),
    }
}

/// Replaces the content of the clipboard.
pub fn copy(owner: HWND, text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let text = super::wide(text);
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
            // The key stays out of the history of the clipboard.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_opens_and_closes_the_access() {
        let root = env::temp_dir().join(format!("coeur-access-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        assert!(!is_on(&root));
        turn_off(&root).unwrap();
        turn_on(&root).unwrap();
        let first = read(&root).unwrap();
        turn_on(&root).unwrap();
        assert_eq!(read(&root).as_ref(), Some(&first));
        let stored = fs::read(root.join(FILE)).unwrap();
        assert!(!stored.windows(32).any(|part| part == first.as_bytes()));
        new_key(&root).unwrap();
        assert!(!same(&read(&root).unwrap(), &first));
        fs::write(root.join(FILE), b"damaged").unwrap();
        assert!(!is_on(&root), "a damaged file closes the access");
        turn_off(&root).unwrap();
        assert_eq!(setup_text(&root, Setup::ChatGpt), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn keys_match_as_a_whole() {
        assert!(same("abc", "abc"));
        for other in ["", "ab", "abd", "abcd"] {
            assert!(!same("abc", other));
        }
    }

    #[test]
    fn each_setup_quotes_the_program() {
        let program = r"C:\Users\Jo O'Neil\Coeur Browser\coeur_browser.exe";
        let desktop = text(Setup::ClaudeDesktop, program, "k1");
        let value: serde_json::Value = serde_json::from_str(&desktop).unwrap();
        let server = &value["mcpServers"]["coeur"];
        assert_eq!(server["command"], program);
        assert_eq!(server["args"][0], "--assistant");
        assert_eq!(server["env"][KEY], "k1");
        assert!(text(Setup::ClaudeCode, program, "k1").contains("'C:\\Users\\Jo O''Neil\\"));
        assert!(text(Setup::ChatGpt, program, "k1").contains(r#""C:\\Users\\Jo O'Neil\\"#));
    }
}
