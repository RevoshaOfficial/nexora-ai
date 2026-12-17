"""Real router, gate and websocket, no desktop or network actions."""

import asyncio
from unittest.mock import AsyncMock
import pytest
from freefall import assistant, instant
from freefall.assistant import controls, wake
from test_assistant import router as router
from test_instant import client, ack, until, send

FIREFOX = "org.mozilla.firefox"
APPS = {
    "firefox": {FIREFOX},
    "notes": {"com.apple.Notes"},
    "safari": {"com.apple.Safari"},
    "claude": {"com.anthropic.claudefordesktop"},
    "calendar": {"com.apple.iCal"},
}


def cases():
    for app in (*APPS, "browser"):
        for verb, op in (
            ("open", "activate"),
            ("switch to", "switch"),
            ("minimise", "minimise"),
            ("minimize", "minimise"),
            ("maximize", "maximise"),
            ("maximise", "maximise"),
            ("close", "close"),
            ("restore", "restore"),
            ("full screen", "fullscreen"),
            ("hide", "hide"),
            ("move {} left", "left"),
            ("move {} right", "right"),
            ("bring {} back", "restore"),
        ):
            phrase = verb.format(app) if "{}" in verb else verb + " " + app
            for form in ("{}", "Please {}!", "Can you {}?", "Could you please {}?", "Would you {}?", "{}, please."):
                yield form.format(phrase), op, next(iter(APPS.get(app, {FIREFOX})))
    for term in ("applied security", "Digital Humanities", "lecture slides", "week 1", "A & B", "O'Brien"):
        for verb in (
            "find {}",
            "find the word {}",
            "find {} on this page",
            "search this page for {}",
            "find on page {}",
        ):
            yield verb.format(term), "find", term
        for verb in (
            "search YouTube for {}",
            "type {} in YouTube",
            "YouTube search {}",
            "play {} on YouTube",
            "open YouTube and play {}",
            "go on YouTube and play {}",
            "play on YouTube {}",
        ):
            yield verb.format(term), "play" if "play" in verb else "search", term
    for text, op in [
        ("next match", "next"),
        ("previous match", "previous"),
        ("close the find bar", "dismiss"),
        ("play the first video", "first"),
        ("play that video", "selected"),
        ("pause this video", "pause"),
        ("full screen the video", "full"),
        ("skip this ad", "skip"),
        ("resume", "resume"),
        ("exit full screen", "unfull"),
        ("minimise that", "minimise"),
        ("close this", "close"),
    ]:
        yield text, op, None


@pytest.mark.parametrize("phrase,op,expected", list(cases()))
def test_native(router, monkeypatch, phrase, op, expected):
    monkeypatch.setattr(controls, "catalog", lambda: APPS)
    router.classify = AsyncMock(side_effect=AssertionError)
    intent, route, _ = asyncio.run(
        router.route(phrase, app=FIREFOX, editing=(FIREFOX, None), contextual=True, controls_enabled=True)
    )
    assert route == "Native" and intent.operation == op
    if expected:
        assert expected == (intent.text if intent.kind == "named_window" else intent.query)
    assert len(instant.plan(intent, 800, 600, None)) == 1


@pytest.mark.parametrize(
    "phrase",
    [
        "find password 1234",
        "find x and click send",
        "close unknown app",
        "quit Safari",
        "type my password in YouTube",
        "play secrets and then send on YouTube",
    ],
)
def test_refuse(router, monkeypatch, phrase):
    monkeypatch.setattr(controls, "catalog", lambda: APPS)
    assert controls.match(router, phrase, FIREFOX, FIREFOX).kind == "clarify"


def test_video_ranking():
    best = {"id": "abcdefghijk", "title": "Shakira - Waka Waka (Official)"}
    assert controls.rank("Waka Waka", [best, dict(best, title="Waka Waka piano", id="12345678901")]) == best["id"]
    assert controls.rank("Waka Waka", [best, dict(best, id="12345678901")]) == "ambiguous"
    assert controls.rank("Waka Waka", [dict(best, title="Sponsored Waka Waka"), dict(best, is_live=True)]) is None
    assert controls.rank("Waka Waka instrumental", [best]) is None


def test_wake(router):
    assert wake.interpret(router, "Yo chat, turn off hands-free", True) == "disable"
    assert wake.interpret(router, "Yo chat, go to sleep", True) == "sleep"
    assert wake.interpret(router, "Yo chat, stop", True) == "stop"


@pytest.mark.parametrize(
    "text,op",
    [
        ("find applied security on this page", "find"),
        ("find the word Digital Humanities", "find"),
        ("minimise firefox", "minimise"),
        ("close Firefox", "close"),
        ("maximise Firefox", "maximise"),
        ("type Waka Waka in YouTube", "search"),
        ("pause this video", "pause"),
        ("play The Cure on YouTube", "play"),
    ],
)
def test_wire(router, monkeypatch, text, op):
    monkeypatch.setattr(assistant, "current", lambda *args: router)
    monkeypatch.setattr(controls, "catalog", lambda: APPS)
    monkeypatch.setattr(controls, "lookup", AsyncMock(return_value="abcdefghijk"))

    async def run():
        async with client("drive") as (ws, s):
            s.capabilities.update(
                ["assistant.localControls", "assistant.browser", "assistant.edit", "assistant.windowActions"]
            )
            s.state["frontmost_bundle"] = FIREFOX
            await s.start(text, user=True)
            if op == "close":
                prompt = await until(ws, "confirm.request")
                assert prompt["window_action"] == "app:" + FIREFOX
                await send(ws, "confirm.reply", confirm_id=prompt["confirm_id"], approved=True)
            cmd = (await until(ws, "computer.commands"))["cmds"][0]
            assert cmd["local_control"]["op"] == op
            if op == "find":
                assert cmd["line"] == "press cmd+f"
            await ack(ws, cmd)
            assert await s.job

    asyncio.run(asyncio.wait_for(run(), 3))
