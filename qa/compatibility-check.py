"""Check web features, then recovery from a crash and from a lost server.

Standard library and psutil only. Uses loopback pages and a fresh temporary
profile. The window never needs to come to the front.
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

import psutil

from scenes import W, user, window

HERE = Path(__file__).resolve().parent
PLAIN = b"""<!doctype html><title>Recovery</title><h1>Recovery</h1>
<script>fetch("/loaded", {method: "POST"})</script>"""
F5 = 0x74


class Handler(http.server.BaseHTTPRequestHandler):
    # One connection per request, so a stopped server really stops answering.
    def answer(self, body, kind="text/html"):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = self.path.partition("?")[0]
        if path == "/worker.js":
            self.answer(b"onfetch = () => {}", "text/javascript")
        elif path == "/events":
            self.answer(b"data: hello\n\n", "text/event-stream")
        elif path == "/slow":
            time.sleep(1)
            self.answer(b"")
        elif path == "/plain":
            self.answer(PLAIN)
        elif path == "/start":
            self.answer((HERE / "compatibility.html").read_bytes())
        else:
            self.send_error(404)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.path == "/results":
            self.server.results = json.loads(body)
        elif self.path == "/loaded":
            self.server.loads += 1
        self.answer(body, "text/plain")

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True
    results = None
    loads = 0

    def handle_error(self, *_):
        pass


def serve(port=0):
    server = Server(("127.0.0.1", port), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


def until(what, condition, seconds):
    end = time.monotonic() + seconds
    while not condition():
        if time.monotonic() > end:
            raise SystemExit(f"FAIL {what}: nothing after {seconds} s")
        time.sleep(0.05)


def start(exe, server, path, profile):
    environment = dict(
        os.environ,
        COEUR_BROWSER_PROFILE=profile,
        COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}{path}",
    )
    return subprocess.Popen([exe], env=environment)


def stop(browser):
    handle, _ = window(browser.pid)
    user.PostMessageW(W.HWND(handle), 0x10, 0, 0)
    code = browser.wait(15)
    if code:
        raise SystemExit(f"FAIL exit code {code}")


def renderers(browser):
    found = []
    for child in psutil.Process(browser.pid).children(recursive=True):
        try:
            if "--type=renderer" in child.cmdline():
                found.append(child)
        except psutil.Error:
            pass
    return found


def reload(browser):
    handle, _ = window(browser.pid)
    user.PostMessageW(W.HWND(handle), 0x100, F5, 1)
    user.PostMessageW(W.HWND(handle), 0x101, F5, 0xC0000001)


def features(exe, profile):
    server = serve()
    browser = start(exe, server, "/start", profile)
    try:
        until("web features", lambda: server.results is not None, 50)
        stop(browser)
    finally:
        browser.kill()
    bad = 0
    for name, result in server.results.items():
        limit = name.startswith("limit: ")
        good = result is not True if limit else result is True
        bad += not good
        shown = "not supported" if limit and good else "supported" if good else f"unexpected: {result}"
        print("PASS" if good else "FAIL", name.removeprefix("limit: "), "-", shown)
    if bad:
        raise SystemExit(f"{bad} unexpected results")


def recovery(exe, profile):
    server = serve()
    browser = start(exe, server, "/plain", profile)
    try:
        until("first load", lambda: server.loads == 1, 20)
        time.sleep(0.5)
        for process in renderers(browser):
            process.kill()
        time.sleep(1)
        if browser.poll() is not None:
            raise SystemExit("FAIL the browser closed with its page")
        reload(browser)
        until("reload after a crash", lambda: server.loads == 2, 10)
        print("PASS a crashed page leaves the browser open and reloads")

        port = server.server_port
        server.shutdown()
        server.server_close()
        reload(browser)
        time.sleep(3)
        server = serve(port)
        reload(browser)
        until("reload after a network error", lambda: server.loads == 1, 10)
        print("PASS a page reloads once its server is back")
        stop(browser)
        print("PASS normal exit")
    finally:
        browser.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    exe = str(Path(parser.parse_args().exe).resolve(strict=True))
    for check in (features, recovery):
        profile = tempfile.mkdtemp(prefix="coeur-compatibility-")
        try:
            check(exe, profile)
        finally:
            time.sleep(0.5)
            shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
