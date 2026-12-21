"""Rasterize the shell icons into a 96px alpha atlas without runtime dependencies."""

from pathlib import Path
import re
import subprocess
import sys
import tempfile

from PIL import Image

root = Path(__file__).resolve().parents[1]
assets = root / "assets/shell"
icons = sorted(assets.glob("*.svg"))
side, columns = 96, 8
rows = (len(icons) + columns - 1) // columns

with tempfile.TemporaryDirectory(prefix="coeur-browser-icons-") as directory:
    work = Path(directory)
    source = work / "atlas.html"
    capture = work / "atlas.png"
    nodes = []
    for index, icon in enumerate(icons):
        svg = icon.read_text(encoding="utf-8")
        svg = re.sub(r'(width|height)="24"', rf'\1="{side}"', svg)
        x, y = index % columns * side, index // columns * side
        nodes.append(f'<div style="position:absolute;left:{x}px;top:{y}px">{svg}</div>')
    source.write_text("<!doctype html><meta charset=utf-8><body style='margin:0;color:white'>"
                      + "".join(nodes), encoding="utf-8")
    subprocess.run([
        sys.argv[1], "--headless", "--no-first-run",
        f"--user-data-dir={work / 'profile'}", f"--screenshot={capture}",
        "--default-background-color=00000000", "--hide-scrollbars",
        "--force-device-scale-factor=1", f"--window-size={columns * side},{max(rows * side, 180)}",
        source.as_uri(),
    ], check=True, timeout=30)
    alpha = Image.open(capture).convert("RGBA").getchannel("A")
    atlas = bytearray()
    for index, icon in enumerate(icons):
        x, y = index % columns * side, index // columns * side
        cell = alpha.crop((x, y, x + side, y + side))
        low, high = cell.getextrema()
        if low != 0 or high != 255:
            raise RuntimeError(f"Unexpected alpha range for {icon.name}")
        atlas.extend(cell.tobytes())
    (assets / "masks.bin").write_bytes(atlas)
