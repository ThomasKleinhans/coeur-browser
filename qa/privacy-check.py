"""Check site permissions and data erasure, with the tab-smoke build.

Standard library only. Uses loopback pages and a fresh temporary profile. No
camera, microphone or clipboard is used.
"""
import argparse
import http.server
import json
import os
import shutil
import subprocess
import tempfile
import threading
import time
from pathlib import Path

PAGE = b"""<!doctype html><title>Privacy fixture</title>Privacy fixture
<script>
const name = location.search.slice(1);
const report = data => fetch("/report", {method: "POST", body: JSON.stringify({name, ...data})});
const state = async kind => (await navigator.permissions.query({name: kind})).state;
(async () => {
  if (name.startsWith("location")) {
    const code = await new Promise(done => navigator.geolocation.getCurrentPosition(() => done(0), e => done(e.code)));
    await report({code, state: await state("geolocation")});
  } else if (name === "notifications") {
    await report({result: await Notification.requestPermission()});
  } else if (location.pathname === "/store") {
    localStorage.setItem("probe", "1");
    document.cookie = "probe=1; max-age=9999";
  } else if (location.pathname === "/read") {
    await report({storage: localStorage.getItem("probe"), cookie: document.cookie,
      notifications: await state("notifications")});
  }
})();
</script>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def reply(self, body):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        self.reply(PAGE)

    def do_POST(self):
        report = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.reports[report.pop("name")] = report
        self.reply(b"")

    def log_message(self, *_):
        pass


def launch(exe, mode, profile, server, timeout):
    env = dict(os.environ, COEUR_BROWSER_PROFILE=str(profile), COEUR_BROWSER_TAB_SMOKE=mode,
               COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start")
    app = subprocess.Popen([exe], env=env)
    try:
        code = app.wait(timeout)
    except subprocess.TimeoutExpired:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
        raise SystemExit(f"FAIL {mode}: no exit after {timeout} s. Reports: {server.reports}")
    assert code == 0, f"{mode}: exit code {code:#x}. Reports: {server.reports}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--timeout", type=int, default=30)
    args = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    server.handle_error = lambda *_: None
    server.reports = seen = {}
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = Path(tempfile.mkdtemp(prefix="coeur-privacy-"))
    try:
        launch(args.exe, "privacy", profile, server, args.timeout)
        denied = 1
        assert seen["location-1"] == {"code": denied, "state": "denied"}, seen
        assert seen["location-2"] == {"code": denied, "state": "denied"}, seen
        assert seen["location-3"] == {"code": denied, "state": "prompt"}, seen
        assert seen["notifications"] == {"result": "granted"}, seen
        assert "location-4" not in seen, seen
        print("PASS block, stored answer, reset, not now, early click, allow, leaving the page")
        assert seen["kept"]["storage"] == "1" and seen["kept"]["cookie"] == "probe=1", seen
        assert seen["erased"]["cookie"] == "" and seen["erased"]["notifications"] == "prompt", seen
        print("PASS erase needs a confirmation, then removes cookies and permissions")
        assert not (profile / "Default").exists(), "site data left after quitting"
        assert not (profile / "erase.pending").exists(), "erase still pending"
        assert (profile / "tabs.dat").is_file(), "session lost"
        launch(args.exe, "privacy-restart", profile, server, args.timeout)
        assert seen["restarted"] == {"storage": None, "cookie": "", "notifications": "prompt"}, seen
        print("PASS no site data is left after quitting")
    finally:
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
