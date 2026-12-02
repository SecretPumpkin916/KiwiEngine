#!/usr/bin/env python3
"""Generate the Kiwi app icon as an iconset, using only the standard library.

A real bundle needs a real icon; drawing it here means the repo does not carry
a binary blob nobody can regenerate. `iconutil` (ships with macOS) turns this
iconset into Kiwi.icns.
"""

import os
import struct
import sys
import zlib

GREEN = (23, 163, 74)
WHITE = (245, 250, 246)


def rounded(x, y, n, r):
    cx = min(max(x, r), n - r)
    cy = min(max(y, r), n - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def near_line(x, y, ax, ay, bx, by, half):
    dx, dy = bx - ax, by - ay
    t = ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)
    t = max(0.0, min(1.0, t))
    px, py = ax + t * dx, ay + t * dy
    return (x - px) ** 2 + (y - py) ** 2 <= half * half


def pixels(n):
    r = n * 0.24
    rows = []
    for y in range(n):
        row = bytearray()
        for x in range(n):
            if not rounded(x + 0.5, y + 0.5, n, r):
                row.extend((0, 0, 0, 0))
                continue
            c = GREEN
            # A K: one stem and two diagonals.
            if (
                (n * 0.28 <= x <= n * 0.38 and n * 0.24 <= y <= n * 0.76)
                or near_line(x, y, n * 0.66, n * 0.26, n * 0.40, n * 0.52, n * 0.05)
                or near_line(x, y, n * 0.42, n * 0.50, n * 0.72, n * 0.76, n * 0.05)
            ):
                c = WHITE
            row.extend((*c, 255))
        rows.append(bytes(row))
    return rows


def chunk(kind, data):
    return (
        struct.pack(">I", len(data))
        + kind
        + data
        + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)
    )


def write_png(path, n):
    raw = b"".join(b"\0" + row for row in pixels(n))
    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as f:
        f.write(png)


def main(out):
    os.makedirs(out, exist_ok=True)
    for n, suffix in [
        (16, ""),
        (32, "@2x"),
        (32, ""),
        (64, "@2x"),
        (128, ""),
        (256, "@2x"),
        (256, ""),
        (512, "@2x"),
        (512, ""),
    ]:
        write_png(os.path.join(out, f"icon_{n}x{n}{suffix}.png"), n)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "Kiwi.iconset")
