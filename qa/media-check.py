"""Play an H.264 and AAC file, then the same as a stream, and look and listen.

Standard library only, plus the modules of compatibility-check.py. Uses a
loopback page and a fresh temporary profile. The sound is analysed in the page
and never reaches the speakers. Needs a graphics card that decodes H.264.
"""
import argparse
import http.server
import importlib
import json
import re
import shutil
import tempfile
import threading
import time
from pathlib import Path

from scenes import C, W, user, window

HERE = Path(__file__).resolve().parent
compatibility = importlib.import_module("compatibility-check")
user.WindowFromPoint.argtypes, user.WindowFromPoint.restype = [W.POINT], W.HWND
user.PostMessageW.argtypes = [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]
SECONDS = 6


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/":
            return self.answer((HERE / "media.html").read_bytes(), "text/html")
        file = HERE / "media" / self.path.strip("/")
        if self.path not in ("/plain.mp4", "/fragmented.mp4", "/radio.aac"):
            return self.send_error(404)
        self.answer(file.read_bytes(), "audio/aac" if file.suffix == ".aac" else "video/mp4")

    def answer(self, body, kind):
        """A video seeks only when its server gives parts of the file."""
        part = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        first, total = 0, len(body)
        if part:
            first = int(part[1])
            body = body[first : int(part[2] or total) + 1]
        self.send_response(206 if part else 200)
        if part:
            self.send_header("Content-Range", f"bytes {first}-{first + len(body) - 1}/{total}")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.path == "/results":
            self.server.results = json.loads(body)
        else:
            self.server.ready = True
        self.answer(b"", "text/plain")

    def log_message(self, *_):
        pass


def click(browser):
    """Sound needs a real click in the page."""
    handle, _ = window(browser.pid)
    box = W.RECT()
    user.GetWindowRect(W.HWND(handle), C.byref(box))
    point = W.POINT((box.left + box.right) // 2, (box.top + box.bottom) // 2)
    target = user.WindowFromPoint(point)
    user.ScreenToClient(W.HWND(target), C.byref(point))
    for message, keys in ((0x200, 0), (0x201, 1), (0x202, 0)):
        user.PostMessageW(target, message, keys, point.y << 16 | point.x)
        time.sleep(0.05)


def judge(name, played):
    """Each line of the report: what was checked, whether it holds, details."""
    if "error" in played:
        yield f"{name} plays", False, played["error"]
        return
    flashes, tones = played["flashes"], played["tones"]
    yield f"{name} plays to its end", abs(played["duration"] - SECONDS) < 0.2, f"{played['duration']:.2f} s"
    yield f"{name} shows its pictures", len(flashes) == SECONDS, f"{len(flashes)} flashes"
    yield f"{name} has its sound", len(tones) == SECONDS, f"{len(tones)} tones"
    if len(flashes) == len(tones) == SECONDS:
        gap = max(abs(seen - heard) for seen, heard in zip(flashes, tones))
        yield f"{name} keeps sound and picture together", gap < 0.15, f"{gap * 1000:.0f} ms apart at most"
    yield f"{name} seeks", played["seek"], ""
    yield f"{name} drops few pictures", played["dropped"] <= played["frames"] * 0.05, (
        f"{played['dropped']} of {played['frames']}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    exe = str(Path(parser.parse_args().exe).resolve(strict=True))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads, server.ready, server.results = True, False, None
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = tempfile.mkdtemp(prefix="coeur-media-")
    browser = compatibility.start(exe, server, "/", profile)
    try:
        compatibility.until("page", lambda: server.ready, 30)
        time.sleep(0.5)
        click(browser)
        compatibility.until("videos", lambda: server.results, 50)
        compatibility.stop(browser)
    finally:
        browser.kill()
        time.sleep(0.5)
        shutil.rmtree(profile, ignore_errors=True)
    lines = [(name, value is True, "") for name, value in server.results["claims"].items()]
    lines += judge("a file", server.results["file"])
    lines += judge("a stream", server.results["stream"])
    radio = server.results["radio"]
    good = radio.get("level", -200) > -60 and abs(radio["pitch"] - 1000) < 40
    lines.append(("raw AAC at a low rate has the right pitch", good, radio.get("error") or f"{radio['pitch']:.0f} Hz"))
    for name, good, details in lines:
        print("PASS" if good else "FAIL", name, f"({details})" if details else "")
    if not all(good for _, good, _ in lines):
        raise SystemExit("media check failed")


if __name__ == "__main__":
    main()
