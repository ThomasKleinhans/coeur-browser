"""Check that private tabs are isolated and leave no trace, with the tab-smoke build.

Standard library only. Uses loopback pages and a fresh temporary profile.
Every page writes a marker to each kind of site storage. The profile is then
searched for the markers, after a normal exit and after the process is killed.
"""
import argparse
import http.server
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
from pathlib import Path

PAGE = b"""<!doctype html><title>Marker</title>Private fixture
<script>
const name = location.search.slice(1), mark = "coeurmark-" + name;
document.title = mark;
const open = () => new Promise((done, fail) => {
  const r = indexedDB.open("marks", 1);
  r.onupgradeneeded = () => r.result.createObjectStore("marks");
  r.onsuccess = () => done(r.result); r.onerror = () => fail(r.error);
});
const wait = r => new Promise((done, fail) => { r.onsuccess = () => done(r.result); r.onerror = () => fail(r.error); });
(async () => {
  const db = await open(), cache = await caches.open("marks");
  const seen = {
    cookie: document.cookie, local: localStorage.getItem("mark"),
    db: await wait(db.transaction("marks").objectStore("marks").getAllKeys()),
    cache: (await cache.keys()).map(r => new URL(r.url).search.slice(1)),
    worker: (await navigator.serviceWorker.getRegistrations()).length,
  };
  document.cookie = `mark=${mark}; max-age=99999`;
  localStorage.setItem("mark", mark);
  sessionStorage.setItem("mark", mark);
  await wait(db.transaction("marks", "readwrite").objectStore("marks").put(mark, mark));
  await cache.put("/cached?" + mark, new Response(mark));
  await navigator.serviceWorker.register("/worker.js");
  await (await fetch("/shared")).text();
  await (await fetch("/big?" + mark)).text();
  await fetch("/report", {method: "POST", body: JSON.stringify({name, ...seen})});
})().catch(e => fetch("/report", {method: "POST", body: JSON.stringify({name, error: String(e)})}));
</script>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def reply(self, body, kind="text/html", cache="no-store"):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Cache-Control", cache)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.server.seen.append(self.path)
        if self.path == "/worker.js":
            self.reply(b"", "text/javascript")
        elif self.path == "/shared":
            self.reply(b"shared", "text/plain", "max-age=99999")
        elif self.path.startswith("/big"):
            # Large enough for its own file in the network cache.
            self.reply(self.path.encode() * 2000, "text/plain", "max-age=99999")
        else:
            self.reply(PAGE if self.path.startswith("/mark") else b"Start")

    def do_POST(self):
        report = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.reports[report.pop("name")] = report
        self.reply(b"")

    def log_message(self, *_):
        pass


def kill(app):
    subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
    app.wait(10)


def start(exe, mode, profile, server):
    server.seen.clear()
    server.reports.clear()
    env = dict(os.environ, COEUR_BROWSER_PROFILE=str(profile), COEUR_BROWSER_TAB_SMOKE=mode,
               COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start")
    return subprocess.Popen([exe], env=env)


def finish(app, mode, server, timeout):
    try:
        code = app.wait(timeout)
    except subprocess.TimeoutExpired:
        kill(app)
        raise SystemExit(f"FAIL {mode}: no exit after {timeout} s. Reports: {server.reports}")
    assert code == 0, f"{mode}: exit code {code:#x}. Reports: {server.reports}"


def traces(profile):
    """Markers found in any file of the profile, by the page that wrote them."""
    found = {}
    pattern = re.compile(rb"(normal|private)-\d")
    for path in profile.rglob("*"):
        text = str(path.relative_to(profile)).encode()
        if path.is_file():
            data = path.read_bytes()
            text += data + data[::2] + data[1::2]
        for match in pattern.finditer(text):
            found.setdefault(match[0].decode(), set()).add(path.name)
    return found


def zoomed(profile):
    """Sites whose zoom Chromium has written in the profile."""
    settings = json.loads((profile / "Default/Preferences").read_text(encoding="utf-8"))
    levels = settings.get("partition", {}).get("per_host_zoom_levels", {})
    return [site for sites in levels.values() for site in sites]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--timeout", type=int, default=40)
    args = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    server.handle_error = lambda *_: None
    server.seen, server.reports = [], {}
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = Path(tempfile.mkdtemp(prefix="coeur-isolation-"))

    def read(name, *earlier):
        """The page saw the markers of exactly these earlier pages."""
        marks = [f"coeurmark-{e}" for e in earlier]
        expected = {"cookie": f"mark={marks[-1]}" if marks else "", "local": marks[-1] if marks else None,
                    "db": marks, "cache": marks, "worker": 1 if marks else 0}
        assert server.reports.get(name) == expected, (name, server.reports)

    try:
        finish(start(args.exe, "private", profile, server), "private", server, args.timeout)
        read("normal-1")
        read("private-1")
        read("private-2", "private-1")
        read("private-3", "private-1", "private-2")
        print("PASS private tabs share a storage of their own, links that open tabs included")
        read("normal-2", "normal-1")
        print("PASS normal tabs see nothing of it")
        read("private-4")
        print("PASS a new private tab starts empty once the others are closed")
        shared = server.seen.count("/shared")
        assert shared == 3, f"network cache shared between contexts: {shared} requests"
        print("PASS the network cache is separate")
        found = traces(profile)
        assert {"normal-1", "normal-2"} <= set(found), f"the search finds no normal page: {found}"
        assert not any(name.startswith("private") for name in found), found
        assert not zoomed(profile), zoomed(profile)
        print("PASS no trace in the profile after a normal exit")
        own = {"History", "Top Sites", "ukm_db"} & set.union(*found.values())
        assert not own, f"Chromium keeps its own record of normal pages: {own}"
        print("PASS Chromium keeps no history of its own")

        finish(start(args.exe, "private-restart", profile, server), "private-restart", server, args.timeout)
        pages = [path for path in server.seen if path.startswith("/mark")]
        assert pages == ["/mark?normal-2"], pages
        print("PASS private tabs are not restored")
        assert zoomed(profile) == ["127.0.0.1"], "the zoom of a normal page was not found"

        app = start(args.exe, "private-killed", profile, server)
        deadline = time.monotonic() + args.timeout
        while "private-5" not in server.reports and time.monotonic() < deadline:
            time.sleep(0.1)
        # Leave time for delayed writes before ending every process at once.
        time.sleep(8)
        kill(app)
        read("private-5")
        time.sleep(0.5)
        found = traces(profile)
        assert not any(name.startswith("private") for name in found), found
        print("PASS no trace in the profile after the process is killed")
    finally:
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
