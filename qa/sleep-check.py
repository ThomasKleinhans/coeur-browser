"""Check which background tabs sleep by themselves, with the tab-smoke build.

Requires `pillow` for the shared window helper. Uses loopback pages and a fresh temporary profile. The
two sound cases play a tone that is too weak to hear.
"""
import argparse
import collections
import http.server
import os
import shutil
import subprocess
import tempfile
import threading
import time
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

from scenes import window

TONE = """const c = new AudioContext(), o = c.createOscillator(), g = c.createGain();
g.gain.value = .003; o.connect(g); """
VIDEO = """const canvas = document.createElement("canvas"), v = document.createElement("video");
canvas.getContext("2d").fillRect(0, 0, 9, 9); v.muted = true; v.srcObject = canvas.captureStream(5);
setInterval(() => canvas.getContext("2d").fillRect(0, 0, 9, 9), 100); document.body.append(v); """

# Name: whether the tab may sleep, HTML, and what a user does in the page.
CASES = {
    "plain": (True, "", ""),
    "clicked": (True, "<button>More</button>", "document.querySelector('button').click()"),
    "prefilled": (True, "<input><script>document.querySelector('input').value = 'set by the page'</script>", ""),
    "inline-frame": (True, "<iframe sandbox srcdoc='No scripts here'></iframe>", ""),
    "policy": (True, "", ""),
    "embed-one": (True, "<iframe src='{other}/plain'></iframe>", ""),
    "embed-two": (True, "<iframe src='{other}/plain'></iframe>", ""),
    "decoration": (True, "", VIDEO + "v.loop = true; v.play()"),
    "paused": (True, "", VIDEO + "v.play().then(() => setTimeout(() => v.pause(), 250))"),
    "leave-freely": (True, "<script>addEventListener('beforeunload', () => {})</script>", "1"),
    "kept": (False, "", ""),
    "notify": (False, "", ""),
    "input": (False, "<input>", "document.querySelector('input').value = 'draft'"),
    "checkbox": (False, "<input type=checkbox>", "document.querySelector('input').click()"),
    "select": (False, "<select><option>1<option>2</select>", "document.querySelector('select').selectedIndex = 1"),
    "rich-text": (False, "<div contenteditable></div>", "document.querySelector('div').textContent = 'draft'"),
    "component": (False, "<div></div><script>document.querySelector('div').attachShadow({mode: 'open'})"
                         ".innerHTML = '<textarea></textarea>'</script>",
                  "document.querySelector('div').shadowRoot.querySelector('textarea').value = 'draft'"),
    "embedded-video": (False, "<iframe src='{other}/player'></iframe>", ""),
    "unsaved": (False, "<script>addEventListener('beforeunload', e => window.saved || e.preventDefault())</script>", "1"),
    "unsaved-old": (False, "<script>onbeforeunload = () => window.saved ? undefined : 'Unsaved'</script>", "1"),
    "drawing": (False, "<canvas width=900 height=600></canvas>", "1"),
    "video": (False, "", VIDEO + "v.play()"),
    "sound": (False, "", TONE + "o.connect(g); g.connect(c.destination); o.start()"),
    "hidden-player": (False, "", TONE + "const d = c.createMediaStreamDestination(); g.connect(d); o.start();"
                                 "window.a = new Audio(); a.srcObject = d.stream; a.play()"),
    "document": (False, None, ""),
}
PDF = b"""%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj
trailer<</Root 1 0 R>>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def reply(self, body, kind="text/html; charset=utf-8", policy=None):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        if policy:
            self.send_header("Content-Security-Policy", policy)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        url = urlsplit(self.path)
        name = url.path.strip("/")
        base = name.partition("~")[0]
        if name == "start":
            query = parse_qs(url.query, keep_blank_values=True)
            if query:  # The first tab sleeps too, and loads its report again.
                self.server.reports[query["round"][0]] = query["asleep"][0].split(",")
            return self.reply(b"<!doctype html><title>Start</title>")
        if name == "player":
            return self.reply(f"<!doctype html><body><script>{VIDEO} v.play()</script>".encode())
        if base not in CASES:
            return self.send_error(404)
        if self.headers.get("Sec-Fetch-Dest") != "iframe":
            self.server.loads[name] += 1
        _, html, act = CASES[base]
        if html is None:
            return self.reply(PDF, "application/pdf")
        # The frames come from another site, which has its own process.
        other = f"http://localhost:{self.server.server_port}"
        page = f"<!doctype html><title>{name}</title><h1>{name}</h1>{html.replace('{other}', other)}"
        if act:
            page += f"<script>act = () => {{ {act} }}</script>"
        self.reply(page.encode(), policy="default-src 'none'; sandbox allow-scripts" if base == "policy" else None)

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), Handler)
        self.reports, self.loads = {}, collections.Counter()

    def handle_error(self, *_):
        pass  # Chromium drops idle connections when a page goes away.


def run(exe, names, wait, rounds, timeout):
    server = Server()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = Path(tempfile.mkdtemp(prefix="coeur-sleep-"))
    env = dict(os.environ, COEUR_BROWSER_PROFILE=str(profile), COEUR_BROWSER_TAB_SMOKE="sleep",
               COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start",
               COEUR_BROWSER_SLEEP_CASES=",".join(
                   name + "!" * bool(CASES[name.partition("~")[0]][2]) for name in names), COEUR_BROWSER_SLEEP_WAIT=str(wait * 1000),
               COEUR_BROWSER_SLEEP_ROUNDS=str(rounds), COEUR_BROWSER_BUDGET_MIB="0",
               COEUR_BROWSER_MAX_LIVE="0", COEUR_BROWSER_IDLE_SECS="1", COEUR_BROWSER_COOLDOWN_SECS="1")
    app = subprocess.Popen([exe], env=env, stderr=subprocess.PIPE, text=True)
    try:
        _, errors = app.communicate(timeout=timeout)
    except subprocess.TimeoutExpired:
        title = window(app.pid)[1]
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
        raise SystemExit(f"FAIL no exit after {timeout} s: {title}. Reports: {server.reports}")
    finally:
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(profile, ignore_errors=True)
    assert app.returncode == 0, f"exit code {app.returncode}"
    return server, errors.count("reload unanswered")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--stress", type=int, metavar="ROUNDS",
                        help="instead, sleep and wake 35 tabs this many times")
    args = parser.parse_args()
    if args.stress:
        names = [f"plain~{index}" for index in range(35)]
        server, retries = run(args.exe, names, 14, args.stress, 40 * args.stress + 40)
        for name in names:
            slept = sum(name in report for report in server.reports.values())
            assert slept and server.loads[name] == slept + 1, (name, slept, server.loads[name])
        slept = sum(len(report) for report in server.reports.values())
        print(f"PASS {slept} sleeps and wakes in {args.stress} rounds, {retries} reloads asked twice")
        return
    server, retries = run(args.exe, list(CASES), 15, 1, 60)
    (asleep,) = server.reports.values()
    wrong = {name: ("asleep" if name in asleep else "awake") for name, case in CASES.items()
             if case[0] != (name in asleep)}
    assert not wrong, f"FAIL {wrong}"
    for name in asleep:
        assert server.loads[name] == 2, f"{name} loaded {server.loads[name]} times"
    print(f"PASS {len(asleep)} tabs slept by themselves and loaded again, {retries} reloads asked twice")
    print(f"PASS {len(CASES) - len(asleep)} tabs with something to lose stayed awake")


if __name__ == "__main__":
    main()
