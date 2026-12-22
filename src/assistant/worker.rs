//! The process that has the pages, without any window of its own. It ends after
//! a pause, when the front process ends, or when the user stops it.
use super::{
    access,
    front::{Order, Report, end},
    host,
    protocol::Outcome,
    signal, tools, tray,
};
use crate::{engine, storage};
use cef::{CefString, LogSeverity, MainArgs, Settings};
use std::{
    io::{BufRead, Write},
    sync::{
        Mutex,
        atomic::{AtomicI32, AtomicU64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

/// Pages stop drawing after the first pause, and close after the second.
const REST: Duration = Duration::from_secs(10);
const UNUSED: Duration = Duration::from_secs(if cfg!(feature = "tab-smoke") {
    20
} else {
    5 * 60
});

static CODE: AtomicI32 = AtomicI32::new(end::UNUSED);
static RUNNING: AtomicU64 = AtomicU64::new(0);

struct Task {
    number: u64,
    client: String,
    tool: String,
    arguments: serde_json::Value,
}

pub fn run(args: &MainArgs, sandbox: *mut u8) -> i32 {
    if access::check().is_err() {
        return end::REFUSED;
    }
    let Some(root) = crate::profile_path() else {
        return end::FAILED;
    };
    let Some(name) = signal::stop_name() else {
        return end::FAILED;
    };
    // The pages of an assistant that has just left take a moment to close.
    let mut tries = 15;
    let stop = loop {
        match signal::Event::open(&name) {
            Some((stop, false)) => break stop,
            Some(_) if tries == 0 => return end::BUSY,
            Some(_) => tries -= 1,
            None => return end::FAILED,
        }
        thread::sleep(Duration::from_millis(200));
    };
    let profile = access::profile(&root);
    let Some(path) = profile.to_str().map(CefString::from) else {
        return end::FAILED;
    };
    storage::erase_pending(&profile);
    engine::load_rules();
    let settings = Settings {
        no_sandbox: 0,
        command_line_args_disabled: 1,
        windowless_rendering_enabled: 1,
        log_severity: LogSeverity::DISABLE,
        root_cache_path: path.clone(),
        cache_path: path,
        ..Default::default()
    };
    let mut app = engine::app_without_window();
    if cef::initialize(Some(args), Some(&settings), Some(&mut app), sandbox) == 0 {
        return end::FAILED;
    }
    // Raised by the settings, and by the icon near the clock.
    thread::spawn(move || {
        if stop.wait() {
            CODE.store(end::STOPPED, Ordering::Relaxed);
            host::end();
            // Whatever the pages are doing, the user has the last word.
            thread::sleep(Duration::from_secs(3));
            std::process::exit(end::STOPPED);
        }
    });
    host::on_ui(|| {
        engine::set_preferences();
        let (tasks, queue) = mpsc::channel();
        thread::spawn(move || listen(&tasks));
        thread::spawn(move || {
            work(&queue);
            host::end();
        });
    });
    cef::run_message_loop();
    tray::hide();
    cef::shutdown();
    storage::erase_pending(&profile);
    CODE.load(Ordering::Relaxed)
}

/// Numbers of the calls that the assistant gave up.
static DROPPED: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn listen(tasks: &mpsc::Sender<Task>) {
    for text in std::io::stdin().lock().lines() {
        let Ok(text) = text else { break };
        match serde_json::from_str(&text) {
            Ok(Order::Call {
                number,
                client,
                tool,
                arguments,
            }) => {
                let task = Task {
                    number,
                    client,
                    tool,
                    arguments,
                };
                if tasks.send(task).is_err() {
                    break;
                }
            }
            Ok(Order::Cancel(number)) => {
                if RUNNING.load(Ordering::Relaxed) == number {
                    host::CANCELLED.store(true, Ordering::Relaxed);
                } else if let Ok(mut dropped) = DROPPED.lock() {
                    dropped.push(number);
                }
            }
            Err(_) => {}
        }
    }
    // The front process has ended.
    host::end();
}

fn work(queue: &mpsc::Receiver<Task>) {
    let mut last = Instant::now();
    let mut resting = false;
    loop {
        let pause = if resting { UNUSED } else { REST }.saturating_sub(last.elapsed());
        match queue.recv_timeout(pause) {
            Ok(task) => {
                if DROPPED.lock().is_ok_and(|list| list.contains(&task.number)) {
                    continue;
                }
                host::CANCELLED.store(false, Ordering::Relaxed);
                RUNNING.store(task.number, Ordering::Relaxed);
                host::with(|pages| pages.client.clone_from(&task.client));
                tray::show(&task.client);
                if resting {
                    host::on_ui(|| host::show(false));
                    resting = false;
                }
                let outcome = tools::run(&task.tool, &task.arguments);
                RUNNING.store(0, Ordering::Relaxed);
                if host::ended() {
                    return;
                }
                report(task.number, outcome);
                last = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) if resting => return,
            Err(RecvTimeoutError::Timeout) => {
                resting = true;
                host::on_ui(|| host::show(true));
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn report(number: u64, outcome: Outcome) {
    if let Ok(text) = serde_json::to_string(&Report { number, outcome }) {
        let mut output = std::io::stdout().lock();
        let _ = writeln!(output, "{text}").and_then(|()| output.flush());
    }
}
