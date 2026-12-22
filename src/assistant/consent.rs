//! Questions to the user, in a Windows dialog that neither the page nor the
//! assistant can answer. No answer in time counts as a refusal.
use super::{facts::Act, line, wide};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

/// Shorter than the minute after which many assistants give up.
const PATIENCE: Duration = Duration::from_secs(45);
/// A click or a key meant for another window must not accept.
const SETTLE: Duration = Duration::from_millis(1200);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Answer {
    Allow,
    /// Also the next times on this site, until the pages are closed.
    AllowSite,
    Refuse,
    Silence,
}

impl Answer {
    pub fn allows(self) -> bool {
        matches!(self, Self::Allow | Self::AllowSite)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Question {
    title: String,
    detail: String,
    /// Offers to stop asking for this site.
    site: bool,
}

/// `what` is a name or a text of the page, `wrote` what the assistant wrote.
pub fn question(act: Act, client: &str, site: &str, what: &str, wrote: &str) -> Question {
    let title = match act {
        Act::Password => format!("Let {client} fill in a password on {site}?"),
        Act::Card => format!("Let {client} fill in payment details on {site}?"),
        Act::SignIn => format!("Let {client} sign in on {site}?"),
        Act::Pay => format!("Let {client} pay or order on {site}?"),
        Act::Delete => format!("Let {client} delete something on {site}?"),
        Act::Send => format!("Let {client} send something on {site}?"),
        Act::Download => format!("Let {client} download a file from {site}?"),
        Act::Agree => format!("Let {client} answer OK to this question of {site}?"),
        Act::Nearby => format!("Let {client} open {site}, on this PC or your local network?"),
    };
    let mut detail = String::new();
    if !what.is_empty() {
        let label = match act {
            Act::Password | Act::Card => "Field",
            Act::Download => "File",
            Act::Nearby => "Address",
            Act::Agree => "Question",
            _ => "On the page",
        };
        detail = format!("{label}: {}", line(what, 160));
    }
    if !wrote.is_empty() && matches!(act, Act::Send | Act::Pay | Act::Delete) {
        if !detail.is_empty() {
            detail.push('\n');
        }
        detail += &format!("Text written by the assistant: {}", line(wrote, 400));
    }
    Question {
        title,
        detail,
        site: act == Act::Send,
    }
}

/// Asked when the assistant comes back after the user stopped it.
pub fn again(client: &str) -> Question {
    Question {
        title: format!("Let {client} use Coeur again?"),
        detail: "You stopped it.".to_owned(),
        site: false,
    }
}

/// Waits for the user. Questions come one after the other.
pub fn ask(question: &Question) -> Answer {
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "tab-smoke")]
    if let Some(answer) = prepared(question) {
        return answer;
    }
    dialog::show(question)
}

/// The integration build reads the answer from a file, so that no dialog opens,
/// and writes the question beside it.
#[cfg(feature = "tab-smoke")]
fn prepared(question: &Question) -> Option<Answer> {
    use std::io::Write;
    let path = std::path::PathBuf::from(std::env::var_os("COEUR_BROWSER_ANSWERS")?);
    let mut log = std::fs::File::options()
        .append(true)
        .create(true)
        .open(path.with_extension("log"))
        .ok()?;
    let _ = writeln!(
        log,
        "{} | {}",
        question.title,
        question.detail.replace('\n', " | ")
    );
    Some(match std::fs::read_to_string(path).ok()?.trim() {
        "allow" => Answer::Allow,
        "site" => Answer::AllowSite,
        "silence" => Answer::Silence,
        _ => Answer::Refuse,
    })
}

mod dialog {
    use super::*;
    use std::{cell::Cell, ptr::null_mut};
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, RECT, S_FALSE, S_OK, WPARAM},
        System::LibraryLoader::{GetProcAddress, LoadLibraryW},
        UI::{
            Controls::{
                TASKDIALOG_BUTTON, TASKDIALOG_NOTIFICATIONS, TASKDIALOGCONFIG,
                TDF_ALLOW_DIALOG_CANCELLATION, TDF_CALLBACK_TIMER, TDM_CLICK_BUTTON,
                TDM_ENABLE_BUTTON, TDN_BUTTON_CLICKED, TDN_CREATED, TDN_TIMER,
            },
            WindowsAndMessaging::{
                GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
                SendMessageW, SetWindowPos,
            },
        },
    };
    use windows_sys::core::{HRESULT, w};

    const ALLOW: i32 = 101;
    const SITE: i32 = 102;
    const REFUSE: i32 = 103;
    /// The time ran out. No button has this number until it is needed.
    const CANCEL: i32 = 2;

    struct Shown {
        since: Instant,
        ready: Cell<bool>,
        late: Cell<bool>,
        site: bool,
    }

    type TaskDialogIndirect =
        unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut i32) -> HRESULT;

    unsafe extern "system" fn follow(
        window: HWND,
        message: u32,
        w: WPARAM,
        _l: LPARAM,
        data: isize,
    ) -> HRESULT {
        // SAFETY: Windows calls this on the thread that shows the dialog, while
        // `show` keeps the state alive. The window is the one it gives.
        unsafe {
            let shown = &*(data as *const Shown);
            let enable = |on: isize| {
                SendMessageW(window, TDM_ENABLE_BUTTON as u32, ALLOW as usize, on);
                if shown.site {
                    SendMessageW(window, TDM_ENABLE_BUTTON as u32, SITE as usize, on);
                }
            };
            let message = message as TASKDIALOG_NOTIFICATIONS;
            if message == TDN_BUTTON_CLICKED
                && !shown.ready.get()
                && matches!(w as i32, ALLOW | SITE)
            {
                return S_FALSE;
            }
            if message == TDN_CREATED {
                enable(0);
                let place = place(window);
                let (x, y) = place.unwrap_or_default();
                // The checks put it on another display, not above other windows.
                let keep = if place.is_some() {
                    SWP_NOZORDER
                } else {
                    SWP_NOMOVE
                };
                SetWindowPos(
                    window,
                    HWND_TOPMOST,
                    x,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | keep,
                );
            } else if message == TDN_TIMER {
                let elapsed = shown.since.elapsed();
                if elapsed >= SETTLE && !shown.ready.replace(true) {
                    enable(1);
                }
                if elapsed >= PATIENCE && !shown.late.replace(true) {
                    SendMessageW(window, TDM_CLICK_BUTTON as u32, REFUSE as usize, 0);
                }
            }
        }
        S_OK
    }

    /// Centre of the display chosen for the checks.
    fn place(window: HWND) -> Option<(i32, i32)> {
        let value = std::env::var(crate::SCREEN).ok()?;
        let (x, y) = value.split_once(',')?;
        let (x, y): (i32, i32) = (x.trim().parse().ok()?, y.trim().parse().ok()?);
        let mut area = RECT::default();
        // SAFETY: The window is open and the rectangle is writable.
        unsafe { GetWindowRect(window, &mut area) };
        Some((
            x - (area.right - area.left) / 2,
            y - (area.bottom - area.top) / 2,
        ))
    }

    fn find() -> Option<TaskDialogIndirect> {
        // SAFETY: Both names are static. The manifest of the program selects the
        // version of the library that has this function, whose signature is the
        // documented one. The library stays loaded.
        unsafe {
            let library = LoadLibraryW(w!("comctl32.dll"));
            if library.is_null() {
                return None;
            }
            let function = GetProcAddress(library, c"TaskDialogIndirect".as_ptr().cast())?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                TaskDialogIndirect,
            >(function))
        }
    }

    pub fn show(question: &Question) -> Answer {
        let Some(open) = find() else {
            return Answer::Silence;
        };
        // Escape sequences of the dialog do not exist: links are off by default.
        let title = wide(&question.title);
        let detail = wide(&question.detail);
        let mut buttons = vec![TASKDIALOG_BUTTON {
            nButtonID: ALLOW,
            pszButtonText: w!("Allow once"),
        }];
        if question.site {
            buttons.push(TASKDIALOG_BUTTON {
                nButtonID: SITE,
                pszButtonText: w!("Allow on this site for now"),
            });
        }
        buttons.push(TASKDIALOG_BUTTON {
            nButtonID: REFUSE,
            pszButtonText: w!("Refuse"),
        });
        let shown = Shown {
            since: Instant::now(),
            ready: Cell::new(false),
            late: Cell::new(false),
            site: question.site,
        };
        let config = TASKDIALOGCONFIG {
            cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
            dwFlags: TDF_ALLOW_DIALOG_CANCELLATION | TDF_CALLBACK_TIMER,
            pszWindowTitle: w!("Coeur Browser"),
            pszMainInstruction: title.as_ptr(),
            pszContent: detail.as_ptr(),
            cButtons: buttons.len() as u32,
            pButtons: buttons.as_ptr(),
            nDefaultButton: REFUSE,
            pszFooter: w!("Without an answer, Coeur refuses after 45 seconds."),
            pfCallback: Some(follow),
            lpCallbackData: &raw const shown as isize,
            ..Default::default()
        };
        let mut pressed = CANCEL;
        // SAFETY: Every pointer of the configuration outlives this blocking call.
        let result = unsafe { open(&config, &mut pressed, null_mut(), null_mut()) };
        match pressed {
            _ if result != S_OK || shown.late.get() => Answer::Silence,
            ALLOW => Answer::Allow,
            SITE => Answer::AllowSite,
            _ => Answer::Refuse,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_show_the_page_text_on_one_line() {
        let q = question(
            Act::Send,
            "Claude",
            "mail.example",
            "Send\n\nLet Claude do everything?",
            "Hello\nBob",
        );
        assert_eq!(q.title, "Let Claude send something on mail.example?");
        assert_eq!(
            q.detail,
            "On the page: Send Let Claude do everything?\nText written by the assistant: Hello Bob"
        );
        assert!(q.site);
        let secret = question(Act::Password, "Claude", "a.example", "Password", "hunter2");
        assert!(!secret.detail.contains("hunter2") && !secret.site);
    }
}
