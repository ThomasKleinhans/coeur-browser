//! Requests to the password server, with the HTTPS of Windows. They run on the
//! thread of a job, never on the UI thread, and share nothing with the pages:
//! no cookies, no cache, no sign-in of the profile.
use std::{ffi::c_void, mem::transmute, ptr::null, ptr::null_mut, sync::OnceLock};
use url::Url;
use windows_sys::Win32::{
    Foundation::GetLastError,
    Networking::WinHttp::{
        ERROR_WINHTTP_SECURE_FAILURE, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE,
        WINHTTP_OPTION_DECOMPRESSION, WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    },
    System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
};
use windows_sys::core::{BOOL, PCWSTR, s, w};
use zeroize::Zeroizing;

/// More than any vault, and little enough for this PC.
const LARGEST: usize = 64 << 20;
const TIMEOUT: i32 = 30_000;
/// Gzip and deflate, which Windows opens by itself.
const COMPRESSED: u32 = 3;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    /// The server cannot be reached.
    Unreachable,
    /// Its certificate is not valid.
    Insecure,
}

pub struct Reply {
    pub status: u32,
    pub body: Zeroizing<Vec<u8>>,
}

type Handle = *mut c_void;

/// Windows loads this library when the first request is made. Importing it would
/// load it in every process of Coeur, with the module off too.
struct Library {
    open: unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, u32) -> Handle,
    timeouts: unsafe extern "system" fn(Handle, i32, i32, i32, i32) -> BOOL,
    connect: unsafe extern "system" fn(Handle, PCWSTR, u16, u32) -> Handle,
    request: unsafe extern "system" fn(
        Handle,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        PCWSTR,
        *const PCWSTR,
        u32,
    ) -> Handle,
    option: unsafe extern "system" fn(Handle, u32, *const c_void, u32) -> BOOL,
    send: unsafe extern "system" fn(Handle, PCWSTR, u32, *const c_void, u32, u32, usize) -> BOOL,
    receive: unsafe extern "system" fn(Handle, *mut c_void) -> BOOL,
    query: unsafe extern "system" fn(Handle, u32, PCWSTR, *mut c_void, *mut u32, *mut u32) -> BOOL,
    read: unsafe extern "system" fn(Handle, *mut c_void, u32, *mut u32) -> BOOL,
    close: unsafe extern "system" fn(Handle) -> BOOL,
}

#[expect(
    clippy::missing_transmute_annotations,
    reason = "each type is the one of its field"
)]
fn library() -> Option<&'static Library> {
    static LIBRARY: OnceLock<Option<Library>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            // SAFETY: The library comes from the folder of Windows and stays
            // loaded. The names are null-terminated, and each type is that of
            // the function in the documentation of Windows.
            unsafe {
                let module =
                    LoadLibraryExW(w!("winhttp.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
                if module.is_null() {
                    return None;
                }
                macro_rules! find {
                    ($name:literal) => {
                        transmute(GetProcAddress(module, s!($name))?)
                    };
                }
                Some(Library {
                    open: find!("WinHttpOpen"),
                    timeouts: find!("WinHttpSetTimeouts"),
                    connect: find!("WinHttpConnect"),
                    request: find!("WinHttpOpenRequest"),
                    option: find!("WinHttpSetOption"),
                    send: find!("WinHttpSendRequest"),
                    receive: find!("WinHttpReceiveResponse"),
                    query: find!("WinHttpQueryHeaders"),
                    read: find!("WinHttpReadData"),
                    close: find!("WinHttpCloseHandle"),
                })
            }
        })
        .as_ref()
}

struct Owned(&'static Library, Handle);

impl Owned {
    fn new(library: &'static Library, handle: Handle) -> Result<Self, Failure> {
        if handle.is_null() {
            Err(Failure::Unreachable)
        } else {
            Ok(Self(library, handle))
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: The handle was given by this library and is closed once.
        unsafe { (self.0.close)(self.1) };
    }
}

fn wide(text: &str) -> Zeroizing<Vec<u16>> {
    Zeroizing::new(text.encode_utf16().chain([0]).collect())
}

/// Only HTTPS, or this PC itself.
pub fn allowed(url: &Url) -> bool {
    let own = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.scheme() == "https" || (url.scheme() == "http" && own))
}

/// Each header ends without a line break. A redirect is an answer like another.
pub fn send(method: &str, url: &Url, headers: &[&str], body: &[u8]) -> Result<Reply, Failure> {
    const NONE: PCWSTR = null();
    if !allowed(url) || headers.iter().any(|h| h.contains(['\r', '\n', '\0'])) {
        return Err(Failure::Unreachable);
    }
    let library = library().ok_or(Failure::Unreachable)?;
    let secure = url.scheme() == "https";
    let host = wide(url.host_str().unwrap_or_default());
    let port = url.port_or_known_default().unwrap_or(443);
    let target = wide(&url[url::Position::BeforePath..url::Position::AfterQuery]);
    let method = wide(method);
    let headers = wide(&headers.join("\r\n"));
    let agent = wide(concat!("Coeur-Browser/", env!("CARGO_PKG_VERSION")));
    let size = u32::try_from(body.len()).map_err(|_| Failure::Unreachable)?;
    // SAFETY: Every handle is checked, closed once by `Owned` and outlives the
    // ones made from it. All texts are null-terminated and, like the body and
    // the options, alive during the calls, which are synchronous.
    unsafe {
        let session = Owned::new(
            library,
            (library.open)(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                NONE,
                NONE,
                0,
            ),
        )?;
        (library.timeouts)(session.1, TIMEOUT, TIMEOUT, TIMEOUT, TIMEOUT);
        let server = Owned::new(
            library,
            (library.connect)(session.1, host.as_ptr(), port, 0),
        )?;
        let request = Owned::new(
            library,
            (library.request)(
                server.1,
                method.as_ptr(),
                target.as_ptr(),
                NONE,
                NONE,
                null(),
                if secure { WINHTTP_FLAG_SECURE } else { 0 },
            ),
        )?;
        let set = |option: u32, value: u32| {
            (library.option)(request.1, option, (&raw const value).cast(), 4) != 0
        };
        // The credentials in a request must not follow a redirect elsewhere.
        if !set(
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        ) || !set(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
        ) {
            return Err(Failure::Unreachable);
        }
        set(WINHTTP_OPTION_DECOMPRESSION, COMPRESSED);
        let sent = (library.send)(
            request.1,
            headers.as_ptr(),
            u32::MAX,
            body.as_ptr().cast(),
            size,
            size,
            0,
        ) != 0
            && (library.receive)(request.1, null_mut()) != 0;
        if !sent {
            return Err(if GetLastError() == ERROR_WINHTTP_SECURE_FAILURE {
                Failure::Insecure
            } else {
                Failure::Unreachable
            });
        }
        let (mut status, mut length) = (0u32, 4u32);
        let known = (library.query)(
            request.1,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            NONE,
            (&raw mut status).cast(),
            &mut length,
            null_mut(),
        );
        if known == 0 {
            return Err(Failure::Unreachable);
        }
        let mut body = Zeroizing::new(Vec::new());
        let mut part = Zeroizing::new(vec![0u8; 64 << 10]);
        loop {
            let mut count = 0;
            let read = (library.read)(
                request.1,
                part.as_mut_ptr().cast(),
                part.len() as u32,
                &mut count,
            );
            if read == 0 || body.len() + count as usize > LARGEST {
                return Err(Failure::Unreachable);
            }
            if count == 0 {
                return Ok(Reply { status, body });
            }
            body.extend_from_slice(&part[..count as usize]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[test]
    fn only_https_or_this_pc() {
        for (url, good) in [
            ("https://api.bitwarden.com/sync", true),
            ("http://127.0.0.1:8000/", true),
            ("http://localhost/", true),
            ("http://api.bitwarden.com/", false),
            ("http://127.0.0.1.evil.test/", false),
            ("https://a:b@vault.example/", false),
            ("file:///C:/", false),
        ] {
            assert_eq!(allowed(&Url::parse(url).unwrap()), good, "{url}");
        }
    }

    #[test]
    fn sends_a_request_and_does_not_follow_a_redirect() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut text = Vec::new();
            let mut part = [0; 1024];
            while !text.ends_with(b"a=1&b=2") {
                let count = stream.read(&mut part).unwrap();
                assert!(count > 0);
                text.extend_from_slice(&part[..count]);
            }
            stream
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: /stolen\r\nSet-Cookie: a=b\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello")
                .unwrap();
            String::from_utf8(text).unwrap()
        });
        let url = Url::parse(&format!("http://127.0.0.1:{port}/connect/token?x=1")).unwrap();
        let reply = send("POST", &url, &["X-Test: yes"], b"a=1&b=2").unwrap();
        assert_eq!((reply.status, reply.body.as_slice()), (302, &b"hello"[..]));
        let asked = thread.join().unwrap();
        assert!(
            asked.starts_with("POST /connect/token?x=1 HTTP/1.1\r\n"),
            "{asked}"
        );
        assert!(asked.contains("X-Test: yes\r\n") && asked.contains("User-Agent: Coeur-Browser/"));
        // Nothing listens there any more.
        assert!(send("GET", &url, &[], b"").is_err());
        assert!(send("GET", &url, &["A: b\r\nC: d"], b"").is_err());
    }
}
