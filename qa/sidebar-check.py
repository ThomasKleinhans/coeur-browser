"""Check site icons, favourite pages and clicks in the sidebar, with the tab-smoke build.

Requires `pillow`. Uses loopback pages and a fresh temporary profile. Clicks are
messages to the test window: nothing touches the mouse. The window stays on the
display chosen with COEUR_BROWSER_SCREEN.
"""
import argparse
import collections
import ctypes as C
import http.server
import io
import json
import os
import shutil
import subprocess
import tempfile
import threading
import time
from ctypes import wintypes as W
from pathlib import Path
from urllib.parse import urlsplit

from PIL import Image

from scenes import capture, user, window

MOVE, LEFT, MIDDLE = 0x200, (0x201, 0x202, 1), (0x207, 0x208, 0x10)
# Page: color of its icon. Each one is served from its own host name.
SITES = {"red": (220, 30, 40), "green": (20, 170, 60), "plain": None}
user.WindowFromPoint.argtypes = [W.POINT]
user.WindowFromPoint.restype = W.HWND
user.PostMessageW.argtypes = [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        path = urlsplit(self.path).path.strip("/")
        self.server.seen[path] += 1
        name = path.removesuffix(".png")
        if path != name and SITES.get(name):
            data = io.BytesIO()
            Image.new("RGB", (64, 64), SITES[name]).save(data, "PNG")
            return self.reply(data.getvalue(), "image/png")
        if path == "favicon.ico":
            return self.send_error(404)
        color = SITES.get(name.partition("-")[0])
        icon = f"<link rel=icon href=/{name.partition('-')[0]}.png>" if color else ""
        # The button counts the clicks that reach the page.
        self.reply(f"<!doctype html><title>{name}</title>{icon}<body style='margin:0'>"
                   "<button style='width:100vw;height:100vh' onclick=\"fetch('/clicked')\">Page</button>".encode())

    def reply(self, body, kind="text/html"):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def handle_error(self, *_):
        pass


class Browser:
    def __init__(self, exe, profile, start, seen):
        self.profile, self.seen = profile, seen
        (profile / "state.json").unlink(missing_ok=True)
        env = dict(os.environ, COEUR_BROWSER_PROFILE=str(profile), COEUR_BROWSER_URL=start,
                   COEUR_BROWSER_TAB_SMOKE="sidebar", COEUR_BROWSER_IDLE_SECS="2",
                   COEUR_BROWSER_COOLDOWN_SECS="1", COEUR_BROWSER_BUDGET_MIB="0")
        self.app = subprocess.Popen([exe], env=env)

    def state(self):
        for _ in range(50):
            try:
                return json.loads((self.profile / "state.json").read_text(encoding="utf-8"))
            except (OSError, ValueError):
                time.sleep(0.05)
        raise AssertionError("no state")

    def until(self, what, test, seconds=10):
        limit = time.monotonic() + seconds
        while True:
            state = self.state()
            if test(state):
                return state
            if time.monotonic() > limit:
                capture(window(self.app.pid)[0], Path(tempfile.gettempdir()) / "sidebar-check.png")
                raise AssertionError(f"{what}: {state}, requests: {dict(self.seen)}")
            time.sleep(0.05)

    def order(self, text):
        part = self.profile / "order.part"
        part.write_text(text, encoding="utf-8")
        part.replace(self.profile / "order.txt")
        # The state is written right after the command has run.
        limit = time.monotonic() + 5
        while (self.profile / "order.txt").exists() and time.monotonic() < limit:
            time.sleep(0.02)
        time.sleep(0.35)

    def loaded(self):
        return self.until("active page not loaded", lambda s: active(s)["loaded"])

    def bounds(self):
        box = W.RECT()
        user.GetWindowRect(W.HWND(window(self.app.pid)[0]), C.byref(box))
        return box

    def click(self, name, button=LEFT, at=(0.4, 0.5)):
        x, y, w, h = self.state()["places"][name]
        # The checks run on a display at 100%.
        box = self.bounds()
        x, y = box.left + round(x + w * at[0]), box.top + round(y + h * at[1])
        target = user.WindowFromPoint(W.POINT(x, y))
        point = W.POINT(x, y)
        user.ScreenToClient(W.HWND(target), C.byref(point))
        place = (point.y & 0xFFFF) << 16 | point.x & 0xFFFF
        down, up, held = button
        for message, keys in ((MOVE, 0), (down, held), (up, 0)):
            user.PostMessageW(target, message, keys, place)
            time.sleep(0.08)
        time.sleep(0.3)

    def pixel(self, name, at):
        """Color of a point of a control, in the captured window."""
        file = self.profile / "capture.png"
        capture(window(self.app.pid)[0], file)
        x, y, w, h = self.state()["places"][name]
        with Image.open(file) as image:
            return image.getpixel((x + at[0], y + (at[1] or h // 2)))

    def tile_color(self, name):
        _, _, w, h = self.state()["places"][name]
        return self.pixel(name, (w // 2, h // 2))

    def quit(self):
        self.order("quit")
        assert self.app.wait(20) == 0, "exit code"


def active(state):
    return next(tab for tab in state["tabs"] if tab["id"] == state["active"])


def close_to(color, wanted):
    return max(abs(a - b) for a, b in zip(color, wanted)) < 12


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    exe = parser.parse_args().exe
    server = Server(("127.0.0.1", 0), Handler)
    server.seen = collections.Counter()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = server.server_port
    start = f"http://127.0.0.1:{port}/start"
    red, green, plain = (f"http://{name}.localhost:{port}/{name}" for name in SITES)
    profile = Path(tempfile.mkdtemp(prefix="coeur-sidebar-"))
    seen = server.seen
    browser = Browser(exe, profile, start, seen)
    try:
        # Icons
        browser.until("start", lambda s: active(s)["loaded"], 20)
        first = browser.state()["active"]
        browser.order(f"open {red}")
        tab = active(browser.until("icon of the page", lambda s: active(s)["icon"]))["id"]
        row = f"tab {tab}"
        x = next((x for x in range(4, 44) if close_to(browser.pixel(row, (x, 0)), SITES["red"])), None)
        assert x, "the icon is not in the tab"
        browser.order("star")
        browser.until("tile", lambda s: f"tile {red}" in s["places"])
        assert close_to(browser.tile_color(f"tile {red}"), SITES["red"]), "the icon is not in the tile"
        # Chromium asks for it too, for itself.
        asked = seen["red.png"]
        assert asked <= 2, f"the icon was asked {asked} times"
        browser.order(f"open {red}-2")
        browser.until("icon of the second page", lambda s: active(s)["icon"])
        second = browser.state()["active"]
        assert seen["red.png"] == asked, "the same icon was asked again"
        browser.order(f"open {plain}")
        letter = browser.loaded()["active"]
        time.sleep(1)
        assert not active(browser.state())["icon"], "an icon came from nowhere"
        icons = profile / "icons.dat"
        browser.order("private")
        browser.order(f"go {green}")
        browser.loaded()
        time.sleep(1)
        private = active(browser.state())
        assert not private["icon"] and seen["green.png"] < 2, "a private tab took an icon"
        print("PASS icons in the tab and in the tile, asked once, none in a private tab")

        # Middle click
        before = browser.state()
        browser.click(f"tab {second}", MIDDLE)
        browser.until("middle click on another tab", lambda s: second not in s["listed"])
        assert browser.state()["active"] == before["active"], "the selection moved"
        browser.click(f"tab {private['id']}", MIDDLE)
        browser.until("middle click on the selected tab", lambda s: private["id"] not in s["listed"])
        browser.click(f"tab {letter}", MIDDLE)
        browser.until("middle click", lambda s: s["listed"] == [first, tab])
        print("PASS a middle click closes a tab")

        # One click while the address field is open
        for what, target, at in (("close button", None, (0.93, 0.5)), ("tab", f"tab {first}", (0.4, 0.5)),
                                 ("page", "page", (0.1, 0.8)), ("tile", f"tile {red}", (0.5, 0.5))):
            browser.order("new")
            state = browser.until("address field", lambda s: s["address"] and active(s)["loaded"])
            time.sleep(1)  # A page takes no input before it is painted.
            new, clicks = state["active"], seen["clicked"]
            browser.click(target or f"tab {new}", at=at)
            state = browser.until(f"{what}: the field stays open", lambda s: not s["address"])
            if what == "close button":
                browser.until("the new tab stays", lambda s: new not in s["listed"])
                continue
            if what == "tab":
                browser.until("the other tab did not open", lambda s: s["active"] == first)
            elif what == "page":
                browser.until("the page did not get the click", lambda s: seen["clicked"] == clicks + 1)
            else:
                browser.until("the favourite did not open", lambda s: active(s)["favourite"] == red)
            browser.click(f"tab {new}", MIDDLE)
            browser.until("clean", lambda s: new not in s["listed"])
        print("PASS one click closes the address field and acts")

        # The page of a favourite
        state = browser.loaded()
        page = state["active"]
        assert page not in state["listed"] and len(state["listed"]) == 2, "it is among the tabs"
        browser.order(f"go {red}-moved")
        browser.until("moved", lambda s: active(s)["url"].endswith("-moved") and active(s)["loaded"])
        browser.order("create")
        browser.order("workspace 1")
        work = browser.loaded()
        assert work["workspace"] == 1 and page not in work["listed"]
        loads = seen["red-moved"]
        time.sleep(5)
        states = {t["id"]: t["loaded"] for t in browser.state()["tabs"]}
        assert not states[first] and not states[tab], "unused tabs did not sleep"
        assert states[page], "the page of the favourite did not stay loaded"
        browser.click(f"tile {red}", at=(0.5, 0.5))
        state = browser.until("favourite in another workspace", lambda s: s["active"] == page)
        assert state["workspace"] == 1 and state["listed"] == work["listed"]
        assert active(state)["url"].endswith("-moved") and seen["red-moved"] == loads, "it was loaded again"
        browser.click(f"tile {red}", MIDDLE, at=(0.5, 0.5))
        state = browser.until("closing the favourite", lambda s: all(t["id"] != page for t in s["tabs"]))
        assert state["active"] == work["active"] and f"tile {red}" in state["places"]
        browser.click(f"tile {red}", at=(0.5, 0.5))
        browser.until("opening it again", lambda s: active(s)["favourite"] == red and active(s)["loaded"])
        print("PASS a favourite keeps one loaded page, outside the tabs, for all workspaces")

        # Restart
        browser.quit()
        assert icons.is_file() and b"PNG" not in icons.read_bytes(), "icons.dat is readable"
        asked = seen["red.png"]
        browser = Browser(exe, profile, start, seen)
        state = browser.until("restart", lambda s: s["tabs"] and active(s)["loaded"], 20)
        assert active(state)["favourite"] == red and state["workspace"] == 1
        assert all(t["icon"] for t in state["tabs"] if ".localhost" in t["url"]), "an icon was lost"
        browser.until("icon of the tile", lambda _: close_to(browser.tile_color(f"tile {red}"), SITES["red"]))
        assert seen["red.png"] == asked, "an icon was asked again"
        browser.quit()
        print("PASS icons and the favourite come back after a restart")
    finally:
        if browser.app.poll() is None:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(browser.app.pid)], capture_output=True)
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
