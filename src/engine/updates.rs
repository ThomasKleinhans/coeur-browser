//! Asks GitHub for the newest version and downloads it, with Chromium's own
//! network code. Requests run on a file thread, where blocking on the disk
//! harms nobody. They carry no cookie of the profile, because
//! `UR_FLAG_ALLOW_STORED_CREDENTIALS` is absent, and leave nothing in the cache.
use crate::update::{Release, Stage, Version};
use cef::*;
use std::{
    fs::{File, OpenOptions},
    io::{Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    time::Duration,
};

#[cfg(not(feature = "tab-smoke"))]
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const MAX_REPLY: usize = 4096;
const FILE_SHARE_READ: u32 = 1;
/// Chromium holds the background thread back until a first page has loaded.
const THREAD: ThreadId = ThreadId::FILE_USER_VISIBLE;

#[derive(Clone)]
pub struct Order {
    /// Where to download. None only looks for a new version.
    pub stage: Option<Stage>,
    /// Newest version known here, running or waiting.
    pub newest: Version,
    /// Version that could not be installed. It is not downloaded again.
    pub refused: Option<Version>,
}

#[derive(Clone, Copy, Debug)]
pub enum News {
    /// Nothing newer than `Order::newest`.
    Current,
    /// True when its download follows.
    Found(Version, bool),
    Progress(Version, u8),
    Ready(Version),
    CheckFailed,
    /// The next attempt continues the download.
    DownloadFailed(Version),
    /// The whole file arrived and is not the published one.
    Damaged(Version),
}

enum Body {
    Reply(Vec<u8>),
    Package {
        release: Release,
        file: File,
        written: u64,
        started: bool,
        shown: u8,
    },
}

struct Transfer {
    order: Order,
    body: Body,
    broken: bool,
}

/// The request under way, kept only to cancel it.
struct Desk {
    /// A check was asked for since the start.
    used: bool,
    request: Option<Urlrequest>,
    closed: bool,
    /// Told once the canceled request has let go of everything.
    done: Option<mpsc::SyncSender<()>>,
}

static DESK: Mutex<Desk> = Mutex::new(Desk {
    used: false,
    request: None,
    closed: false,
    done: None,
});

fn desk() -> MutexGuard<'static, Desk> {
    DESK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The integration build uses a local server instead, and no other build can.
fn source() -> Option<String> {
    #[cfg(feature = "tab-smoke")]
    return std::env::var("COEUR_BROWSER_UPDATES")
        .ok()
        .filter(|url| crate::is_fixture_url(url));
    #[cfg(not(feature = "tab-smoke"))]
    Some(RELEASES.to_owned())
}

/// Checks and benchmarks set a start page. They must stay without requests.
pub fn automatic() -> bool {
    if cfg!(feature = "tab-smoke") {
        source().is_some()
    } else {
        std::env::var_os("COEUR_BROWSER_URL").is_none()
    }
}

wrap_task! {
    struct Begin { order: Order }
    impl Task {
        fn execute(&self) {
            let address = source().map(|base| format!("{base}/latest/download/coeur-browser-update.json"));
            let body = Body::Reply(Vec::new());
            if !address.is_some_and(|url| request(&url, 0, self.order.clone(), body)) {
                crate::ui::update_news(News::CheckFailed);
            }
        }
    }
}

wrap_task! {
    struct Cancel { done: mpsc::SyncSender<()> }
    impl Task {
        fn execute(&self) {
            let request = {
                let mut desk = desk();
                desk.closed = true;
                desk.done = desk.request.is_some().then(|| self.done.clone());
                desk.request.take()
            };
            match request {
                Some(request) => request.cancel(),
                None => {
                    let _ = self.done.try_send(());
                }
            }
        }
    }
}

/// Runs one check. The answers go to `ui::update_news`.
pub fn check(order: Order) -> bool {
    desk().used = true;
    post_task(THREAD, Some(&mut Begin::new(order))) != 0
}

/// Ends the request under way. Chromium must not stop before this. Call it
/// after the last window has closed: it waits for the other thread.
pub fn stop() {
    if !desk().used {
        return;
    }
    let (done, wait) = mpsc::sync_channel(1);
    if post_task(THREAD, Some(&mut Cancel::new(done))) != 0 {
        let _ = wait.recv_timeout(Duration::from_secs(5));
    }
}

fn request(url: &str, from: u64, order: Order, body: Body) -> bool {
    let Some(mut request) = request_create() else {
        return false;
    };
    request.set_url(Some(&CefString::from(url)));
    let flags = sys::cef_urlrequest_flags_t::UR_FLAG_SKIP_CACHE.0
        | sys::cef_urlrequest_flags_t::UR_FLAG_DISABLE_CACHE.0;
    request.set_flags(flags as _);
    if from > 0 {
        let range = CefString::from(format!("bytes={from}-").as_str());
        request.set_header_by_name(Some(&CefString::from("Range")), Some(&range), 1);
    }
    let transfer = Transfer {
        order,
        body,
        broken: false,
    };
    let mut receiver = Receiver::new(Arc::new(Mutex::new(Some(transfer))));
    let mut desk = desk();
    if desk.closed {
        return true;
    }
    desk.request = urlrequest_create(Some(&mut request), Some(&mut receiver), None);
    desk.request.is_some()
}

wrap_urlrequest_client! {
    struct Receiver { transfer: Arc<Mutex<Option<Transfer>>> }
    impl UrlrequestClient {
        fn on_download_data(&self, request: Option<&mut Urlrequest>, data: *const u8, length: usize) {
            let Some(request) = request else { return };
            if data.is_null() || length == 0 { return; }
            // SAFETY: CEF lends `length` readable bytes for this call only.
            let bytes = unsafe { std::slice::from_raw_parts(data, length) };
            let mut slot = self.transfer.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(transfer) = slot.as_mut().filter(|t| !t.broken) else { return };
            let status = request.response().map_or(0, |r| r.status());
            transfer.broken = transfer.receive(status, bytes).is_none();
            let broken = transfer.broken;
            // Canceling may call back at once.
            drop(slot);
            if broken { request.cancel(); }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let taken = self.transfer.lock().unwrap_or_else(PoisonError::into_inner).take();
            let Some(transfer) = taken else { return };
            {
                let mut desk = desk();
                if desk.closed {
                    drop(transfer);
                    if let Some(done) = desk.done.take() { let _ = done.try_send(()); }
                    return;
                }
                desk.request = None;
            }
            let complete = !transfer.broken && request.is_some_and(|request| {
                request.request_status() == UrlrequestStatus::SUCCESS
                    && request.response().is_some_and(|response| {
                        let url = CefString::from(&response.url()).to_string();
                        // GitHub redirects to its file servers.
                        let safe = url.starts_with("https://") || cfg!(feature = "tab-smoke");
                        safe && matches!(response.status(), 200 | 206)
                    })
            });
            transfer.finish(complete);
        }
    }
}

impl Transfer {
    /// None when the transfer must stop.
    fn receive(&mut self, status: i32, bytes: &[u8]) -> Option<()> {
        match &mut self.body {
            Body::Reply(reply) => (status == 200 && reply.len() + bytes.len() <= MAX_REPLY)
                .then(|| reply.extend_from_slice(bytes)),
            Body::Package {
                release,
                file,
                written,
                started,
                shown,
            } => {
                if !*started {
                    *started = true;
                    match status {
                        206 => {}
                        // The server sends everything again.
                        200 => {
                            file.set_len(0).ok()?;
                            file.seek(SeekFrom::Start(0)).ok()?;
                            *written = 0;
                        }
                        _ => return None,
                    }
                }
                *written += bytes.len() as u64;
                if *written > release.size {
                    return None;
                }
                file.write_all(bytes).ok()?;
                let percent = (*written * 100 / release.size) as u8;
                if percent != *shown {
                    *shown = percent;
                    crate::ui::update_news(News::Progress(release.version, percent));
                }
                Some(())
            }
        }
    }

    fn finish(self, complete: bool) {
        let news = match self.body {
            Body::Reply(reply) => match Release::parse(&reply).filter(|_| complete) {
                None => News::CheckFailed,
                Some(release) if release.version <= self.order.newest => News::Current,
                Some(release) => {
                    let version = release.version;
                    let follows = self.order.stage.is_some() && self.order.refused != Some(version);
                    crate::ui::update_news(News::Found(version, follows));
                    if !follows {
                        return;
                    }
                    match download(self.order, release) {
                        Some(news) => news,
                        None => return,
                    }
                }
            },
            Body::Package {
                release,
                file,
                written,
                ..
            } => {
                let version = release.version;
                let whole = complete && written == release.size && file.sync_all().is_ok();
                drop(file);
                match self.order.stage.filter(|_| whole) {
                    Some(stage) => accept(&stage, &release),
                    None => News::DownloadFailed(version),
                }
            }
        };
        crate::ui::update_news(news);
    }
}

fn accept(stage: &Stage, release: &Release) -> News {
    match stage.accept(release) {
        Ok(true) => News::Ready(release.version),
        Ok(false) => News::Damaged(release.version),
        Err(_) => News::DownloadFailed(release.version),
    }
}

/// Continues where an interrupted download stopped. Returns the news when
/// there is nothing to wait for.
fn download(order: Order, release: Release) -> Option<News> {
    let version = release.version;
    let failed = Some(News::DownloadFailed(version));
    let Some(stage) = &order.stage else {
        return failed;
    };
    // Another Coeur of this user may be downloading it. The first one writes.
    let opened = stage.partial(version).and_then(|path| {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .open(path)?;
        let written = file.seek(SeekFrom::End(0))?;
        Ok((file, written))
    });
    let Ok((file, mut written)) = opened else {
        return failed;
    };
    if written == release.size {
        // Complete, but Coeur quit before the check.
        drop(file);
        return Some(accept(stage, &release));
    }
    if written > release.size {
        if file.set_len(0).is_err() {
            return failed;
        }
        written = 0;
    }
    let url = format!(
        "{}/download/v{version}/{}",
        source().unwrap_or_default(),
        version.package()
    );
    let body = Body::Package {
        release,
        file,
        written,
        started: false,
        shown: u8::MAX,
    };
    if request(&url, written, order, body) {
        None
    } else {
        failed
    }
}
