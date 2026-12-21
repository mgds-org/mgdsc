#!/usr/bin/env python3
"""Animate the Braille logo in a terminal. Press Ctrl+C to stop."""

import argparse
import math
from pathlib import Path
import sys
import time

# Unicode Braille dots are numbered by column, not in reading order.
DOTS = ((0, 0, 0), (0, 1, 1), (0, 2, 2), (1, 0, 3),
        (1, 1, 4), (1, 2, 5), (0, 3, 6), (1, 3, 7))


def read_logo(path):
    lines = path.read_text(encoding="utf-8").splitlines()
    points = set()
    for y, line in enumerate(lines):
        for x, char in enumerate(line):
            value = ord(char) - 0x2800
            if 0 <= value <= 0xff:
                for dx, dy, bit in DOTS:
                    if value & (1 << bit):
                        points.add((x * 2 + dx, y * 4 + dy))
            elif not char.isspace():
                raise ValueError(f"Unsupported character {char!r} in {path}")
    if not points:
        raise ValueError(f"No Braille dots found in {path}")
    return points


def frame(points, angle, width, height, center):
    cosine, sine = math.cos(angle), math.sin(angle)
    cells = {}
    # Project the logo as a flat plane turning around its vertical axis.
    # Inverse mapping fills the projected dots without leaving sampling gaps.
    source_x, source_y = center
    distance = width * 2
    for y in range(height):
        for x in range(width):
            dx, dy = x - (width - 1) / 2, y - (height - 1) / 2
            denominator = cosine + dx * sine / distance
            if abs(denominator) < 1e-9:
                continue
            plane_x = dx / denominator
            scale = 1 - plane_x * sine / distance
            if scale <= 0:
                continue
            sx = round(plane_x + source_x)
            sy = round(dy * scale + source_y)
            if (sx, sy) in points:
                cell = (x // 2, y // 4)
                bit = next(bit for px, py, bit in DOTS if px == x % 2 and py == y % 4)
                cells[cell] = cells.get(cell, 0) | (1 << bit)
    # Extrude the silhouette behind the front face to give it visible depth.
    bits = {(px, py): bit for px, py, bit in DOTS}
    thickness = 8
    for z in range(1, thickness + 1):
        for px, py in points:
            plane_x, plane_y = px - source_x, py - source_y
            depth = -plane_x * sine + z * cosine
            scale = 1 - depth / distance
            if scale <= 0:
                continue
            x = round((plane_x * cosine + z * sine) / scale + (width - 1) / 2)
            y = round(plane_y / scale + (height - 1) / 2)
            if 0 <= x < width and 0 <= y < height:
                cell = (x // 2, y // 4)
                cells[cell] = cells.get(cell, 0) | (1 << bits[x % 2, y % 4])
    return "\n".join(
        "".join(chr(0x2800 + cells.get((x, y), 0)) for x in range(width // 2)).rstrip("⠀")
        for y in range(height // 4)
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--mini", action="store_true", help="animate logo_mini.txt")
    parser.add_argument("--speed", type=float, default=0.25,
                        help="revolutions per second (default: 0.25; negative reverses direction)")
    parser.add_argument("--fps", type=float, default=15, help="frames per second (default: 15)")
    args = parser.parse_args()
    if not math.isfinite(args.fps) or args.fps <= 0 or not math.isfinite(args.speed):
        parser.error("fps must be positive and speed and fps must be finite")
    if not sys.stdout.isatty():
        parser.error("animation requires a terminal")

    points = read_logo(Path(__file__).with_name("logo_mini.txt" if args.mini else "logo.txt"))
    min_x, max_x = min(x for x, _ in points), max(x for x, _ in points)
    min_y, max_y = min(y for _, y in points), max(y for _, y in points)
    center = ((min_x + max_x) / 2, (min_y + max_y) / 2)
    diameter = math.ceil(math.hypot(max_x - min_x + 1, max_y - min_y + 1)) + 4
    width = math.ceil(diameter / 2) * 2
    height = math.ceil(diameter / 4) * 4
    start = time.monotonic()
    try:
        sys.stdout.write("\x1b[?1049h\x1b[?25l")
        while True:
            now = time.monotonic()
            picture = frame(points, (now - start) * args.speed * 2 * math.pi, width, height, center)
            sys.stdout.write("\x1b[H\x1b[2J" + picture + "\nCtrl+C — exit")
            sys.stdout.flush()
            time.sleep(max(0, 1 / args.fps - (time.monotonic() - now)))
    except KeyboardInterrupt:
        pass
    finally:
        sys.stdout.write("\x1b[?25h\x1b[?1049l")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
