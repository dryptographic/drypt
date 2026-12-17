#!/usr/bin/env python3
"""Generates drypt's app icon: desktop/icons/icon.png plus Drypt.icns.

The source is the pink brand tile, assets/icons/drypt-logo.png: the official
two-tone droplet on its #F494BE field, shipped as-is and full-bleed. sips does
the resize, so no ImageMagick is required. Run from anywhere:
python3 desktop/icons/generate-icon.py
"""
import os
import struct
import subprocess

SIZE = 1024
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
SOURCE = os.path.join(ROOT, "assets", "icons", "drypt-logo.png")

ICNS_TYPES = [(b"icp4", 16), (b"icp5", 32), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)]


def write_png(source, out_path):
    subprocess.run(
        ["sips", "-z", str(SIZE), str(SIZE), source, "--out", out_path],
        check=True,
        capture_output=True,
    )


def write_icns(png_path, directory):
    """Builds the ICNS container directly; iconutil is unreliable under sandboxes."""
    entries = []
    for tag, size in ICNS_TYPES:
        resized = os.path.join(directory, f"icon-{size}.png")
        subprocess.run(
            ["sips", "-z", str(size), str(size), png_path, "--out", resized],
            check=True,
            capture_output=True,
        )
        with open(resized, "rb") as handle:
            data = handle.read()
        os.remove(resized)
        entries.append(tag + struct.pack(">I", len(data) + 8) + data)
    body = b"".join(entries)
    with open(os.path.join(directory, "Drypt.icns"), "wb") as handle:
        handle.write(b"icns" + struct.pack(">I", len(body) + 8) + body)


if __name__ == "__main__":
    here = os.path.dirname(os.path.abspath(__file__))
    png = os.path.join(here, "icon.png")
    write_png(SOURCE, png)
    write_icns(png, here)
    print("wrote", png, "and Drypt.icns")
