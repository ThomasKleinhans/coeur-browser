//! One worker per browser process. No CEF handles or page data cross threads.
//! PrivateUsage is private commit, not total working set or dedicated GPU memory.
use std::{
    collections::HashMap,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_NO_MORE_FILES, FILETIME, GetLastError, INVALID_HANDLE_VALUE, STILL_ACTIVE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX},
        Threading::{
            GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

/// While the figures are on screen.
pub const SHOWN: Duration = Duration::from_secs(2);
/// While a memory limit can put a tab to sleep.
pub const LIMITED: Duration = Duration::from_secs(10);
/// While nobody needs the figures. The last one is ready for the menu.
pub const RESTING: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub private_bytes: u64,
    pub cpu_percent: f64,
    pub processes: usize,
    pub complete: bool,
}

#[derive(Default)]
pub struct Monitor {
    latest: Arc<Mutex<Option<(Instant, Sample)>>>,
    /// Milliseconds between two samples.
    period: Arc<AtomicU64>,
    worker: Option<(mpsc::SyncSender<()>, JoinHandle<()>)>,
}

impl Monitor {
    pub fn start() -> Self {
        let mut monitor = Self::default();
        let latest = monitor.latest.clone();
        // Two samples in a row give the first processor figure.
        let period = monitor.period.clone();
        period.store(SHOWN.as_millis() as u64, Ordering::Relaxed);
        let (stop, receiver) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("tree-sampler".into())
            .spawn(move || {
                let mut tree = Tree::default();
                loop {
                    let now = Instant::now();
                    let sample = tree.read(now);
                    if let Ok(mut slot) = latest.lock() {
                        *slot = sample.map(|value| (now, value));
                    }
                    let period = Duration::from_millis(period.load(Ordering::Relaxed));
                    if receiver.recv_timeout(period) == Err(mpsc::RecvTimeoutError::Disconnected) {
                        break;
                    }
                }
            });
        monitor.worker = worker.ok().map(|worker| (stop, worker));
        monitor
    }

    /// Sets the time between two samples. A shorter one starts now.
    pub fn every(&self, period: Duration) {
        let period = period.as_millis() as u64;
        if self.period.swap(period, Ordering::Relaxed) > period
            && let Some((wake, _)) = &self.worker
        {
            // A full channel means that the worker is about to look anyway.
            let _ = wake.try_send(());
        }
    }

    /// The UI never waits for a snapshot or a locked result. The time tells
    /// when the figures were taken.
    pub fn latest(&self) -> Option<(Instant, Sample)> {
        let (at, sample) = (*self.latest.try_lock().ok()?)?;
        (at.elapsed() < RESTING * 2).then_some((at, sample))
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        if let Some((stop, worker)) = self.worker.take() {
            drop(stop); // Ends recv_timeout immediately.
            let _ = worker.join();
        }
    }
}

fn children() -> Option<HashMap<u32, Vec<u32>>> {
    // SAFETY: Process enumeration needs no supplied pointers or process handle.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: A successful snapshot returns one owned, CloseHandle-compatible handle.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut children = HashMap::<u32, Vec<u32>>::new();
    // SAFETY: The initialized entry has the required size. The owned snapshot
    // remains live throughout enumeration and the error check.
    unsafe {
        if Process32FirstW(snapshot.as_raw_handle(), &mut entry) == 0 {
            return None;
        }
        loop {
            children
                .entry(entry.th32ParentProcessID)
                .or_default()
                .push(entry.th32ProcessID);
            if Process32NextW(snapshot.as_raw_handle(), &mut entry) == 0 {
                return (GetLastError() == ERROR_NO_MORE_FILES).then_some(children);
            }
        }
    }
}

fn open(pid: u32) -> Option<OwnedHandle> {
    // SAFETY: A non-inheritable query handle is owned only on success.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: OpenProcess returned a non-null owned handle used by no other owner.
    Some(unsafe { OwnedHandle::from_raw_handle(raw) })
}

fn private_bytes(process: &OwnedHandle) -> Option<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: K32 accepts the extended C layout given its exact byte size.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            process.as_raw_handle(),
            (&raw mut counters).cast(),
            counters.cb,
        )
    };
    (ok != 0).then_some(counters.PrivateUsage as u64)
}

fn ticks(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

fn times(process: &OwnedHandle) -> Option<(u64, u64, u64)> {
    let mut status = 0;
    // SAFETY: The live handle has query access and status is writable.
    if unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut status) } == 0 {
        return None;
    }
    let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: Each output points to distinct initialized writable storage.
    let ok = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &mut start,
            &mut end,
            &mut kernel,
            &mut user,
        )
    };
    // Windows leaves the exit time unspecified while a process is running.
    let exit = if status == STILL_ACTIVE as u32 {
        0
    } else {
        ticks(end)
    };
    (ok != 0).then_some((ticks(start), exit, ticks(kernel) + ticks(user)))
}

#[derive(Default)]
struct Tree {
    previous: Option<Instant>,
    // Retain one handle per live member so the final CPU slice survives exit.
    members: HashMap<u32, (OwnedHandle, u64)>,
}

impl Tree {
    fn read(&mut self, now: Instant) -> Option<Sample> {
        let mut children = children()?;
        let previous = self.previous.replace(now);
        let mut result = Sample {
            complete: previous.is_some(),
            ..Default::default()
        };
        let mut cpu = 0u64;
        let mut pending = vec![(std::process::id(), 0, u64::MAX)];

        // Keep known descendants even if an intermediate parent exits. Child
        // creation must fall within that exact parent's lifetime, guarding reuse.
        for (pid, (handle, last)) in std::mem::take(&mut self.members) {
            let Some((start, end, total)) = times(&handle) else {
                result.complete = false;
                continue;
            };
            cpu += total.saturating_sub(last);
            let until = if end == 0 { u64::MAX } else { end };
            if let Some(ids) = children.get(&pid) {
                pending.extend(ids.iter().map(|&child| (child, start, until)));
            }
            if end == 0 {
                self.members.insert(pid, (handle, total));
            }
        }
        while let Some((pid, oldest, newest)) = pending.pop() {
            if self.members.contains_key(&pid) {
                continue;
            }
            let Some((handle, (start, end, total))) =
                open(pid).and_then(|h| times(&h).map(|t| (h, t)))
            else {
                result.complete = false;
                continue;
            };
            if start < oldest || start > newest || end != 0 {
                result.complete = false;
                continue;
            }
            cpu += total;
            self.members.insert(pid, (handle, total));
            if let Some(ids) = children.remove(&pid) {
                pending.extend(ids.into_iter().map(|child| (child, start, u64::MAX)));
            }
        }
        for (handle, _) in self.members.values() {
            if let Some(bytes) = private_bytes(handle) {
                result.private_bytes += bytes;
            } else {
                result.complete = false;
            }
        }
        result.processes = self.members.len();
        if let Some(previous) = previous {
            result.cpu_percent = cpu as f64 / 100_000.0 / (now - previous).as_secs_f64();
        }
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;

    #[test]
    fn tree_counts_current_process_private_commit_and_cpu_delta() {
        let mut tree = Tree::default();
        let initial = tree.read(Instant::now()).expect("first process snapshot");
        let pid = std::process::id();
        assert!(tree.members.contains_key(&pid));
        assert!(initial.processes > 0);
        assert!(initial.private_bytes > 0);
        assert!(!initial.complete, "first snapshot has no CPU interval");

        let (handle, before) = &tree.members[&pid];
        let deadline = Instant::now() + Duration::from_secs(3);
        while times(handle).expect("current process counters").2 == *before {
            assert!(Instant::now() < deadline, "CPU counter did not advance");
            for value in 0..10_000_u64 {
                black_box(value.wrapping_mul(3));
            }
        }
        let next = tree.read(Instant::now()).expect("second process snapshot");
        assert!(next.cpu_percent.is_finite() && next.cpu_percent > 0.0);
        assert!(next.private_bytes > 0);
    }

    #[test]
    fn latest_rejects_stale_snapshot_and_does_not_wait_on_writer() {
        let monitor = Monitor::default();
        assert!(monitor.latest().is_none());
        let sample = Sample {
            private_bytes: 4096,
            ..Default::default()
        };
        let mut slot = monitor.latest.lock().expect("sampler mutex");
        *slot = Some((Instant::now(), sample));
        assert!(monitor.latest().is_none());
        drop(slot);
        assert_eq!(
            monitor.latest().map(|(_, value)| value.private_bytes),
            Some(4096)
        );

        let Some(stale) = Instant::now().checked_sub(RESTING * 2) else {
            return; // Windows has just started.
        };
        *monitor.latest.lock().expect("sampler mutex") = Some((stale, sample));
        assert!(monitor.latest().is_none());
    }

    #[test]
    fn a_shorter_period_measures_at_once() {
        fn newer(monitor: &Monitor, than: Option<Instant>) -> Instant {
            let start = Instant::now();
            loop {
                if let Some((at, _)) = monitor.latest()
                    && Some(at) != than
                {
                    return at;
                }
                assert!(start.elapsed() < SHOWN / 2, "no new sample");
                thread::sleep(Duration::from_millis(5));
            }
        }
        let monitor = Monitor::start();
        let first = newer(&monitor, None);
        monitor.every(RESTING);
        monitor.every(SHOWN);
        newer(&monitor, Some(first));
    }
}
