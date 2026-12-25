#!/usr/bin/env python3
"""Draw m2native's app icon (a gold crown on a dark blue tile, drawn here, no
game art) as a 1024x1024 PNG. The release workflow scales it with `sips` into
an .iconset and turns that into m2native.icns with `iconutil`.

Usage: make_icon.py OUT.png [SIZE]
Plain Python 3 (zlib and struct), no imaging library needed.
"""

import struct
import sys
import zlib


def png(path, w, h, rgba):
    def chunk(kind, data):
        c = kind + data
        return struct.pack(">I", len(data)) + c + struct.pack(">I", zlib.crc32(c) & 0xFFFFFFFF)

    raw = b"".join(b"\0" + bytes(rgba[y * w * 4:(y + 1) * w * 4]) for y in range(h))
    data = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
    data += chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    with open(path, "wb") as f:
        f.write(data)


def inside_poly(x, y, pts):
    hit = False
    j = len(pts) - 1
    for i in range(len(pts)):
        xi, yi = pts[i]
        xj, yj = pts[j]
        if (yi > y) != (yj > y) and x < (xj - xi) * (y - yi) / (yj - yi) + xi:
            hit = not hit
        j = i
    return hit


def inside_rounded(x, y, x0, y0, x1, y1, r):
    if not (x0 <= x <= x1 and y0 <= y <= y1):
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


CROWN = [(0.25, 0.64), (0.25, 0.37), (0.37, 0.52), (0.5, 0.29), (0.63, 0.52), (0.75, 0.37), (0.75, 0.64)]
TIPS = [(0.25, 0.35), (0.5, 0.27), (0.75, 0.35)]


def colour(x, y):
    """The colour at (x, y) in 0..1, or None outside the tile."""
    if not inside_rounded(x, y, 0.06, 0.06, 0.94, 0.94, 0.19):
        return None
    t = (y - 0.06) / 0.88
    c = (int(46 - 30 * t), int(70 - 44 * t), int(128 - 70 * t))
    gold = (236, 184, 64)
    light = (252, 222, 128)
    if (x - 0.5) ** 2 + (y - 0.69) ** 2 <= 0.032 ** 2:
        return (190, 30, 40)
    if 0.25 <= x <= 0.75 and 0.64 <= y <= 0.74:
        return gold
    if inside_poly(x, y, CROWN):
        # A little shading to the right.
        return gold if x < 0.5 else (222, 168, 52)
    for (tx, ty) in TIPS:
        if (x - tx) ** 2 + (y - ty) ** 2 <= 0.038 ** 2:
            return light
    return c


def main():
    out = sys.argv[1]
    n = int(sys.argv[2]) if len(sys.argv) > 2 else 1024
    rgba = bytearray(n * n * 4)
    # 2 x 2 samples a pixel smooth the edges.
    offs = (0.25, 0.75)
    for py in range(n):
        for px in range(n):
            acc = [0, 0, 0, 0]
            for oy in offs:
                for ox in offs:
                    c = colour((px + ox) / n, (py + oy) / n)
                    if c is not None:
                        acc[0] += c[0]
                        acc[1] += c[1]
                        acc[2] += c[2]
                        acc[3] += 1
            i = (py * n + px) * 4
            if acc[3]:
                rgba[i] = acc[0] // acc[3]
                rgba[i + 1] = acc[1] // acc[3]
                rgba[i + 2] = acc[2] // acc[3]
                rgba[i + 3] = acc[3] * 255 // 4
    png(out, n, n, rgba)


if __name__ == "__main__":
    main()
