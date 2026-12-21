"""Loopback-only helpers for the matched Firefox / Coeur Browser trial."""

import json
from pathlib import Path
import secrets
from urllib.parse import parse_qs, urlsplit
from zipfile import ZipFile

FIXTURES = Path(__file__).with_name("matched")
DISCARDED = [i for i in range(1, 51) if i % 10 not in (0, 8, 9)]
STATES = {("1", "initial"), ("1", "restored"), ("8", "initial"), ("8", "retained")}


class StateProbe:
    def __init__(self):
        self.token = secrets.token_hex(24)
        self.visits = {}
        self.samples = {}
        self.drained = False
        self.firefox_result = None

    def get(self, handler):
        path = urlsplit(handler.path)
        tab = parse_qs(path.query).get("tab", [""])[0]
        if path.path == "/state-seed" and tab in ("1", "8"):
            with handler.server.ready_lock:
                first = tab not in self.visits
                self.visits[tab] = self.visits.get(tab, 0) + 1
            handler.send(200, b"first" if first else b"again")
        elif path.path == "/retained-probe":
            with handler.server.ready_lock:
                drained = self.drained
            handler.send(200 if drained else 409)
        else:
            return False
        return True

    def post(self, handler):
        path = urlsplit(handler.path)
        if path.path not in ("/state-sample", "/matched-result"):
            return False
        if path.path == "/matched-result" and not secrets.compare_digest(
            handler.headers.get("X-Bench-Token", ""), self.token
        ):
            handler.send(403)
            return True
        length = handler.headers.get("Content-Length", "")
        if not length.isascii() or not length.isdigit() or len(length) > 4 or not 1 <= int(length) <= 4096:
            handler.send(400)
            return True
        try:
            value = json.loads(handler.rfile.read(int(length)))
            if not isinstance(value, dict):
                raise ValueError("Expected object")
            if path.path == "/state-sample":
                tab = parse_qs(path.query).get("tab", [""])[0]
                key = (tab, str(value.get("stage")))
                if key not in STATES:
                    raise ValueError("Unexpected sample")
                with handler.server.ready_lock:
                    self.samples[key] = value
            else:
                with handler.server.ready_lock:
                    self.firefox_result = value
        except (ValueError, UnicodeError):
            handler.send(400)
        else:
            handler.send(204)
        return True


def launch_firefox(exe, geckodriver, profile, origin, token):
    from selenium import webdriver
    from selenium.webdriver.firefox.options import Options
    from selenium.webdriver.firefox.service import Service

    addon = profile / "matched-benchmark.xpi"
    manifest = {
        "manifest_version": 2,
        "name": "Local matched benchmark",
        "version": "1.0",
        "permissions": ["tabs", "http://127.0.0.1/*"],
        "background": {"scripts": ["match.js"]},
        "browser_specific_settings": {"gecko": {"id": "matched-benchmark@local.invalid"}},
    }
    code = (FIXTURES / "firefox.js").read_text(encoding="utf-8-sig")
    with ZipFile(addon, "w") as archive:
        archive.writestr("manifest.json", json.dumps(manifest))
        archive.writestr("match.js", f"const origin = {json.dumps(origin)};\n"
                        f"const token = {json.dumps(token)};\n{code}")

    options = Options()
    options.binary_location = str(exe)
    for arg in ("-no-remote", "-profile", str(profile)):
        options.add_argument(arg)
    driver = webdriver.Firefox(options=options, service=Service(str(geckodriver)))
    try:
        if Path(driver.capabilities["moz:profile"]).resolve() != profile:
            raise RuntimeError("Firefox did not use the isolated benchmark profile")
        driver.install_addon(str(addon), temporary=True)
        return driver
    except Exception:
        driver.quit()
        raise
