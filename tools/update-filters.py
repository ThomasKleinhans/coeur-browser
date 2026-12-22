"""Refresh the bundled EasyList and EasyPrivacy files before a release.

Standard library only. The browser itself never downloads lists.
"""
import re
import urllib.request
from pathlib import Path

FOLDER = Path(__file__).resolve().parent.parent / "assets" / "filters"
TITLES = {"easylist": "EasyList", "easyprivacy": "EasyPrivacy"}

for name, title in TITLES.items():
    with urllib.request.urlopen(f"https://easylist.to/easylist/{name}.txt", timeout=60) as reply:
        text = reply.read(20_000_000).decode("utf-8")
    lines = text.count("\n")
    if f"! Title: {title}\n" not in text[:2000] or lines < 20_000:
        raise SystemExit(f"Unexpected content for {title}. Nothing more was changed.")
    (FOLDER / f"{name}.txt").write_text(text, encoding="utf-8", newline="\n")
    version = re.search(r"^! Version: (\S+)", text, re.M)
    print(title, version[1] if version else "without a version", f"{lines} lines")
