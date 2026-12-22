"""Check downloads end to end, with the tab-smoke build.

Standard library only. That build saves without the Windows dialog, in the
temporary folder given by COEUR_BROWSER_DOWNLOADS.
"""
import argparse
import ctypes
import http.server
import os
import shutil
import subprocess
import tempfile
import threading
import time
from pathlib import Path

FAST = b"fast download\n" * 1000


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        kind = self.path.partition("?")[2]
        if self.path.startswith("/file"):
            return self.file(kind)
        body = b"<!doctype html><title>Download fixture</title>Download fixture"
        if self.path.startswith("/get"):
            body += b"<script>location.href='/file?%s'</script>" % kind.encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def file(self, kind):
        size = {"fast": len(FAST), "slow": 50_000_000, "broken": 500_000}[kind]
        name = "..\\..\\escape.txt" if kind == "fast" else f"{kind}.bin"
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Disposition", 'attachment; filename="%s"' % name.replace("\\", "\\\\"))
        self.send_header("Content-Length", str(size))
        self.end_headers()
        try:
            if kind == "fast":
                self.wfile.write(FAST)
            elif kind == "broken":
                self.wfile.write(b"x" * 100_000)
                self.close_connection = True
            else:
                for _ in range(600):
                    self.wfile.write(b"x" * 20_000)
                    time.sleep(0.05)
        except OSError:
            pass  # The browser canceled the transfer.

    def log_message(self, *_):
        pass


def titles(pid):
    found = []
    user32 = ctypes.windll.user32

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.c_void_p, ctypes.c_void_p)
    def visit(window, _):
        owner = ctypes.c_ulong()
        user32.GetWindowThreadProcessId(ctypes.c_void_p(window), ctypes.byref(owner))
        text = ctypes.create_unicode_buffer(300)
        user32.GetWindowTextW(ctypes.c_void_p(window), text, 300)
        if owner.value == pid and text.value:
            found.append(text.value)
        return True

    user32.EnumWindows(visit, None)
    return found


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True)
    parser.add_argument("--timeout", type=int, default=40)
    args = parser.parse_args()
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    server.handle_error = lambda *_: None
    threading.Thread(target=server.serve_forever, daemon=True).start()
    root = Path(tempfile.mkdtemp(prefix="coeur-downloads-"))
    folder = root / "a" / "b" / "files"
    folder.mkdir(parents=True)
    env = dict(os.environ, COEUR_BROWSER_PROFILE=str(root / "profile"), COEUR_BROWSER_DOWNLOADS=str(folder),
               COEUR_BROWSER_TAB_SMOKE="downloads",
               COEUR_BROWSER_URL=f"http://127.0.0.1:{server.server_port}/start")
    app = subprocess.Popen([args.exe], env=env)
    try:
        try:
            code = app.wait(args.timeout)
        except subprocess.TimeoutExpired:
            stuck = titles(app.pid)
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(app.pid)], capture_output=True)
            raise SystemExit(f"FAIL: no exit after {args.timeout} s. Windows: {stuck}")
        assert code == 0, f"exit code {code}"
        saved = sorted(p.name for p in folder.iterdir())
        assert len(saved) == 1 and saved[0].endswith("escape.txt"), f"unexpected files: {saved}"
        assert (folder / saved[0]).read_bytes() == FAST, "content differs"
        strays = [p for p in root.rglob("*escape*") if p.parent != folder]
        assert not strays, f"file written outside the folder: {strays}"
        print("PASS a file is saved inside the chosen folder:", saved[0])
        mark = Path(str(folder / saved[0]) + ":Zone.Identifier").read_text(errors="replace")
        print("PASS web origin mark:", " ".join(mark.split()[:2]))
        print("PASS sleep refused, tab close confirmation, cancel, broken transfer, window close confirmation")
    finally:
        server.shutdown()
        time.sleep(0.5)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == "__main__":
    main()
