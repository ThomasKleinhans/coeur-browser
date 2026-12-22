"""Check automatic updates from end to end, with a package of the tab-smoke build.

Standard library only. Installs the package in temporary folders, then offers it
made-up versions from a local server. The entry in the list of installed apps is
real for the duration of the check, and removed at the end.
"""
import hashlib
import http.server
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
import time
import winreg
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CoeurBrowser"
SHELL = Path(os.environ["SystemRoot"], r"System32\WindowsPowerShell\v1.0\powershell.exe")


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        server = self.server
        if self.path == "/start":
            return self.reply(b"<title>Start</title>", "text/html")
        if not self.path.startswith("/releases/"):
            return self.send_error(404)  # The icon of the start page.
        server.seen.append((self.path, self.headers.get("Range"), self.headers.get("Cookie")))
        if self.path == "/releases/latest/download/coeur-browser-update.json":
            return self.reply(json.dumps(server.release).encode(), "application/octet-stream")
        if self.path != f"/releases/download/v{server.release['version']}/{server.package.name}":
            return self.send_error(404)
        size = server.package.stat().st_size
        asked = re.fullmatch(r"bytes=(\d+)-", self.headers.get("Range") or "")
        first = int(asked[1]) if asked else 0
        self.send_response(206 if asked else 200)
        if asked:
            self.send_header("Content-Range", f"bytes {first}-{size - 1}/{size}")
        self.send_header("Content-Length", str(size - first))
        self.end_headers()
        sent = 0
        with server.package.open("rb") as source:
            source.seek(first)
            while block := source.read(1 << 20):
                self.wfile.write(block)
                sent += len(block)
                if server.cut and sent >= server.cut:
                    server.cut = 0
                    self.close_connection = True
                    return
                time.sleep(server.pause)

    def reply(self, body, kind):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Set-Cookie", "page=1" if kind == "text/html" else "server=1")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *_):
        pass


class Server(http.server.ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self):
        super().__init__(("127.0.0.1", 0), Handler)
        self.seen, self.release, self.package = [], {}, None
        self.cut, self.pause = 0, 0

    def handle_error(self, *_):
        pass


def wait(what, test, seconds=60):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if value := test():
            return value
        time.sleep(0.1)
    raise SystemExit(f"FAIL {what}: nothing after {seconds} s")


def passed(what):
    print("PASS", what, flush=True)


def installed():
    try:
        winreg.CloseKey(winreg.OpenKey(winreg.HKEY_CURRENT_USER, KEY))
        return True
    except FileNotFoundError:
        return False


def make(source, folder, version):
    """The same program under another version, with one more file to tell it."""
    name = f"coeur-browser-{version}-windows-x64"
    marker = version.encode()
    lines = (source / "files.sha256").read_text().splitlines()
    lines.append(f"{hashlib.sha256(marker).hexdigest()}  marker.txt")
    path = folder / f"{name}.zip"
    with zipfile.ZipFile(path, "w", zipfile.ZIP_STORED) as target:
        for file in source.rglob("*"):
            if file.is_file() and file.name != "files.sha256":
                target.write(file, f"{name}/{file.relative_to(source).as_posix()}")
        target.writestr(f"{name}/marker.txt", marker)
        target.writestr(f"{name}/files.sha256", "\n".join(lines) + "\n")
    with path.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    return path, {"version": version, "sha256": digest, "size": path.stat().st_size}


def processes(target):
    """IDs of the main processes of the installed copy."""
    script = ("Get-CimInstance Win32_Process -Filter \"Name='coeur_browser.exe'\" | Where-Object "
              "{ $_.CommandLine -notmatch '--type=' } | ForEach-Object { \"$($_.ProcessId) $($_.ExecutablePath)\" }")
    lines = subprocess.run([SHELL, "-NoProfile", "-Command", script], capture_output=True, text=True).stdout.splitlines()
    return [int(line.split(" ", 1)[0]) for line in lines if line.split(" ", 1)[1].lower().startswith(str(target).lower())]


def main():
    assert os.environ.get("COEUR_BROWSER_SCREEN"), "Set COEUR_BROWSER_SCREEN first"
    assert not installed(), "Coeur Browser is installed for this user. This check would replace its entry."
    (package,) = (ROOT / "target/package").glob("coeur-browser-*.zip")
    work = Path(tempfile.mkdtemp(prefix="coeur-update-"))
    server = Server()
    threading.Thread(target=server.serve_forever, daemon=True).start()
    base = f"http://127.0.0.1:{server.server_port}"
    env = dict(os.environ, LOCALAPPDATA=str(work / "local"), APPDATA=str(work / "roaming"),
               COEUR_BROWSER_URL=f"{base}/start", COEUR_BROWSER_UPDATES=f"{base}/releases")
    target = work / "local/Programs/Coeur Browser"
    stage = target.with_name("Coeur Browser.update")
    running = []

    def launch(**more):
        app = subprocess.Popen([target / "coeur_browser.exe"], env=env | more)
        running.append(app.pid)
        return app

    def close(app):
        time.sleep(1)
        subprocess.run(["taskkill", "/PID", str(app.pid)], capture_output=True)
        code = app.wait(20)
        assert code == 0, f"exit code {code:#x}"

    try:
        (work / "zip").mkdir()
        (work / "roaming").mkdir()
        source = ROOT / "target/package" / package.stem
        threads = [threading.Thread(target=lambda v=v: made.__setitem__(v, make(source, work / "zip", v)))
                   for v in ("99.0.0", "99.0.1")]
        made = {}
        for thread in threads:
            thread.start()
        subprocess.run([SHELL, "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", source / "setup.ps1", "-Quiet"],
                       env=env, check=True, capture_output=True)
        for thread in threads:
            thread.join()

        # A cut download continues, and the version installs on exit.
        server.package, server.release = made["99.0.0"]
        server.cut = 150 << 20
        app = launch()
        wait("the download", (stage / "update.json").is_file)
        ranges = [seen[1] for seen in server.seen if seen[0].endswith(".zip")]
        assert ranges[0] is None and len(ranges) == 2 and int(ranges[1][6:-1]) >= 100 << 20, ranges
        assert not any("page" in (seen[2] or "") for seen in server.seen), "a cookie of the profile was sent"
        passed("a cut download continues where it stopped, without the cookies of the profile")
        assert not (target / "marker.txt").exists()
        close(app)
        start = time.monotonic()
        wait("the installation", lambda: not stage.exists())
        assert (target / "marker.txt").read_text() == "99.0.0"
        passed(f"the version installs on exit, in {time.monotonic() - start:.0f} s")
        time.sleep(1)
        assert not processes(target), "a browser is open"
        passed("nothing stays open")

        # The next version is damaged, then interrupted by quitting.
        stage_part = stage / "coeur-browser-99.0.1-windows-x64.zip.part"
        server.package, good = made["99.0.1"]
        server.release = good | {"sha256": "0" * 64}
        server.seen.clear()
        env["COEUR_BROWSER_PROFILE"] = str(work / "second")
        app = launch()
        wait("the damaged download", lambda: any(seen[0].endswith(".zip") for seen in server.seen))
        wait("its removal", lambda: stage.exists() and not list(stage.iterdir()))
        time.sleep(1)
        assert not (stage / "update.json").exists()
        close(app)
        assert (target / "marker.txt").read_text() == "99.0.0"
        passed("a damaged download is never installed")
        server.release, server.pause = good, 0.05
        env["COEUR_BROWSER_PROFILE"] = str(work / "third")
        app = launch()
        wait("half a download", lambda: stage_part.exists() and stage_part.stat().st_size > 20 << 20)
        close(app)
        assert stage_part.exists() and not (stage / "update.json").exists()
        passed("quitting during a download is clean")

        # The browser restarts itself into the new version.
        server.pause = 0
        server.seen.clear()
        app = launch(COEUR_BROWSER_TAB_SMOKE="restart")
        wait("the restart", lambda: app.poll() is not None)
        assert app.returncode == 0, f"exit code {app.returncode:#x}"
        start = time.monotonic()
        assert next(seen[1] for seen in server.seen if seen[0].endswith(".zip")), "the download started again"
        server.release = good | {"version": "0.0.1"}
        (pid,) = wait("the new browser", lambda: processes(target))
        running.append(pid)
        seconds = time.monotonic() - start
        assert (target / "marker.txt").read_text() == "99.0.1" and not stage.exists()
        passed(f"the restart opens the new version, after {seconds:.0f} s")
        time.sleep(4)
        subprocess.run(["taskkill", "/PID", str(pid)], capture_output=True)
        wait("the end", lambda: not processes(target), 20)
        passed("and it closes normally")
    finally:
        for pid in running:
            if pid in processes(target):
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(pid)], capture_output=True)
        server.shutdown()
        if installed():
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, KEY)
        time.sleep(1)
        shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
