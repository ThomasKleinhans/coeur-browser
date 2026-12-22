"""Check that the empty parts of the top bar behave like a Windows title bar.

Standard library only, with a normal build. Uses a loopback page and a fresh
temporary profile. The window stays on the display chosen with
COEUR_BROWSER_SCREEN.

By default nothing touches the mouse. --mouse also drags the window for about
three seconds, once nobody has used the PC for --idle seconds. The pointer
cannot leave the display of the window during that time.
"""
import argparse
import ctypes as C
import http.server
import os
import shutil
import subprocess
import tempfile
import threading
import time
from ctypes import wintypes as W
from pathlib import Path

PAGE = b"<!doctype html><title>Window check</title><h1>Window check</h1>"
CLIENT, CAPTION = 1, 2
NCHITTEST, CLOSE, NCLBUTTONDBLCLK = 0x84, 0x10, 0xA3
BAR = 40
VISIT = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

user = C.WinDLL("user32")
user.SetProcessDpiAwarenessContext(C.c_void_p(-4))
user.SendMessageW.restype = C.c_ssize_t
user.SendMessageW.argtypes = user.PostMessageW.argtypes = [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]
user.MonitorFromWindow.restype = C.c_void_p
user.GetForegroundWindow.restype = W.HWND


class MonitorInfo(C.Structure):
    _fields_ = [("size", W.DWORD), ("monitor", W.RECT), ("work", W.RECT), ("flags", W.DWORD)]


class LastInput(C.Structure):
    _fields_ = [("size", W.UINT), ("time", W.DWORD)]


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def log_message(self, *_):
        pass


def find_window(pid):
    found = []

    def visit(handle, _):
        owner = W.DWORD()
        user.GetWindowThreadProcessId(handle, C.byref(owner))
        if owner.value == pid and user.IsWindowVisible(handle) and user.GetWindowTextLengthW(handle):
            found.append(handle)
        return True

    user.EnumWindows(VISIT(visit), 0)
    return found[0] if found else None


def bounds(handle):
    box = W.RECT()
    user.GetWindowRect(handle, C.byref(box))
    return box.left, box.top, box.right, box.bottom


def display(handle):
    info = MonitorInfo(size=C.sizeof(MonitorInfo))
    user.GetMonitorInfoW(C.c_void_p(user.MonitorFromWindow(handle, 2)), C.byref(info))
    return info


def place(x, y):
    return (y & 0xFFFF) << 16 | x & 0xFFFF


def until(condition, what, seconds=5):
    limit = time.monotonic() + seconds
    while not condition():
        if time.monotonic() > limit:
            raise AssertionError(what)
        time.sleep(0.05)


def spans(handle, dy):
    """Runs of the same hit test along the window, as (code, start, end)."""
    # A maximized window goes slightly past the edges of its display.
    area = display(handle).monitor
    left, top, right, _ = bounds(handle)
    left, top, right = max(left, area.left), max(top, area.top), min(right, area.right)
    result = []
    for x in range(right - left):
        code = user.SendMessageW(handle, NCHITTEST, 0, place(left + x, top + dy))
        if result and result[-1][0] == code:
            result[-1][2] = x + 1
        else:
            result.append([code, x, x + 1])
    return result


def check_places(handle):
    scale = user.GetDpiForWindow(handle) / 96
    middle = spans(handle, round(BAR / 2 * scale))
    drag = [(a, b) for code, a, b in middle if code == CAPTION and b - a >= 8 * scale]
    controls = [(a, b) for code, a, b in middle if code == CLIENT]
    print("moves the window at", drag, "controls at", controls)
    # Beside the navigation buttons, and between the star and the menu.
    assert len(drag) >= 2, "no empty place moves the window"
    # Four navigation buttons, address, star, menu and the window buttons.
    assert len(controls) == 8, "a control lost its clicks"
    below = spans(handle, round((BAR + 6) * scale))
    assert all(code != CAPTION for code, *_ in below), "the page moves the window"
    edge = spans(handle, 1)
    assert all(code != CAPTION for code, *_ in edge) or user.IsZoomed(handle), "no top edge to resize"
    return max(drag, key=lambda span: span[1] - span[0])


def empty_place(handle):
    """A point of the screen in the widest part that moves the window."""
    runs = [span for span in spans(handle, 20) if span[0] == CAPTION]
    _, start, end = max(runs, key=lambda span: span[2] - span[1])
    area = display(handle).monitor
    left, top, *_ = bounds(handle)
    return max(left, area.left) + (start + end) // 2, max(top, area.top) + 20


def double_click(handle, x, y):
    user.PostMessageW(handle, NCLBUTTONDBLCLK, CAPTION, place(x, y))


def idle_seconds():
    last = LastInput(size=C.sizeof(LastInput))
    user.GetLastInputInfo(C.byref(last))
    return ((C.windll.kernel32.GetTickCount() - last.time) & 0xFFFFFFFF) / 1000


def drag(start, end, area):
    user.ClipCursor(C.byref(area))
    user.SetCursorPos(*start)
    time.sleep(0.1)
    user.mouse_event(2, 0, 0, 0, 0)
    try:
        for step in range(1, 21):
            # Windows drops the limit when another window becomes active.
            user.ClipCursor(C.byref(area))
            user.SetCursorPos(*(a + (b - a) * step // 20 for a, b in zip(start, end)))
            user.mouse_event(1, 0, 0, 0, 0)
            time.sleep(0.015)
        time.sleep(0.2)
    finally:
        user.mouse_event(4, 0, 0, 0, 0)
    time.sleep(0.4)


def check_mouse(handle, span, idle):
    print(f"waiting for {idle} seconds without input")
    until(lambda: idle_seconds() >= idle, "the PC is in use, nothing was moved", 3600)
    info = display(handle)
    area = info.monitor
    pointer, before = W.POINT(), user.GetForegroundWindow()
    user.GetCursorPos(C.byref(pointer))
    # A window follows the pointer, so holding the pointer holds the window.
    if not user.ClipCursor(C.byref(area)):
        raise AssertionError("the pointer cannot be held on this display")
    try:
        left, top, right, bottom = bounds(handle)
        grip = (left + sum(span) // 2, top + 20)
        # The window must be the one that receives the click.
        user.WindowFromPoint.restype = W.HWND
        user.SetWindowPos(handle, W.HWND(-1), 0, 0, 0, 0, 0x13)
        assert user.WindowFromPoint(W.POINT(*grip)) == handle, "another window is in front"
        drag(grip, (grip[0] - 120, grip[1] + 60), area)
        moved = bounds(handle)
        # Windows starts the move after a few pixels.
        shift = moved[0] - left, moved[1] - top
        assert abs(shift[0] + 120) <= 12 and abs(shift[1] - 60) <= 12, f"moved by {shift}"
        assert (moved[2] - moved[0], moved[3] - moved[1]) == (right - left, bottom - top), "resized"
        print("PASS drag moves the window and keeps its size")

        grip = (grip[0] - 120, grip[1] + 60)
        drag(grip, (grip[0], area.top), area)
        assert user.IsZoomed(handle), "the top edge did not maximize the window"
        print("PASS the top edge maximizes")
        grip = empty_place(handle)
        drag(grip, (grip[0], grip[1] + 200), area)
        assert not user.IsZoomed(handle), "a maximized window did not come loose"
        print("PASS dragging a maximized window restores it")
        grip = empty_place(handle)
        drag(grip, (area.left, grip[1]), area)
        x0, y0, x1, y1 = bounds(handle)
        half = (area.right - area.left) / 2
        assert abs(x0 - area.left) < 12 and abs(x1 - x0 - half) < 24, f"not snapped: {x0, y0, x1, y1}"
        print("PASS the left edge snaps to half of the display")
    finally:
        user.ClipCursor(None)
        user.SetWindowPos(handle, W.HWND(-2), 0, 0, 0, 0, 0x13)
        user.SetCursorPos(pointer.x, pointer.y)
        if before:
            user.SetForegroundWindow(before)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--mouse", action="store_true")
    parser.add_argument("--idle", type=int, default=60)
    options = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = tempfile.mkdtemp(prefix="coeur-window-")
    env = dict(
        os.environ,
        COEUR_BROWSER_PROFILE=profile,
        COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/",
    )
    process = subprocess.Popen([options.exe.resolve()], env=env)
    try:
        until(lambda: find_window(process.pid), "no window", 20)
        time.sleep(3)
        handle = find_window(process.pid)
        home = display(handle).monitor
        span = check_places(handle)
        print("PASS places in a normal window")

        normal = bounds(handle)
        x, y = normal[0] + sum(span) // 2, normal[1] + 20
        double_click(handle, x, y)
        until(lambda: user.IsZoomed(handle), "double click did not maximize")
        time.sleep(1)
        wide = check_places(handle)
        double_click(handle, home.left + sum(wide) // 2, home.top + 20)
        until(lambda: not user.IsZoomed(handle), "double click did not restore")
        until(lambda: bounds(handle) == normal, "the window did not return to its place")
        print("PASS double click maximizes and restores")

        if options.mouse:
            check_mouse(handle, span, options.idle)
        now = display(handle).monitor
        assert (now.left, now.top) == (home.left, home.top), "the window changed display"
        user.PostMessageW(handle, CLOSE, 0, 0)
        assert process.wait(20) == 0, "exit code"
        print("PASS normal exit")
    finally:
        if process.poll() is None:
            process.kill()
        server.shutdown()
        time.sleep(1)
        shutil.rmtree(profile, ignore_errors=True)


if __name__ == "__main__":
    main()
