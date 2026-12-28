"""Capture every view of the browser, with the tab-smoke build.

Standard library and Pillow only. Uses a loopback page, a fresh temporary
profile and made-up data. The window stays on the display chosen with
COEUR_BROWSER_SCREEN and is captured without coming to the front.
"""
import argparse
import ctypes as C
import http.server
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
from ctypes import wintypes as W
from pathlib import Path

from PIL import Image

PAGE = b"""<!doctype html><title>Browser fixture</title>
<style>body{font:18px/1.6 Segoe UI;margin:48px;max-width:640px;height:2000px}</style>
<h1>Browser fixture</h1><p>This fixture is a short page served from this PC.
A fixture has nothing to load.</p>
<script>if (location.search == "?ask") navigator.geolocation.getCurrentPosition(() => {});</script>"""

IMPORTED = {"roots": {"bookmark_bar": {"children": [
    {"name": "Rust standard library", "url": "https://doc.rust-lang.org/std/"},
    {"name": "Travel", "children": [
        {"name": f"Hiking trail {index}", "url": f"https://trails.example/{index}"} for index in range(90)]},
]}}}

user, gdi = C.WinDLL("user32"), C.WinDLL("gdi32")
user.SetProcessDpiAwarenessContext(C.c_void_p(-4))
for function in (user.GetDC, gdi.CreateCompatibleDC, gdi.CreateCompatibleBitmap, gdi.SelectObject):
    function.restype = C.c_void_p
VISIT = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def log_message(self, *_):
        pass


def window(pid):
    """The titled window of the process and its title."""
    found = []

    def visit(handle, _):
        owner = W.DWORD()
        user.GetWindowThreadProcessId(handle, C.byref(owner))
        text = C.create_unicode_buffer(200)
        user.GetWindowTextW(handle, text, 200)
        if owner.value == pid and user.IsWindowVisible(handle) and text.value:
            found.append((handle, text.value))
        return True

    user.EnumWindows(VISIT(visit), 0)
    return found[0] if found else (None, "")


def capture(handle, path):
    box = W.RECT()
    user.GetWindowRect(handle, C.byref(box))
    w, h = box.right - box.left, box.bottom - box.top
    screen = C.c_void_p(user.GetDC(None))
    memory = C.c_void_p(gdi.CreateCompatibleDC(screen))
    bitmap = C.c_void_p(gdi.CreateCompatibleBitmap(screen, w, h))
    gdi.SelectObject(memory, bitmap)
    user.PrintWindow(W.HWND(handle), memory, 2)
    header = (C.c_int32 * 10)(40, w, -h, 1 | 32 << 16)
    pixels = C.create_string_buffer(w * h * 4)
    gdi.GetDIBits(memory, bitmap, 0, h, pixels, header, 0)
    Image.frombuffer("RGB", (w, h), pixels, "raw", "BGRX", 0, 1).save(path)
    gdi.DeleteObject(bitmap)
    gdi.DeleteDC(memory)
    user.ReleaseDC(None, screen)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("output", type=Path)
    options = parser.parse_args()
    options.output.mkdir(parents=True, exist_ok=True)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = Path(tempfile.mkdtemp(prefix="coeur-scenes-"))
    favourites = profile / "other/Google/Chrome/User Data/Default/Bookmarks"
    favourites.parent.mkdir(parents=True)
    favourites.write_text(json.dumps(IMPORTED), encoding="utf-8")
    env = dict(
        os.environ,
        # The browser looks there for the favourites of other browsers.
        LOCALAPPDATA=str(profile / "other"),
        APPDATA=str(profile / "other"),
        COEUR_BROWSER_TAB_SMOKE="scenes",
        COEUR_BROWSER_PROFILE=str(profile),
        COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start",
    )
    process = subprocess.Popen([options.exe], env=env)
    # Every new view gives the next one ten seconds to appear.
    done, limit = set(), time.monotonic() + 15
    try:
        while process.poll() is None and time.monotonic() < limit:
            handle, title = window(process.pid)
            name = re.fullmatch(r"Scene (\d+) (\w+) ([\w-]+)", title)
            if name and title not in done:
                done.add(title)
                time.sleep(0.5)
                capture(handle, options.output / f"{'-'.join(name.groups())}.png")
                limit = time.monotonic() + 10
            time.sleep(0.05)
        code = process.poll()
    finally:
        if process.poll() is None:
            process.kill()
        server.shutdown()
        shutil.rmtree(profile, ignore_errors=True)
    print(f"{len(done)} views captured, exit code {code}")
    raise SystemExit(0 if len(done) == 110 and code == 0 else 1)


if __name__ == "__main__":
    main()
