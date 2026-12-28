mod assistant;
mod clipboard;
mod controls;
mod core;
mod engine;
mod import;
mod monitor;
mod policy;
mod storage;
mod ui;
mod update;
mod vault;

use cef::{CefString, LogSeverity, MainArgs, Settings, sys};
use std::{env, ffi::c_void, path::PathBuf};

/// Chooses the display of the window. No dialog may open elsewhere then.
pub(crate) const SCREEN: &str = "COEUR_BROWSER_SCREEN";

fn is_fixture_url(url: &str) -> bool {
    let Some((port, _)) = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|n| n != 0)
        && !url.chars().any(char::is_control)
}

pub(crate) fn profile_path() -> Option<PathBuf> {
    let path = match env::var_os("COEUR_BROWSER_PROFILE") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var_os("LOCALAPPDATA")?).join("CoeurBrowser"),
    };
    path.is_absolute().then_some(path)
}

// SAFETY: The sole export matches cef_sandbox_win.h. The matching bootstrap
// owns the sandbox object and calls us on each process's main thread.
#[unsafe(no_mangle)]
unsafe extern "C" fn RunWinMain(
    instance: sys::HINSTANCE,
    _command_line: *mut u16,
    _show: i32,
    sandbox: *mut u8,
    _version_info: *mut c_void,
) -> i32 {
    std::panic::catch_unwind(|| run(MainArgs { instance }, sandbox)).unwrap_or(1)
}

fn run(args: MainArgs, sandbox: *mut u8) -> i32 {
    if sandbox.is_null() || cef::api_hash(sys::CEF_API_VERSION_LAST, 0).is_null() {
        return 1;
    }
    match assistant::role() {
        Some(assistant::Role::Front) => return assistant::serve(),
        Some(assistant::Role::Worker) => return assistant::drive(&args, sandbox),
        None => {}
    }
    let exit = cef::execute_process(Some(&args), Some(&mut engine::child_app()), sandbox);
    if exit >= 0 {
        return exit;
    }

    let url = match env::var("COEUR_BROWSER_URL") {
        Ok(url) if is_fixture_url(&url) => url,
        Err(env::VarError::NotPresent) => "https://example.com/".to_owned(),
        _ => return 1,
    };
    let Some(profile) = profile_path() else {
        return 1;
    };
    let Some(path) = profile.to_str() else {
        return 1;
    };
    storage::erase_pending(&profile);
    let settings = Settings {
        no_sandbox: 0,
        command_line_args_disabled: 1,
        log_severity: LogSeverity::DISABLE,
        root_cache_path: CefString::from(path),
        cache_path: CefString::from(path),
        ..Default::default()
    };
    if cef::initialize(
        Some(&args),
        Some(&settings),
        Some(&mut engine::app()),
        sandbox,
    ) == 0
    {
        return cef::get_exit_code();
    }
    drop(settings);

    // Load only after CEF has established exclusive profile ownership. A
    // malformed snapshot must never be overwritten by a fallback session.
    let outcome = run_session(&profile, &url);
    engine::updates::stop();
    vault::stop();
    cef::shutdown();
    storage::erase_pending(&profile);
    ui::install_update();
    if let Err(failure) = outcome {
        if env::var_os(SCREEN).is_none() {
            storage::report_failure(matches!(failure, Failure::Window));
        }
        return 1;
    }
    0
}

enum Failure {
    Window,
    Snapshot,
}

fn run_session(profile: &std::path::Path, url: &str) -> Result<(), Failure> {
    let mut session = core::Session::load(profile, url).map_err(|_| Failure::Snapshot)?;
    // The rules are read while the window opens.
    if !session.blocking_off {
        engine::load_rules();
    }
    if session.tabs.is_empty() {
        session.new_tab(url.to_owned());
    }
    if !ui::open(session, url) {
        return Err(Failure::Window);
    }
    cef::run_message_loop();
    let session = ui::finish().ok_or(Failure::Window)?;
    session.save(profile).map_err(|_| Failure::Snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_http_fixture_with_explicit_port() {
        assert!(is_fixture_url("http://127.0.0.1:4567/fixture?mode=idle"));
    }

    #[test]
    fn rejects_invalid_or_external_fixture_origins() {
        for url in [
            "http://127.0.0.1:0/",
            "http://127.0.0.1:65536/",
            "http://127.0.0.1:80@other.test/",
            "http://127.0.0.1.evil.test:80/",
            "file:///C:/",
            "javascript:alert(1)",
        ] {
            assert!(!is_fixture_url(url));
        }
    }
}
