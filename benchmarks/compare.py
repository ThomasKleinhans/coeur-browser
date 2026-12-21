"""Run a local Windows browser process-tree benchmark with isolated profiles."""

import argparse
import configparser
import ctypes as C
from ctypes import wintypes as W
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlsplit

import psutil

from matched_probe import DISCARDED, FIXTURES, STATES, StateProbe, launch_firefox

MIB = 1024 * 1024
ROOT = Path(__file__).resolve().parents[1]
PROGRAMS = {
    "chrome": "Google/Chrome/Application/chrome.exe",
    "firefox": "Mozilla Firefox/firefox.exe",
    "zen": "Zen Browser/zen.exe",
}

kernel = C.WinDLL("kernel32", use_last_error=True)
user = C.WinDLL("user32", use_last_error=True)
window_proc = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
kernel.OpenProcess.argtypes = [W.DWORD, W.BOOL, W.DWORD]
kernel.OpenProcess.restype = W.HANDLE
kernel.CloseHandle.argtypes = [W.HANDLE]
kernel.K32GetProcessMemoryInfo.argtypes = [W.HANDLE, W.LPVOID, W.DWORD]
kernel.K32GetProcessMemoryInfo.restype = W.BOOL
user.EnumWindows.argtypes = [window_proc, W.LPARAM]
user.GetWindowThreadProcessId.argtypes = [W.HWND, C.POINTER(W.DWORD)]
user.GetWindowTextW.argtypes = [W.HWND, W.LPWSTR, C.c_int]
user.IsWindowVisible.argtypes = [W.HWND]
user.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
user.ShowWindow.argtypes = [W.HWND, C.c_int]
user.SetWindowPos.argtypes = [W.HWND, W.HWND, C.c_int, C.c_int, C.c_int, C.c_int, W.UINT]
user.GetClientRect.argtypes = [W.HWND, C.POINTER(W.RECT)]


def binary_version(exe):
    app_config = exe.with_name("application.ini")
    if app_config.is_file():
        config = configparser.ConfigParser(interpolation=None)
        config.read(app_config, encoding="utf-8")
        if config.has_option("App", "Version"):
            return config.get("App", "Version")
    version = C.WinDLL("version", use_last_error=True)
    version.GetFileVersionInfoSizeW.argtypes = [W.LPCWSTR, C.POINTER(W.DWORD)]
    version.GetFileVersionInfoW.argtypes = [W.LPCWSTR, W.DWORD, W.DWORD, W.LPVOID]
    version.VerQueryValueW.argtypes = [W.LPCVOID, W.LPCWSTR, C.POINTER(W.LPVOID), C.POINTER(W.UINT)]
    size = version.GetFileVersionInfoSizeW(str(exe), None)
    if size <= 0:
        return None
    data = C.create_string_buffer(size)
    output = W.LPVOID()
    length = W.UINT()
    if not version.GetFileVersionInfoW(str(exe), 0, size, data):
        return None
    if not version.VerQueryValueW(data, "\\", C.byref(output), C.byref(length)) or length.value < 16:
        return None
    info = C.cast(output, C.POINTER(W.DWORD))
    high, low = info[2], info[3]
    return f"{high >> 16}.{high & 0xFFFF}.{low >> 16}.{low & 0xFFFF}"


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


class MemoryCounters(C.Structure):
    _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [
        (field, C.c_size_t)
        for field in (
            "peak", "working_set", "peak_paged", "paged", "peak_nonpaged",
            "nonpaged", "pagefile", "peak_pagefile", "private", "private_working_set",
        )
    ] + [("shared_commit", C.c_uint64)]


def private_working_set(pid):
    # EX2 on Windows 11 can return a private working set directly. Some
    # sandboxed processes cannot be queried and some builds lack EX2 support.
    info = MemoryCounters()
    info.cb = C.sizeof(info)
    handle = kernel.OpenProcess(0x1000, False, pid)  # QUERY_LIMITED_INFORMATION
    if not handle:
        return None
    try:
        if kernel.K32GetProcessMemoryInfo(handle, C.byref(info), info.cb):
            return info.private_working_set
        return None
    finally:
        kernel.CloseHandle(handle)


class Fixture(BaseHTTPRequestHandler):
    timeout = 2

    def log_message(self, *_):
        pass

    def send(self, code, body=b""):
        self.send_response(code)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        if body:
            self.wfile.write(body)

    def do_GET(self):
        path = urlsplit(self.path)
        if self.server.probe and self.server.probe.get(self):
            return
        if path.path == "/workload":
            self.send(200, self.server.fixture)
        else:
            self.send(404)

    def do_POST(self):
        if self.server.probe and self.server.probe.post(self):
            return
        path = urlsplit(self.path)
        tab = parse_qs(path.query).get("tab", [""])[0]
        if path.path != "/ready" or tab not in self.server.expected:
            self.send(404)
            return
        size = self.headers.get("Content-Length", "")
        if not size.isascii() or not size.isdecimal() or len(size) > 3 or not 1 <= int(size) <= 128:
            self.send(400)
            return
        body = self.rfile.read(int(size))
        if len(body) != int(size) or not body.isdigit():
            self.send(400)
            return
        with self.server.ready_lock:
            self.server.ready.add(tab)
        self.send(204)


class FixtureServer(ThreadingHTTPServer):
    # CLI-launched browsers may connect all tabs at once.
    request_queue_size = 128


def has_test_profile(args, profile):
    for index, arg in enumerate(args):
        switch, separator, value = arg.partition("=")
        if switch.lower() in ("-profile", "--profile", "--user-data-dir"):
            if not separator:
                value = args[index + 1] if index + 1 < len(args) else ""
            if value and os.path.normcase(os.path.abspath(value)) == profile:
                return True
    return False


class ProcessTree:
    def __init__(self, process, exe, profile):
        self.started = process.create_time()
        self.seen = {process.pid: process}
        self.exe = os.path.normcase(str(exe))
        self.image = exe.name.lower()
        self.profile = os.path.normcase(str(profile))

    def discover(self):
        live = {pid for pid, proc in self.seen.items() if proc.is_running()}
        rows = list(psutil.process_iter(["name", "ppid", "create_time"]))
        # A short-lived launcher can exit before the first snapshot. Find the
        # actual root only by its exact executable and fresh profile argument.
        for proc in rows:
            started = proc.info["create_time"]
            if (proc.pid in live or started is None or started < self.started
                    or (proc.info["name"] or "").lower() != self.image):
                continue
            try:
                if os.path.normcase(proc.exe()) != self.exe:
                    continue
                if has_test_profile(proc.cmdline(), self.profile) and proc.is_running():
                    self.seen[proc.pid] = proc
                    live.add(proc.pid)
            except (psutil.NoSuchProcess, psutil.AccessDenied):
                continue
        while True:
            added = set()
            for proc in rows:
                pid = proc.pid
                parent = proc.info["ppid"]
                if pid in live or parent not in live:
                    continue
                started = proc.info["create_time"]
                if (started is None or started < self.seen[parent].create_time()
                        or not self.seen[parent].is_running() or not proc.is_running()):
                    continue
                self.seen[pid] = proc
                added.add(pid)
            if not added:
                break
            live.update(added)
        return sorted(live)

    def windows(self):
        live = set(self.discover())
        found = []

        @window_proc
        def visit(hwnd, _):
            pid = W.DWORD()
            user.GetWindowThreadProcessId(hwnd, C.byref(pid))
            if pid.value in live and user.IsWindowVisible(hwnd):
                title = C.create_unicode_buffer(256)
                user.GetWindowTextW(hwnd, title, len(title))
                if title.value:
                    found.append((hwnd, pid.value, title.value))
            return True

        user.EnumWindows(visit, 0)
        return found

    def sample(self, start):
        rows = []
        missing = []
        for pid in self.discover():
            proc = self.seen[pid]
            try:
                if not proc.is_running():
                    continue
                with proc.oneshot():
                    committed = proc.memory_info().private
                    cpu = proc.cpu_times()
                    name = proc.name()
                rows.append(dict(
                    pid=pid, image=name, private_bytes=committed,
                    private_working_set=private_working_set(pid),
                    cpu_seconds=cpu.user + cpu.system,
                ))
            except psutil.NoSuchProcess:
                continue
            except psutil.AccessDenied:
                missing.append(pid)
        return dict(t=time.monotonic() - start, processes=rows, missing_pids=missing)

    def close(self):
        for hwnd, pid, _ in self.windows():
            if self.seen[pid].is_running():
                user.PostMessageW(hwnd, 0x10, 0, 0)  # WM_CLOSE

    def kill_remaining(self):
        # Only clean up tracked instances from this launch and recheck identity.
        pids = self.discover()
        for pid in sorted(pids, key=lambda member: self.seen[member].create_time()):
            try:
                proc = self.seen[pid]
                if proc.is_running():
                    proc.kill()
            except psutil.NoSuchProcess:
                continue
        _, alive = psutil.wait_procs(list(self.seen.values()), timeout=5)
        return [proc.pid for proc in alive if proc.is_running()]


def launch_args(browser, exe, profile, urls, managed, keep_interactive):
    env = os.environ.copy()
    for key in ("COEUR_BROWSER_PROFILE", "COEUR_BROWSER_URL", "COEUR_BROWSER_BENCH",
                "COEUR_BROWSER_MANAGED", "COEUR_BROWSER_TAB_SMOKE", "COEUR_BROWSER_KEEP_INTERACTIVE",
                "COEUR_BROWSER_STATE_PROBE"):
        env.pop(key, None)
    if browser == "coeur":
        env.update(
            COEUR_BROWSER_PROFILE=str(profile),
            COEUR_BROWSER_URL=urls[0],
            COEUR_BROWSER_BENCH=str(len(urls)),
        )
        if managed:
            env["COEUR_BROWSER_MANAGED"] = "1"
        if keep_interactive:
            env["COEUR_BROWSER_KEEP_INTERACTIVE"] = "1"
        return [str(exe)], env
    if browser == "chrome":
        return [str(exe), f"--user-data-dir={profile}", "--no-first-run", urls[0]], env
    flags = [str(exe), "-wait-for-browser", "-no-remote", "-profile", str(profile), "-url", urls[0]]
    for url in urls[1:]:
        flags.extend(["-new-tab", url])
    return flags, env


def run_trial(args, exe, server):
    # Do not let an uncertain process-tree exit trigger recursive deletion.
    path = Path(tempfile.mkdtemp(prefix=f"coeur-browser-bench-{args.browser}-")).resolve()
    origin = f"http://127.0.0.1:{server.server_port}"
    base_url = origin + "/workload"
    urls = [f"{base_url}?tab={i}" for i in range(1, args.tabs + 1)]
    with server.ready_lock:
        server.ready.clear()
        server.probe = StateProbe() if args.matched else None
        probe = server.probe
    cmd, env = launch_args(args.browser, exe, path, urls, args.managed, args.keep_interactive)
    start = time.monotonic()
    driver = None
    if args.matched and args.browser == "firefox":
        driver = launch_firefox(exe, args.geckodriver, path, origin, probe.token)
        process = psutil.Process(driver.capabilities["moz:processID"])
    else:
        if args.matched:
            env["COEUR_BROWSER_STATE_PROBE"] = "1"
        process = psutil.Popen(cmd, cwd=exe.parent, env=env)
    tree = ProcessTree(process, exe, path)
    samples = []
    window_time = None
    ready_time = None
    managed_time = None
    restore_ms = None
    close_time = None
    forced = []
    client_size = None
    opened = 1
    try:
        while time.monotonic() - start <= args.timeout:
            windows = tree.windows()
            if windows and window_time is None:
                window_time = time.monotonic() - start
                hwnd = windows[0][0]
                user.ShowWindow(hwnd, 9)  # SW_RESTORE
                user.SetWindowPos(hwnd, None, 0, 0, *args.window, 0x16)
                rect = W.RECT()
                if user.GetClientRect(hwnd, C.byref(rect)):
                    client_size = [rect.right, rect.bottom]
            with server.ready_lock:
                all_ready = server.ready == server.expected
                previous_ready = str(opened) in server.ready
            # Chrome defers background URLs passed on a single launch. Bring
            # each new fixture tab to the foreground through its profile's
            # normal singleton handoff before opening the next one.
            if args.browser == "chrome" and previous_ready and opened < len(urls):
                if not tree.discover():
                    raise RuntimeError("Isolated browser exited during tab creation")
                subprocess.run([*cmd[:-1], urls[opened]], cwd=exe.parent, env=env,
                               timeout=10, check=True, stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL)
                opened += 1
            if all_ready and ready_time is None:
                ready_time = time.monotonic() - start
            for _, _, title in windows:
                prefix = "Managed ready "
                if title.startswith(prefix) and title[len(prefix):].isdigit():
                    restore_ms = int(title[len(prefix):])
            probes_ready = True
            if probe is not None:
                with server.ready_lock:
                    firefox = probe.firefox_result
                    if firefox is not None:
                        if firefox.get("error"):
                            raise RuntimeError(firefox["error"])
                        if firefox.get("discarded") != DISCARDED:
                            raise RuntimeError("Unexpected Firefox discarded tabs")
                        restore_ms = firefox["restore_ms"]
                    probe.drained = restore_ms is not None
                    probes_ready = STATES == probe.samples.keys()
            if ready_time is not None and probes_ready and (not args.managed or restore_ms is not None):
                managed_time = time.monotonic() - start
                break
            sample = tree.sample(start)
            # Allow time for launcher handoff and profile-root discovery.
            if not sample["processes"] and ready_time is not None:
                raise RuntimeError("Browser tree exited before measurement")
            sample["phase"] = "startup"
            samples.append(sample)
            time.sleep(0.20)
        if managed_time is None:
            with server.ready_lock:
                ready_count = len(server.ready)
            raise RuntimeError(f"Readiness timeout ({ready_count}/{args.tabs} tabs, "
                               f"window observed {window_time is not None}, restore {restore_ms}, "
                               f"state samples {list(probe.samples) if probe else []})")
        deadline = managed_time + args.settle + args.seconds
        while True:
            sample = tree.sample(start)
            if not sample["processes"]:
                raise RuntimeError("Browser tree exited while measuring")
            sample["phase"] = (
                "settle" if sample["t"] < managed_time + args.settle else "steady"
            )
            samples.append(sample)
            if sample["t"] >= deadline:
                break
            time.sleep(0.25)
        close_start = time.monotonic()
        tree.close()
        while tree.discover() and time.monotonic() - close_start < 12:
            time.sleep(0.1)
        close_time = time.monotonic() - close_start
        forced = tree.discover()
        if forced:
            raise RuntimeError(f"Browser did not exit after WM_CLOSE ({forced})")
    finally:
        if driver is not None:
            driver.quit()
        remaining = tree.kill_remaining()
        if remaining:
            raise RuntimeError(f"Benchmark cleanup left PIDs {remaining}")
        # A profile lock can indicate a process missed between samples.
        if tree.windows() or tree.discover():
            raise RuntimeError("Browser reappeared during cleanup")
        try:
            if path.parent == Path(tempfile.gettempdir()).resolve():
                shutil.rmtree(path)
        except OSError:
            print("Temporary benchmark profile retained because files are in use", flush=True)
    return dict(
        window_seconds=window_time, fixture_ready_seconds=ready_time,
        client_size=client_size, restore_ms=restore_ms,
        workload_ready_seconds=managed_time, close_seconds=close_time,
        forced_cleanup_pids=forced, samples=samples,
        **({"discarded": DISCARDED, "restored_state": {
            f"{tab}-{stage}": state for (tab, stage), state in sorted(probe.samples.items())
        }, "probe_document_loads": probe.visits} if probe is not None else {}),
        **summarize(samples),
    )


def summarize(samples):
    steady = [s for s in samples if s["phase"] == "steady"]
    complete = [s for s in steady if not s["missing_pids"]]
    if not complete:
        raise RuntimeError("No complete private-memory samples")
    memory = [sum(p["private_bytes"] for p in s["processes"]) / MIB for s in complete]
    working = [
        sum(p["private_working_set"] for p in s["processes"]) / MIB
        for s in complete
        if all(p["private_working_set"] is not None for p in s["processes"])
    ]
    first = {p["pid"]: p["cpu_seconds"] for p in steady[0]["processes"]}
    latest = {
        p["pid"]: p["cpu_seconds"] for s in steady for p in s["processes"]
    }
    delta = sum(seconds - first.get(pid, 0) for pid, seconds in latest.items())
    span = steady[-1]["t"] - steady[0]["t"]
    startup_memory = [
        sum(p["private_bytes"] for p in s["processes"]) / MIB
        for s in samples if s["phase"] == "startup" and not s["missing_pids"]
    ]
    return dict(
        median_private_mib=statistics.median(memory),
        peak_private_mib=max(memory),
        startup_peak_private_mib=max(startup_memory, default=None),
        median_private_working_set_mib=statistics.median(working) if working else None,
        private_commit_complete_samples=len(complete), private_ws_complete_samples=len(working),
        cpu_percent_one_core=100 * delta / span if span > 0 else None,
    )


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--browser", choices=("coeur", *PROGRAMS), required=True)
    parser.add_argument("--exe", type=Path)
    parser.add_argument("--tabs", type=int, choices=(1, 10, 50), required=True)
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--settle", type=float, default=3)
    parser.add_argument("--seconds", type=float, default=5)
    parser.add_argument("--timeout", type=float, default=120)
    parser.add_argument("--managed", action="store_true")
    parser.add_argument("--matched", action="store_true",
                        help="Measure the same 35 discarded tabs in Firefox and Coeur Browser")
    parser.add_argument("--geckodriver", type=Path, help="Local GeckoDriver for matched Firefox")
    parser.add_argument("--keep-interactive", action="store_true",
                        help="Keep editor and motion tabs live in the mixed Coeur Browser workload")
    parser.add_argument("--fixture", type=Path, help="Local fixture HTML implementing /ready")
    parser.add_argument("--window", type=int, nargs=2, metavar=("WIDTH", "HEIGHT"), default=(1100, 760))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.runs < 1 or args.seconds < 1 or args.settle < 0 or args.timeout < 1:
        parser.error("Use positive runs, measurement duration and timeout, and a nonnegative settle.")
    if min(args.window) < 1:
        parser.error("Window dimensions must be positive.")
    if args.matched:
        if args.browser not in ("coeur", "firefox") or args.tabs != 50 or args.fixture is not None:
            parser.error("--matched requires 50 Coeur Browser or Firefox tabs and selects its own fixture.")
        if args.browser == "firefox" and not (args.geckodriver and args.geckodriver.is_file()):
            parser.error("Pass the local executable via --geckodriver for matched Firefox.")
        if args.geckodriver:
            args.geckodriver = args.geckodriver.resolve()
        args.managed = args.keep_interactive = True
        args.fixture = Path(__file__).with_name("mixed.html")
    if args.managed and not args.matched and (args.browser != "coeur" or args.tabs == 1):
        parser.error("--managed needs a Coeur Browser run with more than one tab.")
    if args.keep_interactive and (not args.managed or not args.fixture
                                  or args.fixture.name != "mixed.html"):
        parser.error("--keep-interactive needs --managed and the mixed.html fixture.")
    if args.exe and not args.exe.is_absolute():
        parser.error("--exe must be absolute.")
    return args


def main():
    args = parse_args()
    default_exe = (
        ROOT / "target/release/coeur_browser.exe" if args.browser == "coeur"
        else Path(os.environ["ProgramFiles"]) / PROGRAMS[args.browser]
    )
    exe = (args.exe or default_exe).resolve(strict=True)
    fixture_path = args.fixture or Path(__file__).with_name("fixture.html")
    fixture = fixture_path.read_bytes()
    if args.matched:
        fixture += b"\n<script>\n" + (FIXTURES / "state.js").read_bytes() + b"\n</script>\n"
    result = dict(
        browser=args.browser, exe=exe.name, exe_sha256=sha256(exe),
        fixture_sha256=hashlib.sha256(fixture).hexdigest(),
        exe_version=binary_version(exe),
        tabs=args.tabs, managed=args.managed, keep_interactive=args.keep_interactive, matched=args.matched,
        requested_window=args.window, settle_seconds=args.settle,
        measure_seconds=args.seconds, os=platform.platform(), cpu=platform.processor(),
        logical_cores=psutil.cpu_count(), system_mib=psutil.virtual_memory().total / MIB,
        python=platform.python_version(), psutil=psutil.__version__, runs=[],
    )
    dll = exe.with_name("coeur_browser.dll")
    if args.browser == "coeur" and dll.is_file():
        result["coeur_dll_sha256"] = sha256(dll)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with FixtureServer(("127.0.0.1", 0), Fixture) as server:
        server.fixture = fixture
        server.expected = {str(i) for i in range(1, args.tabs + 1)}
        server.ready = set()
        server.probe = None
        server.ready_lock = threading.Lock()
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            for index in range(args.runs):
                print(f"{args.browser} {args.tabs} tabs, run {index + 1}/{args.runs}", flush=True)
                result["runs"].append(run_trial(args, exe, server))
        except Exception as error:
            result["error"] = str(error)
            raise
        finally:
            server.shutdown()
            thread.join()
            result["summary"] = {}
            for key in ("median_private_mib", "peak_private_mib", "startup_peak_private_mib",
                        "median_private_working_set_mib", "cpu_percent_one_core",
                        "fixture_ready_seconds", "workload_ready_seconds", "close_seconds",
                        "restore_ms"):
                values = [run[key] for run in result["runs"] if run[key] is not None]
                if values:
                    result["summary"][key] = dict(
                        median=statistics.median(values), minimum=min(values), maximum=max(values)
                    )
            args.out.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    print(f"Wrote {args.out}")


if __name__ == "__main__":
    main()
