"""Check that the browser contacts nobody on its own, with the tab-smoke build.

Standard library only. Opens one loopback page in a fresh temporary profile,
records Chromium's network log and lists every other address requested. Looks
for ports the browser opens to the network, which make Windows show a question
about its firewall.
Chromium may test whether the DNS servers set in Windows support encryption.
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
from urllib.parse import urlsplit


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", "5")
        self.end_headers()
        self.wfile.write(b"Quiet")

    def log_message(self, *_):
        pass


def open_ports(pid):
    """Ports of the browser process that other devices can reach."""
    lines = subprocess.run(["netstat", "-ano"], capture_output=True, text=True, errors="replace").stdout
    rows = [line.split() for line in lines.splitlines() if line.split()[-1:] == [str(pid)]]
    # An address that waits for others has no remote port.
    return {f"{row[0]} {row[1]}" for row in rows
            if row[2].endswith((":0", ":*")) and not row[1].startswith(("127.", "[::1]"))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--seconds", type=int, default=45)
    args = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    server.handle_error = lambda *_: None
    threading.Thread(target=server.serve_forever, daemon=True).start()
    root = Path(tempfile.mkdtemp(prefix="coeur-network-"))
    log = root / "net.json"
    try:
        env = dict(os.environ, COEUR_BROWSER_PROFILE=str(root / "profile"), COEUR_BROWSER_NETLOG=str(log),
                   COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start")
        app = subprocess.Popen([args.exe], env=env)
        ports, end = set(), time.monotonic() + args.seconds
        while time.monotonic() < end:
            time.sleep(1)
            ports |= open_ports(app.pid)
        subprocess.run(["taskkill", "/PID", str(app.pid)], capture_output=True)
        try:
            code = app.wait(15)
        except subprocess.TimeoutExpired:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
            raise SystemExit("FAIL no exit after the window was closed")
        assert code == 0, f"exit code {code:#x}"
        urls = {e["params"]["url"] for e in json.loads(log.read_text("utf-8"))["events"]
                if "url" in (e.get("params") or {})}
        assert any(urlsplit(url).hostname == "127.0.0.1" for url in urls), "the log misses the page"
        outside = {url for url in urls if urlsplit(url).hostname != "127.0.0.1"}
        dns = {url for url in outside if urlsplit(url).path == "/dns-query"}
        assert outside == dns, sorted(outside - dns)
        assert not ports, f"open to the network: {sorted(ports)}"
        print("PASS no request but the page in", args.seconds, "s. DNS tests:",
              sorted({urlsplit(url).hostname for url in dns}) or "none")
        print("PASS no port open to the network")
    finally:
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    main()
