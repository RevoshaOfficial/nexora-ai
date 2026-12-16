"""Linux display enumeration: KDE Plasma (`kscreen-doctor -j`), X11 (`xrandr`), fallback."""

from __future__ import annotations

import json
import re
import subprocess

from ..types import DisplayGeometry

_XRANDR_RE = re.compile(r"\bconnected\s+(primary\s+)?(\d+)x(\d+)\+(-?\d+)\+(-?\d+)")


def _list_displays_kscreen() -> list[DisplayGeometry]:
    try:
        proc = subprocess.run(
            ["kscreen-doctor", "-j"],
            capture_output=True,
            text=True,
            timeout=2.0,
            check=False,
        )
        if proc.returncode != 0 or not proc.stdout.strip():
            return []
        data = json.loads(proc.stdout)
    except Exception:
        return []
    out: list[DisplayGeometry] = []
    for idx, o in enumerate(data.get("outputs", []), start=1):
        if not o.get("enabled"):
            continue
        size = o.get("size") or {}
        pos = o.get("pos") or {}
        scale = float(o.get("scale") or 1.0)
        if scale <= 0:
            scale = 1.0
        px_w = float(size.get("width") or 0)
        px_h = float(size.get("height") or 0)
        if px_w <= 0 or px_h <= 0:
            continue
        out.append(
            DisplayGeometry(
                display_id=int(o.get("id") or idx),
                x=float(pos.get("x") or 0),
                y=float(pos.get("y") or 0),
                width_pt=px_w / scale,
                height_pt=px_h / scale,
                scale=scale,
                is_main=bool(o.get("primary") or o.get("priority") == 1),
            )
        )
    if out and not any(d.is_main for d in out):
        first = out[0]
        out[0] = DisplayGeometry(
            display_id=first.display_id,
            x=first.x,
            y=first.y,
            width_pt=first.width_pt,
            height_pt=first.height_pt,
            scale=first.scale,
            is_main=True,
        )
    out.sort(key=lambda d: (not d.is_main, d.x, d.y))
    return out


def _list_displays_xrandr() -> list[DisplayGeometry]:
    try:
        proc = subprocess.run(
            ["xrandr", "--query"],
            capture_output=True,
            text=True,
            timeout=2.0,
            check=False,
        )
        if proc.returncode != 0:
            return []
    except Exception:
        return []
    out: list[DisplayGeometry] = []
    for idx, line in enumerate(proc.stdout.splitlines(), start=1):
        m = _XRANDR_RE.search(line)
        if not m:
            continue
        primary, w, h, x, y = m.groups()
        out.append(
            DisplayGeometry(
                display_id=idx,
                x=float(x),
                y=float(y),
                width_pt=float(w),
                height_pt=float(h),
                scale=1.0,
                is_main=bool(primary),
            )
        )
    if out and not any(d.is_main for d in out):
        first = out[0]
        out[0] = DisplayGeometry(
            display_id=first.display_id,
            x=first.x,
            y=first.y,
            width_pt=first.width_pt,
            height_pt=first.height_pt,
            scale=first.scale,
            is_main=True,
        )
    out.sort(key=lambda d: (not d.is_main, d.x, d.y))
    return out


def list_displays() -> list[DisplayGeometry]:
    return _list_displays_kscreen() or _list_displays_xrandr()


def cursor_position() -> tuple[float, float]:
    return (0.0, 0.0)
