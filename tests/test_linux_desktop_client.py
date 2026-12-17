"""Unit tests for the Linux PyQt6 desktop client helpers (headless-safe)."""

from __future__ import annotations

import struct
import sys
from pathlib import Path

LINUX_DESKTOP_DIR = Path(__file__).resolve().parent.parent / "clients" / "linux" / "desktop"
if str(LINUX_DESKTOP_DIR) not in sys.path:
    sys.path.insert(0, str(LINUX_DESKTOP_DIR))


def test_map_key_combo_aliases() -> None:
    from freefall_app.x11_native import _map_key_combo

    assert _map_key_combo("win") == "Super_L"
    assert _map_key_combo("ctrl+shift+t") == "Control_L+Shift_L+t"
    assert _map_key_combo("enter") == "Return"
    assert _map_key_combo("esc") == "Escape"


def test_binary_frame_header_layout() -> None:
    hdr = struct.Struct(">BdI")
    assert hdr.size == 13
    kind, ts, seq = hdr.unpack(hdr.pack(1, 12.5, 42))
    assert (kind, ts, seq) == (1, 12.5, 42)
