"""A Linux session speaks Linux: shortcuts, the Live prompt, and why a line failed.

From a real KDE session ("pesquise sobre girafas"): the Live prompt told the
model it was on a Mac and to press cmd+..., which on Linux is the Super key
(KDE locks the screen on Super+L); the planner wrote macOS shortcuts too; and
the session log said only "command rejected", never which line or why.

No TCP, model or OS input: real WebSocket frames against a fake planner.
"""

import asyncio
import json

from freefall.commands import Command, parse_line, linux_shortcut
from freefall.live.agent import LiveAgent, live_prompt
from brain_host import as_brain_host
from test_background_recovery import planner, refuse
from test_server import ack, client, send, until


def rewritten(line: str) -> str:
    cmd = parse_line(line)
    assert isinstance(cmd, Command), line
    return linux_shortcut(cmd).raw


def test_macos_shortcuts_become_linux_shortcuts():
    assert rewritten("press cmd+l") == "press ctrl+l"
    assert rewritten("press cmd+shift+t") == "press ctrl+shift+t"
    assert rewritten("press cmd+ctrl+f") == "press ctrl+f"  # not ctrl twice
    assert rewritten("press cmd+tab") == "press alt+tab"
    assert rewritten("press cmd+shift+tab") == "press alt+shift+tab"
    assert rewritten("press cmd+space") == "press win"  # the app search
    # Super alone, other keys and other verbs are left as written.
    for line in ("press cmd", "press ctrl+l", "press return", 'type "cmd+l"', "click 10 10"):
        assert rewritten(line) == parse_line(line).raw, line


def test_a_rewritten_line_parses_back_to_itself_and_remembers_the_model_line():
    for line in ("press cmd+l", "press cmd+tab", "press cmd+space", "press cmd+option+i"):
        out = linux_shortcut(parse_line(line))
        again = parse_line(out.raw)
        assert (again.verb, again.args) == (out.verb, out.args), line
        assert out.as_written == parse_line(line).as_written


def test_the_live_prompt_names_the_clients_os_and_its_shortcut_key():
    mac, linux = live_prompt("macos"), live_prompt("linux")
    assert "Mac" in mac and "press cmd+a" in mac
    assert "Mac" not in linux and "press ctrl+a" in linux and "press cmd+" not in linux
    assert "Never write cmd or win in a shortcut" in linux
    # open "Name" and searching by address only for a client that opens apps.
    assert 'open "Name"' not in linux
    opens = live_prompt("linux", opens_apps=True)
    assert 'open "Firefox"' in opens and 'open "https://www.google.com/search?q=giraffes"' in opens


def test_the_live_agent_picks_its_prompt_from_the_session():
    class S:
        local = False
        platform = "linux"
        capabilities = ["open"]

    agent = LiveAgent.__new__(LiveAgent)
    agent.s = S()
    assert agent.system_prompt() == live_prompt("linux", opens_apps=True)
    S.capabilities = []
    assert agent.system_prompt() == live_prompt("linux")
    S.local = True  # the terminal runner never declares capabilities
    S.capabilities = ["open"]
    assert agent.system_prompt() == live_prompt("linux")


class Recorder:
    def __init__(self):
        self.events = []

    def event(self, type_, **fields):
        self.events.append((type_, fields))

    def __getattr__(self, name):  # anything else Telemetry offers: a no-op
        return lambda *a, **kw: None


def test_linux_planner_shortcut_reaches_the_client_as_ctrl(monkeypatch):
    as_brain_host(monkeypatch, "linux")
    seen = []
    planner(monkeypatch, [["press cmd+l", 'type "girafas"', "press return"], ['done "searched"']], seen)
    log = Recorder()

    async def run():
        # As the KDE app with "Permissão total" on: press return after typing
        # is not asked about (the gate cannot see which element has focus).
        async with client(
            "drive", platform="linux", drive_consent=True, capabilities=["open"], confirmations=False
        ) as (ws, s):
            s.cfg.provider = "openrouter:test/planner"
            s.telemetry = log
            await send(ws, "input.text.append", text="pesquise sobre girafas")
            sent = []
            async with asyncio.timeout(10):
                while True:
                    event = json.loads(await ws.recv())
                    if event["type"] == "computer.commands":
                        for c in event["data"]["cmds"]:
                            sent.append(c["line"])
                            await ack(ws, c)
                    elif event["type"] == "task.updated" and event["data"]["state"] != "active":
                        assert event["data"]["state"] == "done", event
                        return sent

    sent = asyncio.run(run())
    assert sent == ["press ctrl+l", 'type "girafas"', "press return", 'done "searched"']
    assert ("shortcut_rewritten", {"line": "press cmd+l", "to": "press ctrl+l"}) in log.events


def test_a_refused_line_is_logged_with_its_reason(monkeypatch):
    as_brain_host(monkeypatch, "linux")
    planner(monkeypatch, [['type "girafas"']], [])
    log = Recorder()

    async def run():
        async with client("drive", platform="linux", drive_consent=True) as (ws, s):
            s.cfg.provider = "openrouter:test/planner"
            s.telemetry = log
            await send(ws, "input.text.append", text="pesquise sobre girafas")
            c = (await until(ws, "computer.commands"))["cmds"][0]
            await refuse(ws, c, "input_failed: portal closed")
            await until(ws, "task.updated", state="stopped")

    asyncio.run(run())
    refused = [f for t, f in log.events if t == "command_refused"]
    assert refused and refused[0]["line"] == 'type "girafas"'
    assert refused[0]["error"] == "input_failed: portal closed" and refused[0]["mode"] == "drive"


def test_direct_commands_on_linux_are_rewritten_too(monkeypatch):
    # Live act and the control socket's act go through raw(), not the planner.
    as_brain_host(monkeypatch, "linux")

    async def run():
        async with client("drive", platform="linux", drive_consent=True) as (ws, s):
            task = asyncio.create_task(s.brain().raw(["press cmd+t"]))
            c = (await until(ws, "computer.commands"))["cmds"][0]
            await ack(ws, c)
            await task
            return c["line"]

    assert asyncio.run(run()) == "press ctrl+t"
