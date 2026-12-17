"""A local session (freefall mcp without the app) whose screen grab fails
after a frame: the lock screen, a UAC prompt or a lost display. The last frame
must not be shown, judged or acted on as if it were current, and capture is
tried again in the background so a running task resumes when the screen is back.

Synthetic backend and fake models only: no desktop capture or OS input.
"""

import asyncio
import json
import threading
import time

import pytest
from PIL import Image

from freefall.config import Config
from freefall.providers.fake import FakeProvider
from freefall.safety import acting
from freefall.server.session import Session
from freefall.types import DisplayGeometry

DISPLAY = DisplayGeometry(1, 0, 0, 64, 40, 1)
RED, BLUE = (200, 0, 0), (0, 0, 200)
QUESTION = dict(name="saved", kind="predicate", instructions="Saved?")


@pytest.fixture(autouse=True)
def acting_lock(monkeypatch, tmp_path):
    monkeypatch.setattr(acting, "lock_path", lambda: tmp_path / "acting.lock")


class Backend:
    """Grabs one colour until the test breaks it; then every grab is refused,
    as on the lock screen or a UAC prompt."""

    name = "synthetic"

    def __init__(self, colour, *, broken=False):
        self.colour = colour
        self.broken = threading.Event()
        if broken:
            self.broken.set()

    def grab(self, display, max_edge):
        if self.broken.is_set():
            raise OSError(6, "The handle is invalid")
        return Image.new("RGB", (64, 40), self.colour)


class Backends:
    """Each Capturer the session starts takes the next queued backend, then
    one from `later` (a restart that still cannot grab, unless a test says)."""

    def __init__(self):
        self.queue = []
        self.later = lambda: Backend(RED, broken=True)
        self.made = []

    def make(self, *_):
        backend = self.queue.pop(0) if self.queue else self.later()
        self.made.append(backend)
        return backend


@pytest.fixture
def backends(monkeypatch):
    made = Backends()
    monkeypatch.setattr("freefall.capture.displays.pick_display", lambda _: DISPLAY)
    monkeypatch.setattr("freefall.capture.backends.make_backend", made.make)
    return made


def session(tmp_path):
    return Session(Config(provider="fake", decider="fake", fps=50.0, max_edge=64, data_dir=str(tmp_path / "data")))


async def eventually(check, timeout=3):
    async with asyncio.timeout(timeout):
        while not check():
            await asyncio.sleep(0.01)


def run(test):
    def wrapper(tmp_path, backends):
        async def go():
            s = session(tmp_path)
            try:
                await test(s, backends)
            finally:
                await s.close()

        asyncio.run(go())

    wrapper.__name__ = test.__name__
    return wrapper


@run
async def test_a_grab_that_fails_after_a_frame_holds_observe_act_and_decide(s, backends):
    grab = Backend(RED)
    backends.queue.append(grab)
    first = await s.call("observe")
    grab.broken.set()
    await eventually(lambda: s.frames_held is not None)
    assert s.frames_held[0] == "screen capture failed"
    for op, args in (("observe", {}), ("act", {"lines": ["click 2 3"]}), ("decide", {"questions": [QUESTION]})):
        with pytest.raises(ValueError, match=r"held: .* \(screen capture failed\)"):
            await s.call(op, **args)
    assert s.ring.newest().seq == first["seq"]


@run
async def test_the_first_frame_after_a_lost_grab_lets_it_act_again(s, backends):
    grab = Backend(RED)
    backends.queue += [grab, Backend(BLUE)]
    first = await s.call("observe")
    grab.broken.set()
    await eventually(lambda: s.frames_held is not None)
    with pytest.raises(ValueError, match="screen capture failed"):
        await s.call("act", lines=["click 2 3"])  # refused; starts a fresh capture
    await eventually(lambda: s.frames_held is None)
    again = await s.call("observe")
    assert again["seq"] > first["seq"] and again["jpeg"] != first["jpeg"]
    assert "simulated" in (await s.call("act", lines=["click 2 3"]))[0]


@run
async def test_capture_comes_back_without_a_call(s, backends):
    grab = Backend(RED)
    backends.queue += [grab, Backend(BLUE, broken=True)]  # the first retry still fails
    backends.later = lambda: Backend(BLUE)
    first = await s.call("observe")
    grab.broken.set()
    await eventually(lambda: s.frames_held is not None)
    await eventually(lambda: s.frames_held is None)  # no call in between
    assert len(backends.made) == 3
    again = await s.call("observe")
    assert again["seq"] > first["seq"] and again["jpeg"] != first["jpeg"]


@run
async def test_retries_wait_longer_each_time_and_stop_on_close(s, backends):
    grab = Backend(RED)
    backends.queue.append(grab)
    await s.call("observe")
    grab.broken.set()
    await eventually(lambda: s.frames_held is not None)
    await asyncio.sleep(1.2)  # retries at 0.5 s, then 1.5 s: not one per frame
    assert 2 <= len(backends.made) <= 3
    await s.close()
    made = len(backends.made)
    await asyncio.sleep(1.2)
    assert len(backends.made) == made and s.frames_held is not None


def test_a_running_task_resumes_after_a_short_outage(monkeypatch, tmp_path, backends):
    """The MCP caller only polls task_status: the task is not given up on the
    hold, and plans again once the screen is back."""
    monkeypatch.setenv("FREEFALL_FAKE_ANSWERS", json.dumps({"risk": "low", "step_done": 0.0}))
    planner = FakeProvider(script=[f"click {x} 3\nwait 250\n" for x in range(2, 60, 3)])  # a task that keeps working
    monkeypatch.setattr("freefall.server.session.get_provider", lambda *_: planner)
    real_brain = Session.brain

    def brain(self, *a, **k):
        b = real_brain(self, *a, **k)
        b.cfg.frames_held_max_s = 2.0
        return b

    monkeypatch.setattr(Session, "brain", brain)
    grab = Backend(RED)
    backends.queue.append(grab)
    backends.later = lambda: Backend(BLUE)

    async def go():
        s = session(tmp_path)
        try:
            task = await s.call("run_task", text="Tidy up.")
            await eventually(lambda: len(planner.calls) >= 2)
            grab.broken.set()
            await eventually(lambda: s.frames_held is not None)
            turns = len(planner.calls)
            end = time.monotonic() + 4  # past frames_held_max_s from the loss
            while len(planner.calls) <= turns + 1 and time.monotonic() < end:
                status = await s.call("task_status", id=task["task_id"])  # the only call
                assert status["state"] not in ("done", "stopped"), status
                await asyncio.sleep(0.1)
            assert s.frames_held is None and len(planner.calls) > turns + 1
        finally:
            await s.close()

    asyncio.run(go())


@run
async def test_a_healthy_local_capture_is_unchanged(s, backends):
    grab = Backend(RED)
    backends.queue.append(grab)
    first = await s.call("observe")
    grab.colour = BLUE
    await eventually(lambda: s.ring.newest().seq > first["seq"])
    second = await s.call("observe")
    assert second["jpeg"] != first["jpeg"] and s.frames_held is None
    assert "simulated" in (await s.call("act", lines=["click 2 3"]))[0]
    assert s.capture.stats["errors"] == 0 and len(backends.made) == 1
