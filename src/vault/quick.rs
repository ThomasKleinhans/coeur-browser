//! Opening the vault without the master password: with a short code, or with
//! Windows Hello.
use super::crypto::{Kdf, Key, Master, random, sha256};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use windows::{
    Security::Credentials::{
        KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
    },
    Security::Cryptography::CryptographicBuffer,
    core::{Array, HSTRING},
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
use windows_sys::core::w;
use zeroize::Zeroizing;

/// The key of the vault behind a short code. It stays in memory only: on a disk,
/// anyone could try every code.
#[derive(Clone)]
pub struct Pin {
    email: String,
    kdf: Kdf,
    sealed: String,
}

impl Pin {
    pub const SHORTEST: usize = 4;
    /// Wrong codes before the master password is needed.
    pub const TRIES: u32 = 5;

    pub(super) fn new(code: &str, email: &str, kdf: &Kdf, key: &Key) -> Option<Self> {
        Some(Self {
            email: email.to_owned(),
            kdf: kdf.clone(),
            sealed: Master::new(code, email, kdf)?.stretched()?.seal_key(key)?,
        })
    }

    pub(super) fn open(&self, code: &str) -> Option<Key> {
        Master::new(code, &self.email, &self.kdf)?
            .stretched()?
            .open_key(&self.sealed)
    }
}

/// The key of the vault, encrypted with a signature that only Windows Hello can
/// make again. The private key never leaves the security chip of the PC.
#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Hello {
    /// Of the key in Windows. Two profiles never share one.
    name: String,
    challenge: String,
    sealed: String,
}

pub(super) enum Refusal {
    /// Not set up, or not on this PC.
    Missing,
    Cancelled,
    /// The key is not the one this vault was closed with.
    Changed,
}

impl From<windows::core::Error> for Refusal {
    fn from(_: windows::core::Error) -> Self {
        Self::Missing
    }
}

fn refusal(status: KeyCredentialStatus) -> Refusal {
    match status {
        KeyCredentialStatus::UserCanceled | KeyCredentialStatus::UserPrefersPassword => {
            Refusal::Cancelled
        }
        _ => Refusal::Missing,
    }
}

/// Windows opens its question behind the other windows. This brings it forward.
fn raise(until: std::sync::mpsc::Receiver<()>) {
    for _ in 0..100 {
        // SAFETY: The class name is null-terminated. Windows checks the handle,
        // which may be gone or null.
        unsafe {
            let question = FindWindowW(w!("Credential Dialog Xaml Host"), std::ptr::null());
            if !question.is_null() {
                SetForegroundWindow(question);
                return;
            }
        }
        if until.recv_timeout(std::time::Duration::from_millis(100))
            != Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            return;
        }
    }
}

fn asking<T>(work: impl FnOnce() -> T) -> T {
    let (done, until) = std::sync::mpsc::channel();
    let helper = std::thread::Builder::new()
        .name("passwords-hello".into())
        .spawn(move || raise(until));
    let result = work();
    drop(done);
    if let Ok(helper) = helper {
        let _ = helper.join();
    }
    result
}

/// The same challenge always gives the same signature, hence the same key.
fn sign(credential: &KeyCredential, challenge: &[u8]) -> Result<Key, Refusal> {
    let data = CryptographicBuffer::CreateFromByteArray(challenge)?;
    let answer = asking(|| credential.RequestSignAsync(&data)?.join())?;
    if answer.Status()? != KeyCredentialStatus::Success {
        return Err(refusal(answer.Status()?));
    }
    let mut signature = Array::<u8>::new();
    CryptographicBuffer::CopyToByteArray(&answer.Result()?, &mut signature)?;
    let half = |use_: &[u8]| sha256(&Zeroizing::new([use_, signature.as_slice()].concat()));
    let bytes = match (half(b"encryption"), half(b"check")) {
        (Some(a), Some(b)) => Zeroizing::new([a, b].concat()),
        _ => return Err(Refusal::Missing),
    };
    signature.fill(0);
    Key::from_bytes(&bytes).ok_or(Refusal::Missing)
}

impl Hello {
    /// Asks the user twice: to make the key, then to use it.
    pub fn new(key: &Key) -> Result<Self, Refusal> {
        if !KeyCredentialManager::IsSupportedAsync()?.join()? {
            return Err(Refusal::Missing);
        }
        let tag = random::<8>().ok_or(Refusal::Missing)?;
        let tag: String = tag.iter().map(|byte| format!("{byte:02x}")).collect();
        let name = format!("Coeur Browser passwords {tag}");
        let option = KeyCredentialCreationOption::ReplaceExisting;
        let made = asking(|| {
            KeyCredentialManager::RequestCreateAsync(&HSTRING::from(&name), option)?.join()
        })?;
        if made.Status()? != KeyCredentialStatus::Success {
            return Err(refusal(made.Status()?));
        }
        let challenge = random::<32>().ok_or(Refusal::Missing)?;
        let own = sign(&made.Credential()?, &challenge)?;
        Ok(Self {
            name,
            challenge: STANDARD.encode(challenge),
            sealed: own.seal_key(key).ok_or(Refusal::Missing)?,
        })
    }

    pub fn open(&self) -> Result<Key, Refusal> {
        let found = KeyCredentialManager::OpenAsync(&HSTRING::from(&self.name))?.join()?;
        if found.Status()? != KeyCredentialStatus::Success {
            return Err(refusal(found.Status()?));
        }
        let challenge = STANDARD
            .decode(&self.challenge)
            .map_err(|_| Refusal::Changed)?;
        sign(&found.Credential()?, &challenge)?
            .open_key(&self.sealed)
            .ok_or(Refusal::Changed)
    }

    /// Removes the key from Windows. Asks nothing.
    pub fn forget(&self) {
        let gone = KeyCredentialManager::DeleteAsync(&HSTRING::from(&self.name));
        let _ = gone.and_then(|gone| gone.join());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_code_opens() {
        let key = Key::fresh().unwrap();
        let sealed = key.encrypt(b"made-up").unwrap();
        let kdf = Kdf::Pbkdf2 { turns: 5_000 };
        let pin = Pin::new("2580", "jo@example.com", &kdf, &key).unwrap();
        assert!(pin.open("2581").is_none());
        let again = pin.open("2580").unwrap();
        assert_eq!(again.text(&sealed).unwrap().as_str(), "made-up");
    }

    /// Windows shows nothing for a key that does not exist.
    #[test]
    fn a_missing_key_of_windows_opens_nothing() {
        let hello = Hello {
            name: "Coeur Browser passwords of no one".to_owned(),
            challenge: String::new(),
            sealed: String::new(),
        };
        assert!(matches!(hello.open(), Err(Refusal::Missing)));
        hello.forget();
    }
}
