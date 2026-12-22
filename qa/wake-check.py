"""Check what a page recovers after tab sleep, with the tab-smoke build.

Standard library only. Uses loopback pages and a fresh temporary profile.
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

PAGE = """<!doctype html><title>Wake fixture</title>
<h1>Wake fixture</h1><div style="height:%dpx"></div>
<script>
(async () => {
  const first = (await (await fetch("/seed" + location.pathname + location.search)).text()) === "first";
  if (first && location.pathname === "/long") {
    scrollTo(0, 3000);
    sessionStorage.setItem("probe", "kept");
  }
  await new Promise(done => setTimeout(done, 700));
  await fetch("/report", {method: "POST", body: JSON.stringify({
    page: location.pathname + location.search, first, scroll: Math.round(scrollY),
    history: history.length, storage: sessionStorage.getItem("probe")})});
})();
</script>"""
FORM = '<!doctype html><title>Form</title><form method="post" action="/submitted"></form><script>document.forms[0].submit()</script>'


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), Handler)
        self.seen, self.reports, self.submissions = set(), [], 0

    def handle_error(self, request, client_address):
        pass  # Chromium drops idle connections when a page goes away.


class Handler(http.server.BaseHTTPRequestHandler):
    def reply(self, body, kind="text/html"):
        body = body.encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path.startswith("/seed"):
            first = self.path not in self.server.seen
            self.server.seen.add(self.path)
            self.reply("first" if first else "again", "text/plain")
        elif self.path == "/submit":
            self.reply(FORM)
        else:
            self.reply(PAGE % (9000 if self.path.startswith("/long") else 10))

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        if self.path == "/report":
            self.server.reports.append(json.loads(body))
        else:
            self.server.submissions += 1
        self.reply("<!doctype html><title>Submitted</title>Done")

    def log_message(self, *_):
        pass


def launch(exe, mode, profile, server, timeout):
    env = dict(os.environ, COEUR_BROWSER_PROFILE=str(profile), COEUR_BROWSER_TAB_SMOKE=mode,
               COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start")
    start = len(server.reports)
    app = subprocess.Popen([exe], env=env)
    try:
        code = app.wait(timeout)
    except subprocess.TimeoutExpired:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
        raise SystemExit(f"FAIL {mode}: no exit after {timeout} s. Reports: {server.reports[start:]}")
    assert code == 0, f"{mode}: exit code {code}"
    return server.reports[start:]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--timeout", type=int, default=30)
    args = parser.parse_args()
    server = Server()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = Path(tempfile.mkdtemp(prefix="coeur-wake-"))
    try:
        reports = launch(args.exe, "wake", profile, server, args.timeout)
        long = [r for r in reports if r["page"] == "/long"]
        before, after = long[0], long[1]
        assert before["first"] and before["scroll"] == 3000, before
        assert abs(after["scroll"] - 3000) <= 2, f"position lost: {after}"
        assert after["history"] == before["history"] == 2, f"history lost: {after}"
        assert after["storage"] == "kept", f"session storage lost: {after}"
        assert any(r["page"] == "/start" and r["history"] == 2 for r in reports), "Back failed"
        assert server.submissions == 1, f"form sent {server.submissions} times"
        print("PASS position, history, session storage and Back after sleep")
        print("PASS a submitted form stays loaded and is sent once")
        again = launch(args.exe, "wake-restart", profile, server, args.timeout)
        woken = [r for r in again if r["page"] == "/long?again"]
        assert woken and not woken[0]["first"] and abs(woken[0]["scroll"] - 3000) <= 2, again
        print("PASS position after closing the window with a sleeping tab and restarting")
    finally:
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
