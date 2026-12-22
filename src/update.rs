//! What a new version is, where it waits, and how it gets installed. The
//! downloads are in `engine::updates`. `tools/setup.ps1` replaces the files,
//! after the browser has quit.
use serde::Deserialize;
use std::{
    env, fmt,
    fs::{self, File},
    io::{self, Read},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Security::Cryptography::{
        BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALG_HANDLE, BCryptCreateHash, BCryptDestroyHash,
        BCryptFinishHash, BCryptHashData,
    },
    System::{
        Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW},
        Threading::CREATE_NO_WINDOW,
    },
};
use windows_sys::core::w;

/// Largest file accepted. The package of version 0.1.0 has 199 MB.
const MAX_PACKAGE: u64 = 1 << 30;
/// Describes the version that waits. Also read by `tools/setup.ps1`.
const PLAN: &str = "update.json";
/// Written by `tools/setup.ps1` when it could not install that version.
const FAILED: &str = "failed.txt";

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version([u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| {
            let plain = part.bytes().all(|b| b.is_ascii_digit());
            // One spelling for each version, because it names files.
            let short = part == "0" || !part.starts_with('0');
            (plain && short).then(|| part.parse().ok()).flatten()
        });
        let version = Self([parts.next()??, parts.next()??, parts.next()??]);
        parts.next().is_none().then_some(version)
    }

    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }

    pub fn package(self) -> String {
        format!("coeur-browser-{self}-windows-x64.zip")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

/// A published version, as `coeur-browser-update.json` describes it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Release {
    pub version: Version,
    pub sha256: String,
    pub size: u64,
}

impl Release {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Raw {
            version: String,
            sha256: String,
            size: u64,
        }
        let raw: Raw = serde_json::from_slice(bytes).ok()?;
        let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        let valid = raw.sha256.len() == 64
            && raw.sha256.bytes().all(hex)
            && (1..=MAX_PACKAGE).contains(&raw.size);
        Some(Self {
            version: Version::parse(&raw.version)?,
            sha256: valid.then_some(raw.sha256)?,
            size: raw.size,
        })
    }

    fn json(&self) -> String {
        format!(
            "{{\"version\":\"{}\",\"sha256\":\"{}\",\"size\":{}}}\n",
            self.version, self.sha256, self.size
        )
    }
}

/// What a previous run left behind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Waiting {
    Nothing,
    Ready(Version),
    /// The setup tried this version and gave up.
    Failed(Version),
}

/// Folder beside the installed program, where a new version waits.
#[derive(Clone, Debug)]
pub struct Stage {
    program: PathBuf,
    folder: PathBuf,
}

impl Stage {
    /// None for a copy that runs from another folder than the installed one:
    /// the setup would then replace a different program.
    pub fn find() -> Option<Self> {
        let program = env::current_exe().ok()?.parent()?.to_path_buf();
        let known = installed_folder()?;
        (fs::canonicalize(&program).ok()? == fs::canonicalize(known).ok()?)
            .then(|| Self::beside(&program))
            .flatten()
    }

    fn beside(program: &Path) -> Option<Self> {
        let mut name = program.file_name()?.to_os_string();
        name.push(".update");
        Some(Self {
            program: program.to_path_buf(),
            folder: program.with_file_name(name),
        })
    }

    /// Reads the state, and removes what is of no more use.
    pub fn waiting(&self, current: Version) -> Waiting {
        let plan = fs::read(self.folder.join(PLAN))
            .ok()
            .and_then(|bytes| Release::parse(&bytes));
        let Some(release) = plan else {
            // Perhaps half a download, which can continue.
            return Waiting::Nothing;
        };
        if release.version <= current {
            self.clear();
            Waiting::Nothing
        } else if self.folder.join(FAILED).is_file() {
            Waiting::Failed(release.version)
        } else if self.folder.join(release.version.package()).is_file() {
            Waiting::Ready(release.version)
        } else {
            Waiting::Nothing
        }
    }

    pub fn clear(&self) {
        // Never follow a link out of the folder.
        if fs::symlink_metadata(&self.folder).is_ok_and(|m| m.file_type().is_dir()) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    /// Unfinished file of a version. Those of other versions are removed.
    pub fn partial(&self, version: Version) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.folder)?;
        let name = format!("{}.part", version.package());
        for entry in fs::read_dir(&self.folder)?.flatten() {
            let other = entry.file_name();
            if other.to_string_lossy().ends_with(".part") && other != *name {
                let _ = fs::remove_file(entry.path());
            }
        }
        Ok(self.folder.join(name))
    }

    /// Checks a complete download and makes it the version to install.
    /// A damaged file is removed, so that the next attempt starts again.
    pub fn accept(&self, release: &Release) -> io::Result<bool> {
        let partial = self.partial(release.version)?;
        if sha256(&mut File::open(&partial)?)? != release.sha256 {
            fs::remove_file(&partial)?;
            return Ok(false);
        }
        let package = release.version.package();
        fs::rename(&partial, self.folder.join(&package))?;
        // The plan comes last: it never names a file that is not there.
        let draft = self.folder.join("update.tmp");
        fs::write(&draft, release.json())?;
        fs::rename(&draft, self.folder.join(PLAN))?;
        let _ = fs::remove_file(self.folder.join(FAILED));
        for entry in fs::read_dir(&self.folder)?.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().ends_with(".zip") && name != *package {
                let _ = fs::remove_file(entry.path());
            }
        }
        Ok(true)
    }

    /// Starts the installed setup without a window. It waits for the browser
    /// to end. Nothing else stays running.
    pub fn install(&self, restart: bool) -> io::Result<()> {
        let windows = env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or(io::ErrorKind::NotFound)?;
        let mut setup =
            Command::new(windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        setup
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(self.program.join("setup.ps1"))
            .args(["-Update", "-Quiet", "-Destination"])
            .arg(&self.program);
        if restart {
            setup.arg("-Restart");
        }
        // A process that works in the program folder would block its removal.
        setup
            .current_dir(&windows)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(drop)
    }
}

/// Folder that `tools/setup.ps1` registered for this Windows user.
fn installed_folder() -> Option<PathBuf> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: The names are static null-terminated strings. `size` holds the
    // length of the writable buffer in bytes, and Windows ends the text with a
    // null inside it.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CoeurBrowser"),
            w!("InstallLocation"),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = text.iter().position(|unit| *unit == 0)?;
    let path = PathBuf::from(String::from_utf16(&text[..length]).ok()?);
    (status == 0 && path.is_absolute()).then_some(path)
}

struct Hash(BCRYPT_HASH_HANDLE);

impl Drop for Hash {
    fn drop(&mut self) {
        // SAFETY: The handle came from BCryptCreateHash and is closed once.
        unsafe { BCryptDestroyHash(self.0) };
    }
}

fn sha256(source: &mut impl Read) -> io::Result<String> {
    let check = |status: i32| {
        (status >= 0)
            .then_some(())
            .ok_or_else(|| io::Error::other("SHA-256 is not available"))
    };
    let mut handle: BCRYPT_HASH_HANDLE = null_mut();
    // SAFETY: The algorithm is a constant of Windows, `handle` is writable, and
    // a null object lets Windows allocate its own.
    check(unsafe {
        BCryptCreateHash(
            BCRYPT_SHA256_ALG_HANDLE,
            &mut handle,
            null_mut(),
            0,
            null(),
            0,
            0,
        )
    })?;
    let hash = Hash(handle);
    let mut block = vec![0u8; 256 * 1024];
    loop {
        let read = source.read(&mut block)?;
        if read == 0 {
            break;
        }
        // SAFETY: `read` bytes of the block are initialized, and fit in a u32.
        check(unsafe { BCryptHashData(hash.0, block.as_ptr(), read as u32, 0) })?;
    }
    let mut digest = [0u8; 32];
    // SAFETY: SHA-256 writes exactly the 32 bytes given.
    check(unsafe { BCryptFinishHash(hash.0, digest.as_mut_ptr(), 32, 0) })?;
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_three_numbers_in_order() {
        assert!(version("0.1.10") > version("0.1.9"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("0.1.1").to_string(), "0.1.1");
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
        for bad in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "1.2.x",
            "v1.2.3",
            "1.2.-3",
            "1.2.+3",
            "01.2.3",
            "1..3",
            "1.2.3/..",
            "1.2.99999999999",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_release_needs_a_version_a_hash_and_a_sane_size() {
        let text = |version: &str, hash: &str, size: u64| {
            format!(r#"{{"version":"{version}","sha256":"{hash}","size":{size},"later":1}}"#)
        };
        let good = Release::parse(text("0.1.2", ABC, 3).as_bytes()).unwrap();
        assert_eq!((good.version, good.size), (version("0.1.2"), 3));
        assert_eq!(Release::parse(good.json().as_bytes()), Some(good));
        for bad in [
            text("0.1", ABC, 3),
            text("0.1.2", &ABC[1..], 3),
            text("0.1.2", &ABC.to_uppercase(), 3),
            text("0.1.2", ABC, 0),
            text("0.1.2", ABC, MAX_PACKAGE + 1),
            "<html>".to_owned(),
        ] {
            assert_eq!(Release::parse(bad.as_bytes()), None, "{bad}");
        }
    }

    #[test]
    fn hashes_like_everybody_else() {
        assert_eq!(sha256(&mut &b"abc"[..]).unwrap(), ABC);
    }

    #[test]
    fn only_a_checked_download_waits_and_an_old_one_goes() {
        let root = env::temp_dir().join(format!("coeur-update-{}", std::process::id()));
        let stage = Stage::beside(&root.join("Coeur Browser")).unwrap();
        let release = |text: &str| Release {
            version: version(text),
            sha256: ABC.to_owned(),
            size: 3,
        };
        let now = version("0.1.1");
        let old = stage.partial(version("0.1.2")).unwrap();
        fs::write(&old, b"half").unwrap();
        assert_eq!(stage.waiting(now), Waiting::Nothing);
        let path = stage.partial(version("0.1.3")).unwrap();
        assert!(!old.exists());

        fs::write(&path, b"abd").unwrap();
        assert!(!stage.accept(&release("0.1.3")).unwrap());
        assert!(!path.exists());
        assert_eq!(stage.waiting(now), Waiting::Nothing);

        fs::write(&path, b"abc").unwrap();
        assert!(stage.accept(&release("0.1.3")).unwrap());
        assert_eq!(stage.waiting(now), Waiting::Ready(version("0.1.3")));
        fs::write(stage.folder.join(FAILED), b"").unwrap();
        assert_eq!(stage.waiting(now), Waiting::Failed(version("0.1.3")));

        // A newer version replaces the one that failed.
        fs::write(stage.partial(version("0.1.4")).unwrap(), b"abc").unwrap();
        assert!(stage.accept(&release("0.1.4")).unwrap());
        assert_eq!(stage.waiting(now), Waiting::Ready(version("0.1.4")));
        assert!(!stage.folder.join(version("0.1.3").package()).exists());

        assert_eq!(stage.waiting(version("0.1.4")), Waiting::Nothing);
        assert!(!stage.folder.exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
