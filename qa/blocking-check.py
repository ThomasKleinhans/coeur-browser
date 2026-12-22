"""Check ad and tracker blocking on, off and per site, with the tab-smoke build.

Standard library only. Uses loopback pages and a fresh temporary profile. The
pages load files whose names match a general EasyList rule.
"""
import argparse
import http.server
import os
import shutil
import subprocess
import tempfile
import threading
import time
from pathlib import Path
from urllib.parse import urlsplit

PAGE = """<!doctype html><title>Blocking fixture</title>Blocking fixture
<script src="/app.js?{0}"></script>
<script src="/ad_header.js?{0}"></script>
<script src="/moved.js?{0}"></script>
<iframe src="/frame?{0}"></iframe>"""
FRAME = '<!doctype html>Frame<script src="/ad_header.js?{0}-frame"></script>'


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        url = urlsplit(self.path)
        self.server.seen.add((url.path, url.query))
        if url.path == "/moved.js":
            self.send_response(302)
            self.send_header("Location", f"/ad_header.js?{url.query}-moved")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        body = {"/page": PAGE, "/frame": FRAME}.get(url.path, "").format(url.query).encode()
        self.send_response(200)
        script = url.path.endswith(".js")
        self.send_header("Content-Type", "text/javascript" if script else "text/html")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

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
        raise SystemExit(f"FAIL {mode}: no exit after {timeout} s. Seen: {sorted(server.seen)}")
    assert code == 0, f"{mode}: exit code {code:#x}. Seen: {sorted(server.seen)}"


def ads(seen, name):
    """Which of the three unwanted scripts reached the server."""
    return [("/ad_header.js", name + suffix) in seen for suffix in ("", "-moved", "-frame")]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--timeout", type=int, default=40)
    args = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    server.handle_error = lambda *_: None
    server.seen = seen = set()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = Path(tempfile.mkdtemp(prefix="coeur-blocking-"))
    try:
        launch(args.exe, "blocking", profile, server, args.timeout)
        for name in ("on", "site-allowed", "other-site", "all-off"):
            assert ("/app.js", name) in seen, (name, sorted(seen))
        # "on" is reloaded once its site is allowed, "other-site" once all is off.
        assert all(ads(seen, "site-allowed")) and all(ads(seen, "all-off")), sorted(seen)
        assert ("/ad_header.js", "opened") in seen, sorted(seen)
        print("PASS ordinary files load, allowed site, blocking off, address opened by the user")
        seen.clear()
        launch(args.exe, "blocking-restart", profile, server, args.timeout)
        assert all(ads(seen, "on")), sorted(seen)
        print("PASS the allowed site is remembered after a restart")
        shutil.rmtree(profile)
        profile.mkdir()
        seen.clear()
        launch(args.exe, "blocking-restart", profile, server, args.timeout)
        assert ("/app.js", "on") in seen and not any(ads(seen, "on")), sorted(seen)
        print("PASS a new profile blocks the script, its redirect and its frame")
    finally:
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
