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
user32.IsWindow.argtypes = [wintypes.HWND]
user32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
user32.SetForegroundWindow.argtypes = [wintypes.HWND]
user32.GetForegroundWindow.restype = wintypes.HWND
user32.GetClassNameW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
user32.EnumWindows.argtypes = [WNDENUMPROC, wintypes.LPARAM]
WM_CLOSE = 0x0010
OVERLAY_CLASS = "Freefall.App.Overlay"
WDA_EXCLUDEFROMCAPTURE = 0x11
WS_EX_TOPMOST, WS_EX_TOOLWINDOW, WS_EX_NOACTIVATE = 0x8, 0x80, 0x08000000
VK_CONTROL, VK_SPACE, VK_ESCAPE, VK_A, VK_C = 0x11, 0x20, 0x1B, 0x41, 0x43
INPUT_MOUSE, INPUT_KEYBOARD = 0, 1
KEYEVENTF_KEYUP = 0x2
MOUSEEVENTF_MOVE = 0x1
MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP = 0x2, 0x4


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [
        ("wVk", wintypes.WORD),
        ("wScan", wintypes.WORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [
        ("dx", wintypes.LONG),
        ("dy", wintypes.LONG),
        ("mouseData", wintypes.DWORD),
        ("dwFlags", wintypes.DWORD),
        ("time", wintypes.DWORD),
        ("dwExtraInfo", ctypes.c_size_t),
    ]


class _INPUTUNION(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT), ("pad", ctypes.c_byte * 32)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("u", _INPUTUNION)]


user32.SendInput.argtypes = [wintypes.UINT, ctypes.POINTER(INPUT), ctypes.c_int]
user32.GetWindowLongPtrW.restype = ctypes.c_ssize_t
user32.GetWindowLongPtrW.argtypes = [wintypes.HWND, ctypes.c_int]


def keys(*vks: int) -> None:
    """Press the keys in order, then release them in reverse (a chord)."""
    seq = [(vk, 0) for vk in vks] + [(vk, KEYEVENTF_KEYUP) for vk in reversed(vks)]
    arr = (INPUT * len(seq))()
    for i, (vk, flags) in enumerate(seq):
        arr[i].type = INPUT_KEYBOARD
        arr[i].u.ki = KEYBDINPUT(vk, 0, flags, 0, 0)
    user32.SendInput(len(seq), arr, ctypes.sizeof(INPUT))


def nudge_mouse() -> None:
    """A real mouse move by the 'user' (not tagged as Freefall's input): 8
    moves in one SendInput, so they land within 0.25 s, as a hand on a mouse
    does (fewer than 3 moves in 0.25 s are jitter and never take over)."""
    moves = (20, -20) * 4
    arr = (INPUT * len(moves))()
    for i, dx in enumerate(moves):
        arr[i].type = INPUT_MOUSE
        arr[i].u.mi = MOUSEINPUT(dx, 0, 0, MOUSEEVENTF_MOVE, 0, 0)
    user32.SendInput(len(moves), arr, ctypes.sizeof(INPUT))


def click_mouse() -> None:
    """A real left click by the 'user' where the pointer is."""
    arr = (INPUT * 2)()
    for i, flag in enumerate((MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)):
        arr[i].type = INPUT_MOUSE
        arr[i].u.mi = MOUSEINPUT(0, 0, 0, flag, 0, 0)
    user32.SendInput(2, arr, ctypes.sizeof(INPUT))


def clipboard_text() -> str:
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command", "Get-Clipboard -Raw"], capture_output=True, text=True, timeout=30
    )
    return out.stdout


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
        self.overlay_seen = 0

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

    def overlay_posted(self) -> list[dict]:
        path = self.test / "overlay.jsonl"
        if not path.exists():
            return []
        out = []
        for line in path.read_text(encoding="utf-8").splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                pass
        return out

    def wait_overlay(self, pred, what: str, timeout: float = 60.0) -> dict | None:
        end = time.monotonic() + timeout
        while time.monotonic() < end:
            msgs = self.overlay_posted()
            for i in range(self.overlay_seen, len(msgs)):
                if pred(msgs[i]):
                    self.overlay_seen = i + 1
                    return msgs[i]
            time.sleep(0.2)
        check(False, f"{what} (no matching overlay message in {timeout:.0f} s)")
        return None

    def overlay_shot(self, name: str) -> None:
        """The drop is left out of screen capture; for this picture only the
        debug build's hook lets it in, then shuts it out again."""
        hwnd = user32.FindWindowW(OVERLAY_CLASS, None)
        if not hwnd:
            return
        self.inject({"type": "_capturable", "on": True})
        time.sleep(0.8)
        r = wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(r))
        pad = 60
        ImageGrab.grab(bbox=(r.left - pad, r.top, r.right + pad, r.bottom + pad), all_screens=True).save(
            self.shots / f"{name}.png"
        )
        self.inject({"type": "_capturable", "on": False})
        time.sleep(0.5)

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


def speak_wav(text: str, path: Path) -> bool:
    """`text` spoken by a Windows voice into a 24 kHz mono WAV: speech for the
    session without recording anyone (no microphone is used)."""
    script = (
        "Add-Type -AssemblyName System.Speech; "
        "$s = New-Object System.Speech.Synthesis.SpeechSynthesizer; "
        "$f = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(24000, "
        "[System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, [System.Speech.AudioFormat.AudioChannel]::Mono); "
        f"$s.SetOutputToWaveFile('{path}', $f); $s.Rate = -1; $s.Speak('{text}'); $s.Dispose()"
    )
    r = subprocess.run(
        ["powershell", "-NoProfile", "-NonInteractive", "-Command", script], capture_output=True, text=True, timeout=60
    )
    if r.returncode != 0:
        print("     " + (r.stderr or r.stdout).strip()[-400:])
    return path.exists() and path.stat().st_size > 20_000


def speech(app: App) -> bool:
    """The speech model: offered with its size, downloaded only on a click in
    the panel, with progress, then voice is on. Returns whether it is ready."""
    st = app.state()
    sp = st.get("speech") or {}
    check(sp.get("sizeMb") == 671 and sp.get("name") == "Parakeet v3", f"the speech model is offered ({sp})")
    check(sp.get("ready") is False and st.get("voice") is False, "voice is off until the model is downloaded")
    app.inject({"type": "installSpeech", "_from": "overlay"})
    time.sleep(2.0)
    check(not (app.state().get("speech") or {}).get("installing"), "the drop cannot start the download")
    app.inject({"type": "installSpeech"})
    going = app.wait_for(
        lambda m: m.get("type") == "state" and (m.get("speech") or {}).get("progress", 0) > 0.05,
        "the download reports progress",
        300,
    )
    check(going is not None and going["speech"].get("installing") is True, "the download shows its progress")
    app.shot("09b-speech-download")
    ready = app.wait_for(
        lambda m: m.get("type") == "state" and (m.get("speech") or {}).get("ready") is True,
        "the speech model is ready",
        1800,
    )
    check(ready is not None and ready.get("voice") is True, "after the download, voice is on")
    folder = app.home / "local" / "Freefall" / "models"
    check(folder.is_dir() and any(folder.rglob("*.onnx")), "the model is kept under %LOCALAPPDATA%\\Freefall\\models")
    return ready is not None


def session(app: App) -> None:
    """The live session with the floating drop, in Drive, against Notepad."""
    st = lambda: app.state()  # noqa: E731
    sess = lambda status: lambda m: m.get("type") == "session" and m.get("status") == status  # noqa: E731

    # Consent first: nothing starts without it, and the drop cannot give it.
    app.inject({"type": "startSession"})
    f = app.wait_for(lambda m: m.get("type") == "focus", "startSession before consent", 15)
    check(bool(f) and f.get("reason") == "session", f"startSession before consent asks for consent ({f})")
    app.inject({"type": "giveConsent", "_from": "overlay"})
    time.sleep(1.5)
    check(st().get("consented") is False, "giveConsent from the drop does not count")
    # The consent screen offers the speech model; the user downloads it.
    voice = speech(app)
    app.inject({"type": "giveConsent"})
    app.wait_for(lambda m: m.get("type") == "state" and m.get("consented") is True, "consent recorded", 15)
    time.sleep(1.0)
    app.shot("09-consented")

    # Ctrl+Space (a real key press: the hotkey) starts the session.
    keys(VK_CONTROL, VK_SPACE)
    # The window's facts are noted as it is shown, just before "starting".
    facts = app.wait_overlay(lambda m: m.get("type") == "_overlay", "the drop is shown", 15) or {}
    app.wait_overlay(sess("starting"), "session starting", 15)
    ex = int(facts.get("exstyle", 0))
    check(facts.get("affinity") == WDA_EXCLUDEFROMCAPTURE, f"the drop is left out of screen capture ({facts})")
    check(bool(ex & WS_EX_TOPMOST) and bool(ex & WS_EX_TOOLWINDOW), "the drop is topmost and not in Alt+Tab")
    check(bool(ex & WS_EX_NOACTIVATE), "the drop never takes focus by a click")
    listening = app.wait_overlay(sess("listening"), "session listening", 30)
    check(listening is not None, "the session is open (Drive, owner proved)")
    check(not visible(window()), "the panel hides while the drop shows")
    overlay = user32.FindWindowW(OVERLAY_CLASS, None)
    check(bool(overlay) and user32.GetForegroundWindow() != overlay, "the drop did not take the focus")
    time.sleep(1.0)
    app.overlay_shot("10-drop-listening")

    # "Open Notepad", spoken: a Windows voice in a WAV file goes through the
    # voice detector and the local speech model, then the app launcher.
    wav = app.home / "open-notepad.wav"
    spoken = voice and speak_wav("Open Notepad.", wav)
    check(spoken, "a Windows voice spoke the request into a WAV file")
    if spoken:
        app.inject({"type": "_wav", "path": str(wav)})
        hearing = app.wait_overlay(sess("hearing"), "the drop hears speech", 20)
        check(hearing is not None, "the voice detector found the utterance")
        heard = app.wait_overlay(lambda m: m.get("type") == "heard", "the drop shows what it heard", 60)
        check("notepad" in str((heard or {}).get("text")).lower(), f"speech to text on this PC heard it ({heard})")
        app.overlay_shot("10b-drop-heard")
    else:
        # Typed instead, so the rest of the session is still tested.
        app.inject({"type": "sessionText", "text": "open notepad", "_from": "overlay"})
        app.wait_overlay(sess("thinking"), "open notepad: thinking", 20)
    notepad = 0
    end = time.monotonic() + 30
    while time.monotonic() < end and not notepad:
        notepad = user32.FindWindowW("Notepad", None)
        time.sleep(0.3)
    check(bool(notepad), "open notepad opened Notepad")
    app.wait_overlay(sess("listening"), "open notepad: done", 30)
    latency = app.home / "local" / "Freefall" / "logs" / "app.log"
    if latency.exists():
        print("     " + latency.read_text("utf-8").strip().replace("\n", "\n     "))
    check(latency.exists() and "first action" in latency.read_text("utf-8"), "latency to the first action noted")
    if spoken:
        check("end of speech to first action" in latency.read_text("utf-8"), "latency from the end of speech noted")
    time.sleep(1.5)

    # "type ...": Drive types into Notepad (the user clicks into it first).
    if notepad:
        user32.SetForegroundWindow(notepad)
        time.sleep(0.8)
    app.inject({"type": "sessionText", "text": 'type "hello from freefall"', "_from": "overlay"})
    app.wait_overlay(sess("thinking"), "type: thinking", 20)
    # Typing where the focused element is unknown asks first (the safety
    # gate); the question shows on the drop, and the user allows it there.
    asked = app.wait_overlay(lambda m: m.get("type") == "confirmRequest", "type: the drop asks first", 30)
    check(asked is not None and "hello" in str(asked.get("summary")), f"the drop asks before typing ({asked})")
    time.sleep(1.0)
    app.overlay_shot("11-drop-asks")
    if asked:
        app.inject({"type": "confirm", "id": asked["id"], "allow": True, "_from": "overlay"})
    closed = app.wait_overlay(lambda m: m.get("type") == "confirmClosed", "type: the question closes", 15)
    check(closed is not None, "allowing closes the question")
    app.wait_overlay(sess("listening"), "type: done", 60)
    time.sleep(1.0)
    app.full_shot("12-notepad-typed")
    if notepad:
        user32.SetForegroundWindow(notepad)
        time.sleep(0.5)
        keys(VK_CONTROL, VK_A)
        keys(VK_CONTROL, VK_C)
        time.sleep(0.5)
        text = clipboard_text()
        check("hello from freefall" in text, f"Notepad holds the typed text ({text.strip()[:60]!r})")

    # A long line types for seconds (one character at a time); the user
    # grabs the mouse and clicks into Notepad: typing stops at once, the
    # session pauses, the brain stops the task. (The offline demo planner may
    # not act outside Dry-run, so a long instant `type` is the agent's work.)
    if notepad:
        user32.SetForegroundWindow(notepad)
        r = wintypes.RECT()
        user32.GetWindowRect(notepad, ctypes.byref(r))
        user32.SetCursorPos((r.left + r.right) // 2, (r.top + r.bottom) // 2)
        time.sleep(0.5)
    words = "slowly typed words "
    app.inject({"type": "sessionText", "text": "type " + words * 15, "_from": "overlay"})
    asked = app.wait_overlay(lambda m: m.get("type") == "confirmRequest", "long line: the drop asks first", 30)
    if asked:
        app.inject({"type": "confirm", "id": asked["id"], "allow": True, "_from": "overlay"})
    time.sleep(1.8)
    nudge_mouse()
    click_mouse()
    paused = app.wait_overlay(sess("paused"), "the user takes over", 20)
    check(paused is not None, "taking the mouse and clicking while it types pauses it")
    app.overlay_shot("13-drop-paused")
    time.sleep(3.0)
    log = (app.home / "local" / "Freefall" / "logs" / "app.log").read_text("utf-8", "replace")
    tail = log[log.rfind("TakenOver") :] if "TakenOver" in log else ""
    ended = [x for x in ("stopped", "failed") if f'state: "{x}"' in tail]
    check(bool(ended), f"the brain ended the task after the takeover ({ended})")
    if notepad:
        user32.SetForegroundWindow(notepad)
        time.sleep(0.5)
        keys(VK_CONTROL, VK_A)
        keys(VK_CONTROL, VK_C)
        time.sleep(0.5)
        n = clipboard_text().count(words.strip())
        check(0 < n < 15, f"typing stopped part way ({n} of 15 repeats typed)")

    # A follow-up that would close Notepad's tab: Freefall asks first even
    # with nothing else to confirm, the user says no on the drop, nothing is
    # pressed and Notepad stays open.
    if notepad:
        user32.SetForegroundWindow(notepad)
        time.sleep(0.5)
    app.inject({"type": "sessionText", "text": "press ctrl+w", "_from": "overlay"})
    asked = app.wait_overlay(lambda m: m.get("type") == "confirmRequest", "ctrl+w: the drop asks first", 30)
    summary = str((asked or {}).get("summary")).lower()
    named = any(w in summary.replace(" ", "") for w in ("ctrl+w", "control+w", "close"))
    check(asked is not None and named, f"closing a tab is asked first ({asked})")
    time.sleep(1.0)
    app.overlay_shot("14-drop-asks-close")
    if asked:
        app.inject({"type": "confirm", "id": asked["id"], "allow": False, "_from": "overlay"})
    closed = app.wait_overlay(lambda m: m.get("type") == "confirmClosed", "ctrl+w: the question closes", 15)
    check(closed is not None, "not allowing closes the question")
    app.wait_overlay(sess("listening"), "ctrl+w: back to listening", 30)
    time.sleep(1.5)
    check(bool(notepad) and bool(user32.IsWindow(notepad)), "Notepad is still open after the no")

    # Esc twice ends the session; the drop goes.
    keys(VK_ESCAPE)
    time.sleep(0.15)
    keys(VK_ESCAPE)
    off = app.wait_overlay(sess("off"), "Esc twice ends the session", 20)
    check(off is not None, "Esc twice ends the session")
    check(wait(lambda: not user32.IsWindowVisible(overlay), 10), "the drop disappears")
    if notepad:
        pid = wintypes.DWORD()
        user32.GetWindowThreadProcessId(notepad, ctypes.byref(pid))
        subprocess.run(["taskkill", "/F", "/PID", str(pid.value)], capture_output=True)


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
        for name, lines in (("brain.log", 40), ("app.log", 200)):
            log = app.home / "local" / "Freefall" / "logs" / name
            if log.exists():
                print(f"---- {name} (last {lines} lines)")
                print("\n".join(log.read_text("utf-8", "replace").splitlines()[-lines:]))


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

    session(app)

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
