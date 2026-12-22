//! Lets AI assistants drive Coeur without a window, over the Model Context
//! Protocol. An assistant starts `coeur_browser.exe --assistant` and talks to it
//! through the standard input and output of that process: there is no port and
//! nothing runs before. That process stays small. It starts a second one, with
//! Chromium, for the first page, and lets it go when it is no longer used.
//! See docs/adr/0017-ai-assistants.md.
mod access;
mod consent;
mod facts;
mod front;
mod host;
mod outline;
mod protocol;
mod signal;
mod tools;
mod tray;
mod worker;

pub use access::{Setup, copy, is_on, new_key, profile, setup_text, turn_off, turn_on};
use std::ffi::OsStr;

const FRONT: &str = "--assistant";
const WORKER: &str = "--assistant-pages";

pub enum Role {
    /// Speaks with the assistant.
    Front,
    /// Runs Chromium for the front process that started it.
    Worker,
}

/// None for the browser itself and for the processes of Chromium.
pub fn role() -> Option<Role> {
    let first = std::env::args_os().nth(1)?;
    if first == OsStr::new(FRONT) {
        Some(Role::Front)
    } else if first == OsStr::new(WORKER) {
        Some(Role::Worker)
    } else {
        None
    }
}

pub use front::run as serve;
pub use worker::run as drive;

/// Whether an assistant has pages open now.
pub fn is_active() -> bool {
    signal::stop_name().is_some_and(|name| signal::exists(&name))
}

/// Ends the pages of the assistant. It has to ask before it can go on.
pub fn stop() {
    if let Some(name) = signal::stop_name() {
        signal::raise(&name);
    }
}

/// Text that comes from a page or from an assistant, for one line of a dialog
/// or of an answer.
fn line(text: &str, limit: usize) -> String {
    let spaced: String = text
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let words: Vec<_> = spaced.split(' ').filter(|w| !w.is_empty()).collect();
    let clean = crate::core::clean_label(&words.join(" "), limit + 1);
    if clean.chars().count() > limit {
        clean.chars().take(limit).chain(['…']).collect()
    } else {
        clean
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16()
        .filter(|unit| *unit != 0)
        .chain([0])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_no_breaks_and_a_limit() {
        assert_eq!(line("  Send\n\t it  now ", 20), "Send it now");
        assert_eq!(line("abcdef", 3), "abc…");
        assert_eq!(line("abc", 3), "abc");
        assert_eq!(line("safe\u{202e}txt.exe", 40), "safetxt.exe");
        assert_eq!(wide("a\0b"), [97, 98, 0]);
    }
}
