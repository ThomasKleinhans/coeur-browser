//! The process that an assistant starts and keeps. It waits for requests with
//! almost no memory, and has the pages opened by a second process.
use super::{
    access,
    consent::{self, Answer},
    protocol::{self, Call, Incoming, Outcome},
    signal,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env,
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex, MutexGuard, mpsc},
    thread,
    time::Duration,
};

/// How the process with the pages ended.
pub mod end {
    pub const UNUSED: i32 = 0;
    pub const FAILED: i32 = 1;
    pub const STOPPED: i32 = 3;
    pub const BUSY: i32 = 4;
    pub const REFUSED: i32 = 5;
}

/// From this process to the one with the pages, one line each.
#[derive(Debug, Deserialize, Serialize)]
pub enum Order {
    Call {
        number: u64,
        client: String,
        tool: String,
        arguments: Value,
    },
    Cancel(u64),
}

/// The way back.
#[derive(Debug, Deserialize, Serialize)]
pub struct Report {
    pub number: u64,
    pub outcome: Outcome,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Leave {
    Free,
    /// The user stopped the assistant, which has to ask before it goes on.
    Stopped,
    /// The user refused that too.
    Refused,
}

struct State {
    /// Its number, and the way to it.
    worker: Option<(u64, ChildStdin)>,
    workers: u64,
    /// With the number of the process that has each call.
    waiting: BTreeMap<u64, (u64, Call)>,
    count: u64,
    client: Option<String>,
    leave: Leave,
}

type Shared = Arc<Mutex<State>>;

fn lock(state: &Shared) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

fn say(value: &Value) {
    let mut output = std::io::stdout().lock();
    // Nobody listens any more when this fails, and the input ends too.
    let _ = writeln!(output, "{value}").and_then(|()| output.flush());
}

/// Returns when the assistant closes the input.
pub fn run() -> i32 {
    let state = Arc::new(Mutex::new(State {
        worker: None,
        workers: 0,
        waiting: BTreeMap::new(),
        count: 0,
        client: None,
        leave: Leave::Free,
    }));
    give_way(state.clone());
    // One call at a time, so that the answers to `ping` do not wait for a page.
    let (calls, queue) = mpsc::channel();
    let caller = state.clone();
    thread::spawn(move || {
        for call in queue {
            begin(&caller, call);
        }
    });
    let mut input = std::io::stdin().lock();
    let mut line = Vec::new();
    while matches!(input.read_until(b'\n', &mut line), Ok(1..)) {
        let text = String::from_utf8_lossy(&line);
        let text = text.trim();
        if !text.is_empty() {
            if let Some(name) = protocol::introduced(text) {
                lock(&state).client = Some(name);
            }
            match protocol::read(text) {
                Incoming::Answer(value) => say(&value),
                Incoming::Call(call) => drop(calls.send(call)),
                Incoming::Cancel(id) => cancel(&state, &id),
                Incoming::Nothing => {}
            }
        }
        line.clear();
    }
    // Closing its input ends the other process.
    lock(&state).worker = None;
    0
}

/// Ends this process when the setup needs the program files, unless pages are
/// open. The setup waits for a minute.
fn give_way(state: Shared) {
    thread::spawn(move || {
        let Some((event, _)) = signal::Event::open(signal::UPDATE) else {
            return;
        };
        while event.wait() {
            let idle = {
                let state = lock(&state);
                state.worker.is_none() && state.waiting.is_empty()
            };
            if idle {
                std::process::exit(0);
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
}

fn cancel(state: &Shared, id: &Value) {
    let mut state = lock(state);
    let found = state.waiting.iter().find(|(_, (_, call))| call.id == *id);
    if let Some(number) = found.map(|(number, _)| *number) {
        state.waiting.remove(&number);
        send(&mut state, &Order::Cancel(number));
    }
}

fn send(state: &mut State, order: &Order) -> bool {
    let Ok(text) = serde_json::to_string(order) else {
        return false;
    };
    let Some((_, worker)) = &mut state.worker else {
        return false;
    };
    writeln!(worker, "{text}")
        .and_then(|()| worker.flush())
        .is_ok()
}

fn begin(state: &Shared, call: Call) {
    let refuse = |text: &str| say(&protocol::answer(&call, Outcome::failure(text)));
    // Read each time, so that the switch in the settings acts at once.
    if let Err(reason) = access::check() {
        return refuse(reason);
    }
    let (leave, client) = {
        let state = lock(state);
        let name = call.client.clone().or_else(|| state.client.clone());
        (
            state.leave,
            name.unwrap_or_else(|| "An AI assistant".to_owned()),
        )
    };
    if leave == Leave::Stopped {
        let again = consent::ask(&consent::again(&client)) == Answer::Allow;
        lock(state).leave = if again { Leave::Free } else { Leave::Refused };
    }
    if lock(state).leave != Leave::Free {
        return refuse(
            "The user stopped Coeur and does not want the assistant to go on. Do not try again. Restarting the assistant gives access again.",
        );
    }
    let mut guard = lock(state);
    guard.count += 1;
    let number = guard.count;
    let order = Order::Call {
        number,
        client,
        tool: call.tool.clone(),
        arguments: call.arguments.clone(),
    };
    // The answer cannot be read before the lock is released. The other process
    // may have ended by itself, which the first attempt to write tells.
    if send(&mut guard, &order) || (start(state, &mut guard) && send(&mut guard, &order)) {
        let worker = guard.workers;
        guard.waiting.insert(number, (worker, call));
    } else {
        drop(guard);
        refuse("Coeur could not start its engine.");
    }
}

fn start(state: &Shared, guard: &mut State) -> bool {
    let child = env::current_exe().and_then(|program| {
        Command::new(program)
            .arg(super::WORKER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .spawn()
    });
    let Ok(mut child) = child else { return false };
    let Some(input) = child.stdin.take() else {
        return false;
    };
    guard.workers += 1;
    let number = guard.workers;
    guard.worker = Some((number, input));
    let state = state.clone();
    thread::spawn(move || follow(&state, number, child));
    true
}

/// Passes the answers on until the process with the pages ends.
fn follow(state: &Shared, number: u64, mut child: Child) {
    if let Some(output) = child.stdout.take() {
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { break };
            let Ok(report) = serde_json::from_str::<Report>(&line) else {
                continue;
            };
            // A cancelled call gets no answer.
            let call = lock(state).waiting.remove(&report.number);
            if let Some((_, call)) = call {
                say(&protocol::answer(&call, report.outcome));
            }
        }
    }
    let code = child
        .wait()
        .ok()
        .and_then(|status| status.code())
        .unwrap_or(end::FAILED);
    let mut guard = lock(state);
    // A later call may already have started another one.
    if guard.worker.as_ref().is_some_and(|(n, _)| *n == number) {
        guard.worker = None;
    }
    if code == end::STOPPED {
        guard.leave = Leave::Stopped;
    }
    let left: Vec<_> = guard
        .waiting
        .extract_if(.., |_, (worker, _)| *worker == number)
        .map(|(_, (_, call))| call)
        .collect();
    drop(guard);
    let reason = match code {
        end::UNUSED => "Coeur had just closed its pages after a pause. Open the page again.",
        end::STOPPED => "The user stopped Coeur. Do not go on unless the user asks for it.",
        end::BUSY => {
            "Another assistant is using Coeur. It is free again five minutes after its last action, or when the user stops it."
        }
        end::REFUSED => "Access for AI assistants is off in Coeur.",
        _ => "The engine of Coeur stopped unexpectedly. Open the page again.",
    };
    for call in left {
        say(&protocol::answer(&call, Outcome::failure(reason)));
    }
}
