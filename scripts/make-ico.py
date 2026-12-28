#!/usr/bin/env python3
"""Renders assets/icon.svg into assets/icon.ico (16..256) and
assets/icon-window.png. Runs on macOS (uses sips). Only needed after editing the
SVG: both files are kept in assets.
"""
import pathlib
import struct
import subprocess
import tempfile

ASSETS = pathlib.Path(__file__).resolve().parent.parent / "assets"
SIZES = (16, 20, 24, 32, 40, 48, 64, 128, 256)

# The margin around the macOS icon makes a Windows icon look small: crop to it.
svg = (ASSETS / "icon.svg").read_text(encoding="utf-8")
cropped = svg.replace('width="1024" height="1024" viewBox="0 0 1024 1024"',
                      'width="1024" height="1024" viewBox="84 84 856 856"')
assert cropped != svg, "the <svg> element of icon.svg has changed"

with tempfile.TemporaryDirectory() as folder:
    work = pathlib.Path(folder)
    (work / "icon.svg").write_text(cropped, encoding="utf-8")

    def sips(*args):
        subprocess.run(["sips", *map(str, args)], check=True, capture_output=True)

    sips("-s", "format", "png", work / "icon.svg", "--out", work / "master.png")
    images = []
    for size in SIZES:
        out = work / f"{size}.png"
        sips("-z", size, size, work / "master.png", "--out", out)
        images.append(out.read_bytes())

# An ICO is a directory followed by the pictures; Windows 10 reads PNG ones.
header = struct.pack("<HHH", 0, 1, len(SIZES))
offset = len(header) + 16 * len(SIZES)
entries = b""
for size, data in zip(SIZES, images):
    side = size % 256  # 0 stands for 256
    entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(data), offset)
    offset += len(data)
(ASSETS / "icon.ico").write_bytes(header + entries + b"".join(images))
(ASSETS / "icon-window.png").write_bytes(images[-1])
print("wrote assets/icon.ico and assets/icon-window.png")
