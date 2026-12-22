"""Rasterize the logo shown in Settings. Give the path of a Chromium browser."""

from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image

brand = Path(__file__).resolve().parents[1] / "assets/brand"
# Size in the window, and the part of the drawing without its margins.
width, height, crop = 163, 36, "30 74 1667 368"

with tempfile.TemporaryDirectory(prefix="coeur-browser-logo-") as directory:
    work = Path(directory)
    for theme in "light", "dark":
        svg = (brand / f"coeur-logo-on-{theme}.svg").read_text(encoding="utf-8")
        svg = svg.replace('viewBox="0 0 1700 512"',
                          f'viewBox="{crop}" style="display:block;width:{width}px;height:{height}px"')
        page = work / "logo.html"
        page.write_text(f"<!doctype html><meta charset=utf-8><body style='margin:0'>{svg}", encoding="utf-8")
        for scale in 1, 2:
            target = brand / f"settings-{theme}-{scale}x.png"
            subprocess.run([
                sys.argv[1], "--headless", "--no-first-run",
                f"--user-data-dir={work / 'profile'}", f"--screenshot={work / 'page.png'}",
                "--default-background-color=00000000", "--hide-scrollbars",
                f"--force-device-scale-factor={scale}", "--window-size=600,300", page.as_uri(),
            ], check=True, timeout=30)
            image = Image.open(work / "page.png").convert("RGBA").crop((0, 0, width * scale, height * scale))
            image.save(target, optimize=True)
