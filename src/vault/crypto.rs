//! The formats of Bitwarden: how a master password becomes a key, and how each
//! text is encrypted. Windows does the cryptography, except Argon2, which it
//! does not have.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        BCRYPT_AES_CBC_ALG_HANDLE, BCRYPT_BLOCK_PADDING, BCRYPT_HMAC_SHA256_ALG_HANDLE,
        BCRYPT_KEY_HANDLE, BCRYPT_OAEP_PADDING_INFO, BCRYPT_PAD_OAEP, BCRYPT_RSA_ALG_HANDLE,
        BCRYPT_RSAFULLPRIVATE_BLOB, BCRYPT_RSAPRIVATE_BLOB, BCRYPT_SHA1_ALGORITHM,
        BCRYPT_SHA256_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptDecrypt,
        BCryptDeriveKeyPBKDF2, BCryptDestroyKey, BCryptEncrypt, BCryptGenRandom,
        BCryptGenerateSymmetricKey, BCryptHash, BCryptImportKeyPair, CNG_RSA_PRIVATE_KEY_BLOB,
        CRYPT_DECODE_ALLOC_FLAG, CRYPT_PRIVATE_KEY_INFO, CryptDecodeObjectEx, PKCS_7_ASN_ENCODING,
        PKCS_PRIVATE_KEY_INFO, X509_ASN_ENCODING,
    },
};
use zeroize::{Zeroize, Zeroizing};

/// Text that is wiped when it is no longer used.
pub type Secret = Zeroizing<String>;

const BLOCK: usize = 16;

fn size(bytes: &[u8]) -> u32 {
    u32::try_from(bytes.len()).unwrap_or(u32::MAX)
}

pub fn random<const N: usize>() -> Option<[u8; N]> {
    let mut bytes = [0u8; N];
    // SAFETY: Windows fills exactly the writable bytes given. No algorithm
    // handle is needed with its preferred generator.
    let status = unsafe {
        BCryptGenRandom(
            null_mut(),
            bytes.as_mut_ptr(),
            size(&bytes),
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    (status >= 0).then_some(bytes)
}

/// SHA-256, or HMAC-SHA-256 when there is a key.
fn digest(key: Option<&[u8]>, data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    let (algorithm, key) = match key {
        Some(key) => (BCRYPT_HMAC_SHA256_ALG_HANDLE, key),
        None => (BCRYPT_SHA256_ALG_HANDLE, &[][..]),
    };
    // Windows refuses an address without a length.
    let secret = if key.is_empty() { null() } else { key.as_ptr() };
    // SAFETY: Both algorithm handles are constants of Windows. It reads the
    // borrowed slices and writes the 32 bytes of the result.
    let status = unsafe {
        BCryptHash(
            algorithm,
            secret,
            size(key),
            data.as_ptr(),
            size(data),
            out.as_mut_ptr(),
            32,
        )
    };
    (status >= 0).then_some(out)
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    digest(None, data)
}

fn pbkdf2(password: &[u8], salt: &[u8], turns: u32) -> Option<Zeroizing<[u8; 32]>> {
    let mut out = Zeroizing::new([0u8; 32]);
    // SAFETY: As above. The handle is the one of HMAC-SHA-256, as the call asks.
    let status = unsafe {
        BCryptDeriveKeyPBKDF2(
            BCRYPT_HMAC_SHA256_ALG_HANDLE,
            password.as_ptr(),
            size(password),
            salt.as_ptr(),
            size(salt),
            u64::from(turns),
            out.as_mut_ptr(),
            32,
            0,
        )
    };
    (status >= 0).then_some(out)
}

/// Takes the same time wherever the first difference is.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

/// How the master password becomes a key. The server chooses.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub enum Kdf {
    Pbkdf2 {
        turns: u32,
    },
    Argon2 {
        turns: u32,
        mebibytes: u32,
        lanes: u32,
    },
}

impl Kdf {
    /// A server must not weaken the hash it gets, nor keep this PC busy.
    pub fn acceptable(&self) -> bool {
        match *self {
            Self::Pbkdf2 { turns } => (5_000..=2_000_000).contains(&turns),
            Self::Argon2 {
                turns,
                mebibytes,
                lanes,
            } => {
                (2..=10).contains(&turns)
                    && (15..=1024).contains(&mebibytes)
                    && (1..=16).contains(&lanes)
            }
        }
    }

    fn derive(&self, password: &[u8], email: &str) -> Option<Zeroizing<[u8; 32]>> {
        if !self.acceptable() {
            return None;
        }
        match *self {
            Self::Pbkdf2 { turns } => pbkdf2(password, email.as_bytes(), turns),
            Self::Argon2 {
                turns,
                mebibytes,
                lanes,
            } => {
                let salt = sha256(email.as_bytes())?;
                let params = argon2::Params::new(mebibytes * 1024, turns, lanes, Some(32)).ok()?;
                let mut out = Zeroizing::new([0u8; 32]);
                argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
                    .hash_password_into(password, &salt, out.as_mut_slice())
                    .ok()?;
                Some(out)
            }
        }
    }
}

/// An encryption key and the key that proves nothing was changed.
#[derive(Clone)]
pub struct Key {
    enc: [u8; 32],
    mac: [u8; 32],
}

impl Drop for Key {
    fn drop(&mut self) {
        self.enc.zeroize();
        self.mac.zeroize();
    }
}

/// The key that comes from the master password.
pub struct Master(Zeroizing<[u8; 32]>);

/// The form in which an email address takes part in the key.
pub fn salt(email: &str) -> String {
    email.trim().to_lowercase()
}

impl Master {
    pub fn new(password: &str, email: &str, kdf: &Kdf) -> Option<Self> {
        kdf.derive(password.as_bytes(), &salt(email)).map(Self)
    }

    /// Proves to the server that the password is known.
    pub fn hash(&self, password: &str) -> Option<Secret> {
        let hash = pbkdf2(self.0.as_slice(), password.as_bytes(), 1)?;
        Some(Zeroizing::new(STANDARD.encode(hash.as_slice())))
    }

    /// The key that opens the key of the vault.
    pub fn stretched(&self) -> Option<Key> {
        let part = |name: &str| {
            let mut info = name.as_bytes().to_vec();
            info.push(1);
            digest(Some(self.0.as_slice()), &info)
        };
        Some(Key {
            enc: part("enc")?,
            mac: part("mac")?,
        })
    }
}

fn aes(key: &[u8; 32], iv: [u8; BLOCK], data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    let mut handle: BCRYPT_KEY_HANDLE = null_mut();
    let mut iv = iv;
    let mut out = vec![0u8; data.len() + BLOCK];
    let mut written = 0;
    // SAFETY: The handle is made here and destroyed once on every path. The IV
    // is writable, as Windows changes it, and the output has room for a block
    // of padding. All sizes are those of the buffers.
    let status = unsafe {
        let made = BCryptGenerateSymmetricKey(
            BCRYPT_AES_CBC_ALG_HANDLE,
            &mut handle,
            null_mut(),
            0,
            key.as_ptr(),
            32,
            0,
        );
        if made < 0 {
            return None;
        }
        let run = if encrypt {
            BCryptEncrypt
        } else {
            BCryptDecrypt
        };
        let status = run(
            handle,
            data.as_ptr(),
            size(data),
            null(),
            iv.as_mut_ptr(),
            BLOCK as u32,
            out.as_mut_ptr(),
            size(&out),
            &mut written,
            BCRYPT_BLOCK_PADDING,
        );
        BCryptDestroyKey(handle);
        status
    };
    if status < 0 {
        out.zeroize();
        return None;
    }
    out.truncate(written as usize);
    Some(out)
}

impl Key {
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        (bytes.len() == 64).then_some(())?;
        Some(Self {
            enc: bytes[..32].try_into().ok()?,
            mac: bytes[32..].try_into().ok()?,
        })
    }

    #[cfg(any(test, feature = "tab-smoke"))]
    pub fn fresh() -> Option<Self> {
        Self::from_bytes(Zeroizing::new(random::<64>()?).as_slice())
    }

    pub fn encrypt(&self, data: &[u8]) -> Option<String> {
        let iv = random::<BLOCK>()?;
        let sealed = aes(&self.enc, iv, data, true)?;
        let mac = digest(Some(&self.mac), &[&iv[..], &sealed].concat())?;
        let parts = [&iv[..], &sealed, &mac].map(|part| STANDARD.encode(part));
        Some(format!("2.{}", parts.join("|")))
    }

    /// None when the text was not made with this key, or was changed since.
    /// The old format that cannot tell is refused.
    pub fn decrypt(&self, text: &str) -> Option<Zeroizing<Vec<u8>>> {
        let mut parts = text.strip_prefix("2.")?.split('|');
        let mut part = || STANDARD.decode(parts.next()?).ok();
        let (iv, sealed, mac) = (part()?, part()?, part()?);
        if parts.next().is_some() {
            return None;
        }
        let expected = digest(Some(&self.mac), &[&iv[..], &sealed].concat())?;
        if !same(&expected, &mac) {
            return None;
        }
        aes(&self.enc, iv.try_into().ok()?, &sealed, false).map(Zeroizing::new)
    }

    pub fn text(&self, text: &str) -> Option<Secret> {
        let bytes = self.decrypt(text)?;
        Some(Zeroizing::new(std::str::from_utf8(&bytes).ok()?.to_owned()))
    }

    pub fn open_key(&self, text: &str) -> Option<Self> {
        Self::from_bytes(&self.decrypt(text)?)
    }

    pub fn seal_key(&self, other: &Self) -> Option<String> {
        let bytes = Zeroizing::new([other.enc, other.mac].concat());
        self.encrypt(&bytes)
    }
}

/// The private key of an account. It opens the keys of its organisations.
pub struct Private(BCRYPT_KEY_HANDLE);

impl Drop for Private {
    fn drop(&mut self) {
        // SAFETY: `new` got this handle and nothing else destroys it.
        unsafe { BCryptDestroyKey(self.0) };
    }
}

/// Reads one structure and gives its bytes to `then`.
fn decoded<T>(
    kind: windows_sys::core::PCSTR,
    der: &[u8],
    then: impl FnOnce(*const u8, usize) -> T,
) -> Option<T> {
    let mut place: *mut u8 = null_mut();
    let mut length = 0;
    // SAFETY: Windows reads the borrowed bytes and allocates the result, whose
    // address goes to `place`. It is wiped and freed once, after `then`.
    unsafe {
        let done = CryptDecodeObjectEx(
            X509_ASN_ENCODING | PKCS_7_ASN_ENCODING,
            kind,
            der.as_ptr(),
            size(der),
            CRYPT_DECODE_ALLOC_FLAG,
            null(),
            (&raw mut place).cast(),
            &mut length,
        );
        if done == 0 || place.is_null() {
            return None;
        }
        let result = then(place, length as usize);
        std::slice::from_raw_parts_mut(place, length as usize).zeroize();
        LocalFree(place.cast());
        Some(result)
    }
}

impl Private {
    /// From the PKCS #8 bytes that the account holds.
    pub fn new(pkcs8: &[u8]) -> Option<Self> {
        let inner = decoded(PKCS_PRIVATE_KEY_INFO, pkcs8, |place, _| {
            // SAFETY: Windows filled this structure and keeps what it points to
            // in the same block, alive during this call.
            unsafe {
                let info = &*place.cast::<CRYPT_PRIVATE_KEY_INFO>();
                let key = &info.PrivateKey;
                Zeroizing::new(std::slice::from_raw_parts(key.pbData, key.cbData as usize).to_vec())
            }
        })?;
        decoded(CNG_RSA_PRIVATE_KEY_BLOB, &inner, |place, length| {
            // The first four bytes say which of both forms this is.
            const FULL: u32 = 0x3341_5352;
            let mut handle: BCRYPT_KEY_HANDLE = null_mut();
            // SAFETY: The block starts with a 32-bit number and has the length
            // that Windows gave. The new handle belongs to the caller.
            let status = unsafe {
                let full = place.cast::<u32>().read_unaligned() == FULL;
                BCryptImportKeyPair(
                    BCRYPT_RSA_ALG_HANDLE,
                    null_mut(),
                    if full {
                        BCRYPT_RSAFULLPRIVATE_BLOB
                    } else {
                        BCRYPT_RSAPRIVATE_BLOB
                    },
                    &mut handle,
                    place,
                    length as u32,
                    0,
                )
            };
            (status >= 0).then_some(Self(handle))
        })?
    }

    /// Opens a key sealed with the public key of the account.
    pub fn open_key(&self, text: &str) -> Option<Key> {
        // Type 6 adds a check that the official programs no longer read either.
        let body = text
            .strip_prefix("4.")
            .or_else(|| text.strip_prefix("6."))?;
        let sealed = STANDARD.decode(body.split('|').next()?).ok()?;
        let padding = BCRYPT_OAEP_PADDING_INFO {
            pszAlgId: BCRYPT_SHA1_ALGORITHM,
            pbLabel: null_mut(),
            cbLabel: 0,
        };
        let mut out = Zeroizing::new(vec![0u8; sealed.len()]);
        let mut written = 0;
        // SAFETY: The handle is alive and the padding matches its flag. The
        // output is as large as the input, which is more than RSA can give.
        let status = unsafe {
            BCryptDecrypt(
                self.0,
                sealed.as_ptr(),
                size(&sealed),
                (&raw const padding).cast(),
                null_mut(),
                0,
                out.as_mut_ptr(),
                size(&out),
                &mut written,
                BCRYPT_PAD_OAEP,
            )
        };
        (status >= 0).then_some(())?;
        Key::from_bytes(out.get(..written as usize)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn digests_match_the_published_vectors() {
        assert_eq!(
            hex(&sha256(b"abc").unwrap()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // RFC 4231, test case 2.
        assert_eq!(
            hex(&digest(Some(b"Jefe"), b"what do ya want for nothing?").unwrap()),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // RFC 7914, section 11.
        assert_eq!(
            hex(pbkdf2(b"Password", b"NaCl", 80_000).unwrap().as_slice()),
            "4ddcd8f60b98be21830cee5ef22701f9641a4418d04c0414aeff08876b34ab56"
        );
    }

    #[test]
    fn sealed_text_opens_only_with_its_key_and_unchanged() {
        let key = Key::fresh().unwrap();
        for text in ["", "a", "sixteen letters.", "Clé à garder 🔑"] {
            let sealed = key.encrypt(text.as_bytes()).unwrap();
            assert!(sealed.starts_with("2.") && !sealed.contains("garder"));
            assert_eq!(key.text(&sealed).unwrap().as_str(), text);
            assert_ne!(sealed, key.encrypt(text.as_bytes()).unwrap());
            assert!(Key::fresh().unwrap().decrypt(&sealed).is_none());
        }
        let sealed = key.encrypt(b"secret").unwrap();
        let mut parts: Vec<_> = sealed[2..].split('|').map(str::to_owned).collect();
        let mut bytes = STANDARD.decode(&parts[1]).unwrap();
        bytes[0] ^= 1;
        parts[1] = STANDARD.encode(bytes);
        assert!(key.decrypt(&format!("2.{}", parts.join("|"))).is_none());
        // Without a MAC, a server could change what it stores.
        assert!(
            key.decrypt(&format!("0.{}|{}", parts[0], parts[1]))
                .is_none()
        );
        for bad in ["", "2.", "2.a|b|c", "2.||", "hello"] {
            assert!(key.decrypt(bad).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn keys_wrap_each_other() {
        let (outer, inner) = (Key::fresh().unwrap(), Key::fresh().unwrap());
        let sealed = outer.seal_key(&inner).unwrap();
        let opened = outer.open_key(&sealed).unwrap();
        assert!(opened.enc == inner.enc && opened.mac == inner.mac);
    }

    #[test]
    fn a_server_cannot_ask_for_a_weak_or_endless_derivation() {
        assert!(Kdf::Pbkdf2 { turns: 600_000 }.acceptable());
        assert!(!Kdf::Pbkdf2 { turns: 1 }.acceptable());
        assert!(!Kdf::Pbkdf2 { turns: u32::MAX }.acceptable());
        let argon = |turns, mebibytes, lanes| Kdf::Argon2 {
            turns,
            mebibytes,
            lanes,
        };
        assert!(argon(3, 64, 4).acceptable());
        assert!(!argon(1, 64, 4).acceptable());
        assert!(!argon(3, 1 << 20, 4).acceptable());
        assert!(Master::new("p", "a@b.example", &argon(1, 1, 1)).is_none());
    }

    /// Made with another implementation, for a made-up account.
    #[test]
    fn opens_an_account_made_elsewhere() {
        let mut lines = include_str!("vectors.txt").lines();
        let mut next = || lines.next().unwrap();
        let (password, email) = ("correct horse battery", " Jo@Example.com");
        let master = Master::new(password, email, &Kdf::Pbkdf2 { turns: 5000 }).unwrap();
        assert_eq!(master.hash(password).unwrap().as_str(), next());
        let sealed = next();
        let key = master.stretched().unwrap().open_key(sealed).unwrap();
        let expected: Vec<u8> = (0..64).collect();
        assert!([key.enc, key.mac].concat() == expected);
        let wrong = Master::new("wrong", email, &Kdf::Pbkdf2 { turns: 5000 }).unwrap();
        assert!(wrong.stretched().unwrap().open_key(sealed).is_none());

        let argon = Kdf::Argon2 {
            turns: 2,
            mebibytes: 16,
            lanes: 2,
        };
        let master = Master::new(password, email, &argon).unwrap();
        assert_eq!(master.hash(password).unwrap().as_str(), next());

        let private = Private::new(&STANDARD.decode(next()).unwrap()).unwrap();
        let shared = private.open_key(next()).unwrap();
        assert!([shared.enc, shared.mac].concat() == expected);
        assert!(private.open_key("4.AAAA").is_none());
        assert!(Private::new(b"not a key").is_none());
    }
}
