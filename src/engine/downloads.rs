//! Every download goes through the Windows save dialog, so a page can never
//! write a file alone. Chromium transfers it and marks it as coming from the web.
use super::*;
use crate::core::{Progress, file_name};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
};

// CEF UI thread only. Callbacks leave the map when their download ends.
thread_local! {
    static RUNNING: RefCell<HashMap<u32, DownloadItemCallback>> = RefCell::new(HashMap::new());
    static CHOOSING: Cell<Option<(Id, u32)>> = const { Cell::new(None) };
}

pub fn cancel_download(id: u32) {
    // CEF can report the cancellation before returning. Release the map first.
    let callback = RUNNING.with_borrow(|running| running.get(&id).cloned());
    if let Some(callback) = callback {
        callback.cancel();
    }
}

/// The save dialog goes away with its page and may never report back.
pub(super) fn browser_closed(id: Id) {
    if CHOOSING.get().is_some_and(|(owner, _)| owner == id) {
        CHOOSING.set(None);
    }
}

fn refuse(id: Id, reason: &str) {
    event(id, Event::Error(reason.into()));
}

wrap_download_handler! {
    pub struct Transfers { id: Id }
    impl DownloadHandler {
        fn can_download(
            &self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>,
        ) -> i32 {
            event(self.id, Event::Interaction);
            if CHOOSING.get().is_some() {
                refuse(self.id, "Download blocked: choose where to save the previous file first.");
                return 0;
            }
            1
        }

        fn on_before_download(
            &self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>,
            name: Option<&CefString>, callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            // Returning 1 without calling the callback cancels the download.
            let (Some(item), Some(callback)) = (item, callback) else { return 1 };
            if CHOOSING.get().is_some() {
                refuse(self.id, "Download blocked: choose where to save the previous file first.");
                return 1;
            }
            let Some(folder) = crate::storage::downloads_folder() else {
                refuse(self.id, "Download blocked: the Downloads folder is not available.");
                return 1;
            };
            let name = file_name(&name.map(ToString::to_string).unwrap_or_default());
            let Some(path) = folder.join(name).to_str().map(CefString::from) else { return 1 };
            CHOOSING.set(Some((self.id, item.id())));
            // The integration build has nobody to answer the dialog.
            let dialog = i32::from(!cfg!(feature = "tab-smoke"));
            callback.cont(Some(&path), dialog);
            1
        }

        fn on_download_updated(
            &self, _browser: Option<&mut Browser>, item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = item.filter(|item| item.is_valid() != 0) else { return };
            let id = item.id();
            let path = PathBuf::from(CefString::from(&item.full_path()).to_string());
            let progress = if item.is_complete() != 0 {
                Progress::Done
            } else if let Some(reason) = failure(item.interrupt_reason()) {
                // CEF gives the reason once, then reports a cancellation.
                Progress::Failed(reason)
            } else if item.is_canceled() != 0 || item.is_interrupted() != 0 {
                Progress::Canceled
            } else {
                Progress::Active
            };
            let ended = progress != Progress::Active;
            if CHOOSING.get().is_some_and(|(_, chosen)| chosen == id) && (ended || !path.as_os_str().is_empty()) {
                CHOOSING.set(None);
            }
            RUNNING.with_borrow_mut(|running| {
                if ended {
                    running.remove(&id);
                } else if let Some(callback) = callback {
                    running.insert(id, callback.clone());
                }
            });
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| file_name(&CefString::from(&item.suggested_file_name()).to_string()));
            event(self.id, Event::Download(Download {
                id,
                path,
                name,
                received: item.received_bytes().max(0) as u64,
                total: item.total_bytes().max(0) as u64,
                speed: item.current_speed().max(0) as u64,
                progress,
            }));
        }
    }
}

fn failure(reason: DownloadInterruptReason) -> Option<&'static str> {
    Some(match reason {
        DownloadInterruptReason::NONE
        | DownloadInterruptReason::USER_CANCELED
        | DownloadInterruptReason::USER_SHUTDOWN => return None,
        DownloadInterruptReason::FILE_NO_SPACE => "failed: the disk is full",
        DownloadInterruptReason::FILE_ACCESS_DENIED => {
            "failed: Windows refused access to the folder"
        }
        DownloadInterruptReason::FILE_NAME_TOO_LONG => "failed: the file name is too long",
        DownloadInterruptReason::FILE_TOO_LARGE => "failed: the file is too large for this disk",
        DownloadInterruptReason::FILE_VIRUS_INFECTED
        | DownloadInterruptReason::FILE_BLOCKED
        | DownloadInterruptReason::FILE_SECURITY_CHECK_FAILED => "blocked by Windows security",
        DownloadInterruptReason::NETWORK_FAILED
        | DownloadInterruptReason::NETWORK_TIMEOUT
        | DownloadInterruptReason::NETWORK_DISCONNECTED
        | DownloadInterruptReason::NETWORK_SERVER_DOWN => "failed: the connection was lost",
        _ => "failed: the server or the disk interrupted it",
    })
}
