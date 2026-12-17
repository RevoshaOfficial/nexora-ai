"""No desktop actions or model connections. Exercise the production parser and wire."""
import asyncio
import json
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import AsyncMock, Mock

import pytest
from freefall import assistant, instant
from freefall.assistant import controls, lexicon, music, wake
from freefall.commands import parse_line, Command
from test_assistant import router as router
from test_instant import client, ack, until, send

BROWSER = "org.mozilla.firefox"
CLAUDE = "com.anthropic.claudefordesktop"


@pytest.fixture
def mac(router, monkeypatch):
    monkeypatch.setattr(controls, "catalog", lambda: {"firefox": {BROWSER}, "claude": {CLAUDE}})
    router.classify = AsyncMock(side_effect=AssertionError("unexpected inference"))
    monkeypatch.setattr(assistant, "current", lambda *args: router)
    monkeypatch.setattr(wake, "current", lambda *args: router)
    return router


def route(r, words, bundle=BROWSER):
    request = r.vocab.translate(r.strip(words), r)
    intent, method, _ = asyncio.run(r.route(request, app=bundle, editing=(bundle, "AXTextArea"),
                                            contextual=True, controls_enabled=True))
    assert method == "Native" and intent
    return intent


@pytest.mark.parametrize("variant", ["Clawd", "Claude", "Cloud", "Cawd", "Clawde", "Claud", "Clawed",
                                     "Code", "Cord", "Clod", "Klaude", "Clode", "Claw D", "Cloude", "Clad"])
def test_app_only(mac, variant):
    for prefix in ("open ", "launch-", "pull up ", "Could you please open "):
        assert route(mac, prefix + variant).query == CLAUDE
    for prefix in ("close ", "close-", "close", "close dash "):
        action = route(mac, prefix + variant)
        assert action.operation == "close" and action.text == CLAUDE
    assert mac.expand("type " + variant) == "type " + variant
    assert mac.expand("google " + variant) == "google " + variant
    assert variant in mac.expand("play " + variant)


@pytest.mark.parametrize("words,op", [
    ("hard refresh", "hard_refresh"), ("close this tab", "close_tab"), ("Open downloads", "browser_downloads"),
    ("take a screenshot", "screenshot"), ("centre this window", "centre"), ("next desktop", "next_desktop"),
    ("put this on the right", "right"), ("move this to the other monitor", "monitor"),
    ("make it bigger", "maximise"), ("put that away", "minimise"), ("set volume to 30 percent", "volume"),
    ("a little quieter", "slightly_quieter"), ("play the first one", "first"), ("bookmark this", "bookmark"),
    ("save my work", "save"), ("save a copy", "save_as"), ("press return", "enter"), ("lock my Mac", "lock_screen"),
    ("private browsing", "private_window"), ("new window", "new_window"), ("print this", "print"),
    ("cut this", "cut"), ("paste without formatting", "paste_plain"), ("open app settings", "preferences"),
    ("actually, I meant Claude", "activate"), ("let's open the browser", "activate"),
    ("can you open Firefox for me", "activate"), ("I need Firefox", "activate"),
])
def test_fast_path(mac, words, op):
    intent = route(mac, words)
    assert intent.operation == op
    for line in instant.plan(intent, 800, 600, None):
        assert isinstance(parse_line(line), Command)


def test_context_boundaries(mac):
    assert route(mac, "rename this", "com.apple.finder").operation == "rename"
    assert route(mac, "rename this").kind == "clarify"
    assert route(mac, "new chat", "com.openai.codex").operation == "new_chat"
    assert route(mac, "close this tab", "com.apple.Notes").kind == "clarify"
    assert route(mac, "go to downloads", "com.apple.finder").text == "Downloads"
    assert route(mac, "volume to 101").kind == "clarify"
    assert route(mac, "quit Claude", CLAUDE).operation == "quit"
    assert route(mac, "quit Claude", BROWSER).kind == "clarify"
    assert route(mac, "open email").text == mac.websites["gmail"]
    assert route(mac, "open code editor").text == "Visual Studio Code"


def test_chains_and_literal_content(mac):
    mac.songs["waka waka"] = "/music/Waka Waka.mp3"
    mac.songs["rock and roll"] = "/music/Rock and Roll.mp3"
    for connector in (" and ", ", then ", " after that ", " also ", " and then ", ", "):
        intent = route(mac, "open Claude" + connector + "open Gmail and play Waka Waka")
        assert [step.kind for step in intent.steps] == ["open", "open", "song"]
    assert route(mac, "play Rock and Roll").kind == "song"
    assert route(mac, "type Chat, open Code and play Waka Waka").text == "Chat, open Code and play Waka Waka"
    assert route(mac, "Google arts and crafts").text.endswith("arts+and+crafts")
    assert asyncio.run(mac.route("open Firefox and research laptops", contextual=True, controls_enabled=True,
                                 local_ready=False))[0] is None


def test_reload_and_reject_invalid_config(router):
    root = assistant.ROOT
    lexicon.install(root)
    cfg = SimpleNamespace(provider="openai-compatible:holo4")
    path = root / "config/vocabulary/actions.json"
    data = json.loads(path.read_text())
    data["open {target}"].append("summon")
    path.write_text(json.dumps(data))
    live = assistant.current(cfg, "macos")
    assert live.expand("summon GPT") == "open ChatGPT"
    assert wake.interpret(live, "summon GPT", False) == "command"
    lexicon.install(root)
    assert "summon" in path.read_text()
    for bad in ('{', '{"shell": ["run"]}', '{"open {target}": ["close"]}'):
        path.write_text(bad)
        assert assistant.current(cfg, "macos") is live and assistant.config_error
    path.write_text(json.dumps(data))
    replies = root / "config/vocabulary/confirmations.json"
    replies.write_text(json.dumps({"yes": ["certainly"]}))
    fresh = assistant.current(cfg, "macos")
    assert fresh is not live and fresh.vocab.answers["certainly"] == "yes"
    assert "sure" not in fresh.vocab.answers
    replies.write_text(json.dumps({"yes": ["stop"]}))
    assert assistant.current(cfg, "macos") is fresh


def test_follow_up_and_gate(mac):
    async def go():
        async with client("drive") as (ws, s):
            s.capabilities.update(["assistant.browser", "assistant.edit", "assistant.localControls", "assistant.windowActions"])
            s.state.update(frontmost_bundle=BROWSER)
            await s.start("turn it down", user=True)
            c = (await until(ws, "computer.commands"))["cmds"][0]
            assert c["window_action"] == "volumedown"
            await ack(ws, c)
            assert await s.job
            await s.start("a bit more", user=True)
            c = (await until(ws, "computer.commands"))["cmds"][0]
            assert c["local_control"]["op"] == "slightly_quieter"
            await ack(ws, c)
            assert await s.job
            await s.start("close this tab", user=True)
            prompt = await until(ws, "confirm.request")
            assert "Close tab" in prompt["summary"]
            await send(ws, "confirm.reply", confirm_id=prompt["confirm_id"], approved=False)
            assert not await s.job
    asyncio.run(asyncio.wait_for(go(), 6))


def test_media_and_search_offer(mac, monkeypatch):
    from freefall.assistant import download
    assert music.transport("skip 30 seconds") == ["seek", 30, "relative"]
    assert music.transport("rewind 10 seconds") == ["seek", -10, "relative"]
    assert music.transport("skip 1000 seconds") is None
    run = AsyncMock()
    monkeypatch.setattr(download, "run", run)

    async def go():
        async with client("drive") as (ws, s):
            s.capabilities.update(["assistant.browser", "assistant.edit", "assistant.localControls", "assistant.player"])
            s.state.update(frontmost_bundle=BROWSER)
            await s.start("play an unknown song", user=True)
            offer = await until(ws, "assistant.offer")
            assert offer["action"] == "Search" and not s.job
            await s.choices.choose({"id": offer["id"], "choice": "Cancel"})
            await s.start("download this", user=True)
            assert s.choices.pending[1] == "MP3" and not run.called
            await s.start("actually, as a video", user=True)
            await s.download_job
            assert run.await_args.args[-1] == "mp4"
            s.music_process, s.music_channel = Mock(), Mock()
            s.music_process.poll.return_value = None
            await s.start("rewind 10 seconds", user=True)
            assert json.loads(s.music_channel.sendall.call_args.args[0])["command"] == ["seek", -10, "relative"]
            await s.stop()
    asyncio.run(asyncio.wait_for(go(), 6))
