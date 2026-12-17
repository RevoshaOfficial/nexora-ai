"""On-screen test of Freefall.exe on a CI runner's desktop.

Runs the debug build (the test hook exists only there) against the offline
demo brain: no keys, no network model, nothing from a real PC. It drives the
app through FREEFALL_APP_TEST_DIR (inject.jsonl in, host.jsonl and page.jsonl
out), checks what the host posted and what the window shows, and saves
screenshots of the app window into --shots.

Never run this on a PC someone is using: it starts and quits the app, presses
keys and clicks inside the app's own window.

    python clients/windows/tests/gui/onscreen.py --exe target/debug/Freefall.exe --shots shots
"""

from __future__ import annotations

import argparse
import ctypes
import json
import os
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes
from pathlib import Path

from PIL import ImageGrab

ROOT = Path(__file__).resolve().parents[4]
WINDOW_CLASS = "Freefall.App.Window"
CONSOLE_CLASSES = ("ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS")

user32 = ctypes.WinDLL("user32", use_last_error=True)
user32.FindWindowW.restype = wintypes.HWND
user32.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
user32.IsWindowVisible.argtypes = [wintypes.HWND]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.SetForegroundWindow.argtypes = [wintypes.HWND]
user32.GetForegroundWindow.restype = wintypes.HWND
user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
user32.EnumWindows.argtypes = [WNDENUMPROC, wintypes.LPARAM]
WM_CLOSE = 0x0010

failures: list[str] = []


def check(ok: bool, what: str) -> None:
    print(("ok   " if ok else "FAIL ") + what, flush=True)
    if not ok:
        failures.append(what)


class App:
    def __init__(self, exe: Path, shots: Path) -> None:
        self.exe = exe
        self.shots = shots
        self.home = Path(tempfile.mkdtemp(prefix="freefall-gui-"))
        self.test = self.home / "test"
        self.test.mkdir()
        env = dict(os.environ)
        env.update(
            {
                # A fresh profile: settings, logs and WebView2 data live here.
                "LOCALAPPDATA": str(self.home / "local"),
                "FREEFALL_BRAIN_PYTHON": sys.executable,
                "FREEFALL_BRAIN_PYTHONPATH": str(ROOT / "src"),
                "FREEFALL_APP_TEST_DIR": str(self.test),
                # Slow the offline demo so a task can be stopped half way.
                "FREEFALL_FAKE_CHUNK_MS": "700",
            }
        )
        for key in [k for k in env if k.endswith("_API_KEY")]:
            del env[key]
        self.env = env
        self.proc: subprocess.Popen[bytes] | None = None
        self.seen = 0

    def start(self) -> subprocess.Popen[bytes]:
        return subprocess.Popen([str(self.exe)], env=self.env, cwd=self.exe.parent)

    def inject(self, msg: dict) -> None:
        with open(self.test / "inject.jsonl", "a", encoding="utf-8") as f:
            f.write(json.dumps(msg) + "\n")

    def posted(self) -> list[dict]:
        path = self.test / "host.jsonl"
        if not path.exists():
            return []
        out = []
        for line in path.read_text(encoding="utf-8").splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                pass
        return out

    def page_sent(self) -> list[str]:
        path = self.test / "page.jsonl"
        if not path.exists():
            return []
        return [json.loads(x).get("type", "") for x in path.read_text("utf-8").splitlines() if x]

    def wait_for(self, pred, what: str, timeout: float = 60.0) -> dict | None:
        """The first message after the last match that satisfies pred."""
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            msgs = self.posted()
            for i in range(self.seen, len(msgs)):
                if pred(msgs[i]):
                    self.seen = i + 1
                    return msgs[i]
            time.sleep(0.2)
        check(False, f"{what} (no matching message in {timeout:.0f} s)")
        return None

    def state(self) -> dict:
        states = [m for m in self.posted() if m.get("type") == "state"]
        return states[-1] if states else {}

    def shot(self, name: str) -> None:
        hwnd = window()
        if not hwnd:
            return
        r = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(r))
        img = ImageGrab.grab(bbox=(r.left, r.top, r.right, r.bottom), all_screens=True)
        img.save(self.shots / f"{name}.png")
        colours = img.convert("RGB").getcolors(maxcolors=1 << 20) or []
        print(f"     shot {name}.png {img.size[0]}x{img.size[1]}, {len(colours)} colours", flush=True)

    def full_shot(self, name: str) -> None:
        ImageGrab.grab(all_screens=True).save(self.shots / f"{name}.png")


def window() -> int:
    return user32.FindWindowW(WINDOW_CLASS, None) or 0


def visible(hwnd: int) -> bool:
    return bool(hwnd) and bool(user32.IsWindowVisible(hwnd))


def wait(pred, timeout: float) -> bool:
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if pred():
            return True
        time.sleep(0.2)
    return False


def consoles() -> set[int]:
    found: set[int] = set()

    def each(hwnd, _):
        buf = ctypes.create_unicode_buffer(256)
        user32.GetClassNameW(hwnd, buf, 256)
        if buf.value in CONSOLE_CLASSES and user32.IsWindowVisible(hwnd):
            found.add(int(hwnd))
        return True

    user32.EnumWindows(WNDENUMPROC(each), 0)
    return found


def brains_left() -> list[str]:
    """Command lines of python processes still serving a brain."""
    out = subprocess.run(
        [
            "powershell",
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_Process -Filter \"Name like 'python%'\" | ForEach-Object { $_.CommandLine }",
        ],
        capture_output=True,
        text=True,
        timeout=60,
    ).stdout
    return [x for x in out.splitlines() if "freefall.cli" in x and " serve" in x]


def colours_of(app: App) -> int:
    hwnd = window()
    r = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(r))
    img = ImageGrab.grab(bbox=(r.left, r.top, r.right, r.bottom), all_screens=True)
    return len(img.convert("RGB").getcolors(maxcolors=1 << 20) or [])


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", type=Path, required=True)
    ap.add_argument("--shots", type=Path, required=True)
    a = ap.parse_args()
    a.shots.mkdir(parents=True, exist_ok=True)
    ctypes.windll.user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))

    app = App(a.exe.resolve(), a.shots)
    before = consoles()
    app.proc = app.start()
    try:
        return run(app, before)
    finally:
        if app.proc.poll() is None:
            app.proc.kill()
        log = app.home / "local" / "Freefall" / "logs" / "brain.log"
        if log.exists():
            print("---- brain.log (last 40 lines)")
            print("\n".join(log.read_text("utf-8", "replace").splitlines()[-40:]))


def run(app: App, before: set[int]) -> int:
    # 1. The window comes up, with no console window anywhere.
    check(wait(lambda: visible(window()), 30), "the Freefall window is shown")
    first = app.wait_for(lambda m: m.get("type") == "state", "the host sends state", 60)
    check(wait(lambda: "ready" in app.page_sent(), 30), "the page loaded and sent ready")
    time.sleep(1.5)
    app.shot("01-first-state")
    check(not (consoles() - before), "no console window opened")
    if first is not None:
        print(f"     first state: brain={first.get('brain')} needsSetup={first.get('needsSetup')}")

    # 2. No keys on the runner: the setup screen.
    st = (
        app.wait_for(
            lambda m: m.get("type") == "state" and m.get("needsSetup") is True,
            "no keys: the setup screen is asked for",
            90,
        )
        or app.state()
    )
    time.sleep(1.0)
    app.shot("02-setup")
    check(colours_of(app) > 40, "the setup screen is drawn (not a blank window)")
    check(st.get("brain") == "ready", "setup screen comes with brain=ready")

    # 3. Offline demo: the hidden brain starts and answers.
    app.inject({"type": "useDemo"})
    st = app.wait_for(
        lambda m: (
            m.get("type") == "state"
            and m.get("brain") == "ready"
            and m.get("needsSetup") is False
            and m.get("provider") == "Offline demo"
        ),
        "useDemo: brain ready with the Offline demo",
        120,
    )
    time.sleep(1.5)
    app.shot("03-ready-demo")
    check(not (consoles() - before), "still no console window after the brain started")
    log = app.home / "local" / "Freefall" / "logs" / "brain.log"
    check(log.exists(), "the brain logs to %LOCALAPPDATA%\\Freefall\\logs\\brain.log")
    if log.exists():
        text = log.read_text("utf-8", "replace")
        check("uses None" not in text, "the brain log names its key source (no 'uses None')")

    # 4. A typed dry-run task runs to the end.
    app.inject({"type": "run", "text": "say hello in the demo", "mode": "dry-run"})
    started = app.wait_for(lambda m: m.get("type") == "taskStarted", "taskStarted", 30)
    tid = started.get("id") if started else None
    app.wait_for(lambda m: m.get("type") == "step" and m.get("id") == tid, "a step row", 60)
    time.sleep(1.0)
    app.shot("04-task-running")
    ended = app.wait_for(lambda m: m.get("type") == "taskEnded" and m.get("id") == tid, "taskEnded", 120)
    check(bool(ended) and ended.get("outcome") == "done", f"the dry run ends done ({ended})")
    steps = [m for m in app.posted() if m.get("type") == "step" and m.get("id") == tid]
    check(len(steps) >= 2, f"the task reported its steps ({len(steps)} step messages)")
    statuses = {m.get("status") for m in steps}
    check("done" in statuses, f"steps reach done ({sorted(statuses)})")
    time.sleep(1.0)
    app.shot("05-task-done")

    # 5. Stop half way: the same as Esc twice.
    app.inject({"type": "run", "text": "a longer demo to stop", "mode": "dry-run"})
    started = app.wait_for(lambda m: m.get("type") == "taskStarted", "second taskStarted", 30)
    tid = started.get("id") if started else None
    app.wait_for(lambda m: m.get("type") == "step" and m.get("id") == tid, "a step row", 60)
    app.inject({"type": "stop"})
    ended = app.wait_for(lambda m: m.get("type") == "taskEnded" and m.get("id") == tid, "stopped taskEnded", 60)
    check(bool(ended) and ended.get("outcome") == "stopped", f"Stop ends the task stopped ({ended})")
    time.sleep(1.0)
    app.shot("06-task-stopped")

    # 6. Drive is refused before consent, Background needs a window.
    app.inject({"type": "run", "text": "drive something", "mode": "drive"})
    n = app.wait_for(lambda m: m.get("type") in ("notice", "taskStarted"), "drive answer", 20)
    check(bool(n) and n.get("type") == "notice", f"Drive without consent is refused ({n})")

    # 7. Closing hides to the tray; the process stays.
    user32.PostMessageW(window(), WM_CLOSE, 0, 0)
    check(wait(lambda: not visible(window()), 10), "closing the window hides it")
    time.sleep(1.0)
    check(app.proc.poll() is None, "the app keeps running in the tray")
    app.full_shot("07-hidden-desktop")

    # 8. A second launch shows the first and exits.
    second = app.start()
    try:
        code = second.wait(30)
    except subprocess.TimeoutExpired:
        second.kill()
        code = None
    check(code == 0, f"a second launch exits at once ({code})")
    check(wait(lambda: visible(window()), 10), "a second launch shows the first window")
    app.wait_for(lambda m: m.get("type") == "focus" and "reason" not in m, "plain focus", 10)
    time.sleep(1.0)
    app.shot("08-shown-again")

    # 9. Quit: the app and its brain end.
    app.inject({"type": "quit"})
    try:
        code = app.proc.wait(30)
    except subprocess.TimeoutExpired:
        code = None
    check(code is not None, f"quit ends the app ({code})")
    check(wait(lambda: not brains_left(), 15), "no brain process is left after quit")
    check(not window(), "no Freefall window is left")

    print(f"\n{len(failures)} failure(s)")
    for f in failures:
        print("  - " + f)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
