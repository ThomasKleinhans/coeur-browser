"""Tell whether the engine or a dependency needs a security update.

Standard library only. Reads the public CEF, Chrome and OSV services, sends the
names and versions of the dependencies to OSV, and changes nothing. Exit code 1
means that something needs attention.
"""
import json
import re
import tomllib
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CEF = "https://cef-builds.spotifycdn.com/index.json"
CHROME = (
    "https://versionhistory.googleapis.com/v1/chrome/platforms/win64/channels/{}/versions/all/releases"
    "?filter=endtime=none&order_by=version%20desc"
)
OSV = "https://api.osv.dev/v1/querybatch"


def fetch(url, body=None):
    data = json.dumps(body).encode() if body else None
    request = urllib.request.Request(url, data, {"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=60) as reply:
        return json.load(reply)


def parts(version):
    return tuple(int(part) for part in version.split("."))


def chrome(channel):
    """Newest version given to most users of a channel."""
    releases = fetch(CHROME.format(channel))["releases"]
    return max(
        (r["version"] for r in releases if r.get("fraction", 0) >= 0.5), key=parts, default=None
    )


def main():
    script = (ROOT / "build.ps1").read_text(encoding="utf-8")
    ours = re.search(r"chromium-([\d.]+)_windows64", script)[1]
    attention = []
    print("Coeur uses Chromium", ours)
    for channel in ("stable", "extended"):
        version = chrome(channel)
        print(f"Chrome {channel} is {version}")
        if channel == "stable" and version and parts(version) > parts(ours):
            attention.append(f"Chrome {version} is newer: its security fixes are missing here")
    builds = sorted(
        {
            build["cef_version"]
            for build in fetch(CEF)["windows64"]["versions"]
            if build["channel"] == "stable" and "chromium-" in build["cef_version"]
        },
        key=lambda name: parts(name.rsplit("chromium-", 1)[1]),
        reverse=True,
    )
    newest = builds[0]
    print("Newest stable CEF build:", newest)
    if parts(newest.rsplit("chromium-", 1)[1]) > parts(ours):
        attention.append(f"CEF {newest} is available: update the engine")

    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    crates = [crate for crate in lock["package"] if "source" in crate]
    queries = [
        {"package": {"ecosystem": "crates.io", "name": c["name"]}, "version": c["version"]}
        for c in crates
    ]
    results = fetch(OSV, {"queries": queries})["results"]
    print(len(crates), "crates checked with OSV")
    for crate, result in zip(crates, results, strict=True):
        for found in result.get("vulns", []):
            attention.append(f"{crate['name']} {crate['version']}: https://osv.dev/{found['id']}")

    for line in attention:
        print("ATTENTION", line)
    raise SystemExit(bool(attention))


if __name__ == "__main__":
    main()
