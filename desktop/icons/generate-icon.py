#!/usr/bin/env python3
"""Generates drypt's app icon: desktop/icons/icon.png plus Drypt.icns.

The mark is the official two-tone droplet,
assets/icons/drypt_transparent_background_icon.svg, centered on a deep-ink
tile. Requires ImageMagick for the composite. Run from anywhere:
python3 desktop/icons/generate-icon.py
"""
import os
import shutil
import struct
import subprocess
import zlib

SIZE = 1024
SS = 2  # supersample factor
W = SIZE * SS

INK_TOP = (0x10, 0x14, 0x22)
INK_BOTTOM = (0x05, 0x07, 0x0C)
ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
MARK = os.path.join(ROOT, "assets", "icons", "drypt_transparent_background_icon.svg")
# The mark is tall and narrow; this is its longest edge on the tile.
MARK_EDGE = 620


def lerp(a, b, t):
    return tuple(round(x + (y - x) * t) for x, y in zip(a, b))


def rounded_rect(x, y, half, radius):
    dx = abs(x) - (half - radius)
    dy = abs(y) - (half - radius)
    if dx <= 0 and dy <= 0:
        return True
    dx = max(dx, 0)
    dy = max(dy, 0)
    return dx * dx + dy * dy <= radius * radius


def tile(x, y):
    """Ink tile with a soft vertical gradient; None outside the rounded square."""
    cx = cy = W / 2
    half = W / 2 - 24 * SS
    if not rounded_rect(x - cx, y - cy, half, 200 * SS):
        return None
    return (*lerp(INK_TOP, INK_BOTTOM, y / W), 255)


def render_tile():
    rows = []
    for y in range(W):
        row = [tile(x + 0.5, y + 0.5) for x in range(W)]
        rows.append(row)
    out = []
    for y in range(SIZE):
        line = []
        for x in range(SIZE):
            acc = [0, 0, 0, 0]
            for sy in range(SS):
                for sx in range(SS):
                    px = rows[y * SS + sy][x * SS + sx]
                    if px:
                        for i in range(4):
                            acc[i] += px[i]
            n = SS * SS
            line.append(tuple(round(v / n) for v in acc))
        out.append(line)
    return out


def write_png(pixels, path):
    raw = b"".join(
        b"\x00" + b"".join(struct.pack("4B", *px) for px in row) for row in pixels
    )

    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as handle:
        handle.write(png)


def composite(tile_path, out_path, workdir):
    if not shutil.which("magick"):
        raise SystemExit("ImageMagick (magick) is required to composite the brand mark")
    mark_png = os.path.join(workdir, "mark.png")
    subprocess.run(
        [
            "magick",
            "-background", "none",
            MARK,
            "-trim", "+repage",
            "-resize", f"{MARK_EDGE}x{MARK_EDGE}",
            mark_png,
        ],
        check=True,
    )
    subprocess.run(
        [
            "magick",
            tile_path,
            mark_png,
            "-gravity", "center",
            "-composite",
            out_path,
        ],
        check=True,
    )
    os.remove(mark_png)


ICNS_TYPES = [(b"icp4", 16), (b"icp5", 32), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512), (b"ic10", 1024)]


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
    tile_path = os.path.join(here, "tile.png")
    write_png(render_tile(), tile_path)
    png = os.path.join(here, "icon.png")
    composite(tile_path, png, here)
    os.remove(tile_path)
    write_icns(png, here)
    print("wrote", png, "and Drypt.icns")
