"""Draw the app icon, clients/windows/assets/freefall.ico: the orange drop.

The same drop as the app page (ui/index.html, symbol "drop", a 32 x 32 view
box), drawn on a transparent background. Run by hand after changing it, then
commit the .ico:

    python clients/windows/packaging/theme/make_icon.py

Needs Pillow. build.rs puts the .ico into Freefall.exe as its icon resource.
"""

from __future__ import annotations

import math
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
OUT = HERE.parents[1] / "assets" / "freefall.ico"
BIG = 1024  # drawn this large, then shrunk for each size
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]
STOPS = [(0.0, (0xFF, 0x89, 0x59)), (0.62, (0xFF, 0x60, 0x2C)), (1.0, (0xE0, 0x40, 0x0F))]


def quad(p0, c, p1, n=64):
    return [
        (
            (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * c[0] + t * t * p1[0],
            (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * c[1] + t * t * p1[1],
        )
        for t in (i / n for i in range(n + 1))
    ]


def drop_outline() -> list[tuple[float, float]]:
    """M1 1 Q16 4.5 22 6.5 A12.5 12.5 0 1 1 6.5 22 Q4.5 16 1 1 (y down)."""
    pts = quad((1, 1), (16, 4.5), (22, 6.5))
    cx = cy = 18.5  # the arc's centre: 12.5 from both ends, on the large-arc side
    a0 = math.atan2(6.5 - cy, 22 - cx)
    a1 = math.atan2(22 - cy, 6.5 - cx)
    if a1 < a0:
        a1 += 2 * math.pi  # clockwise on screen (sweep 1): increasing angle with y down
    pts += [(cx + 12.5 * math.cos(a), cy + 12.5 * math.sin(a)) for a in (a0 + (a1 - a0) * i / 128 for i in range(129))]
    pts += quad((6.5, 22), (4.5, 16), (1, 1))
    return pts


def gradient(size: int) -> Image.Image:
    """The page's linearGradient x1=22% x2=69% y1=0 y2=100% over the drop's box."""
    img = Image.new("RGB", (size, size))
    px = img.load()
    x1, y1, x2, y2 = 0.22, 0.0, 0.69, 1.0
    dx, dy = x2 - x1, y2 - y1
    d2 = dx * dx + dy * dy
    for y in range(size):
        for x in range(size):
            u, v = x / size, y / size
            t = max(0.0, min(1.0, ((u - x1) * dx + (v - y1) * dy) / d2))
            for (t0, c0), (t1, c1) in zip(STOPS, STOPS[1:]):
                if t <= t1:
                    f = (t - t0) / (t1 - t0)
                    px[x, y] = tuple(round(a + (b - a) * f) for a, b in zip(c0, c1))
                    break
    return img


def draw() -> Image.Image:
    # The drop spans about x, y in 1..31 of the 32 view box: keep that margin.
    scale = BIG / 32
    outline = [(x * scale, y * scale) for x, y in drop_outline()]
    mask = Image.new("L", (BIG, BIG), 0)
    ImageDraw.Draw(mask).polygon(outline, fill=255)
    small = gradient(128).resize((BIG, BIG), Image.BILINEAR)
    icon = Image.new("RGBA", (BIG, BIG), (0, 0, 0, 0))
    icon.paste(small, (0, 0), mask)
    # The shine: an ellipse at (14, 14), rx 6.7, ry 4, turned -45 degrees,
    # white from 85 % opacity at its top to 25 % at its bottom.
    shine = Image.new("L", (BIG, BIG), 0)
    pts = []
    for i in range(256):
        a = 2 * math.pi * i / 256
        ex, ey = 6.7 * math.cos(a), 4 * math.sin(a)
        r = math.radians(-45)
        pts.append(
            ((14 + ex * math.cos(r) - ey * math.sin(r)) * scale, (14 + ex * math.sin(r) + ey * math.cos(r)) * scale)
        )
    ImageDraw.Draw(shine).polygon(pts, fill=255)
    top = min(p[1] for p in pts)
    bottom = max(p[1] for p in pts)
    alpha = Image.new("L", (BIG, BIG), 0)
    ap = alpha.load()
    sp = shine.load()
    for y in range(int(top), min(BIG, int(bottom) + 1)):
        f = (y - top) / max(1.0, bottom - top)
        a = round(255 * (0.85 + (0.25 - 0.85) * f))
        for x in range(BIG):
            if sp[x, y]:
                ap[x, y] = a
    white = Image.new("RGBA", (BIG, BIG), (255, 255, 255, 0))
    white.putalpha(alpha)
    return Image.alpha_composite(icon, white)


def main() -> None:
    big = draw()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    big.save(OUT, format="ICO", sizes=[(s, s) for s in SIZES])
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
