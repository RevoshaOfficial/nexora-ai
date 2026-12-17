"""OpenCode Zen and Go as OpenAI-compatible providers (opencode.ai Console).

No network: the HTTP client is a mock transport. The session header, base
URLs and key come from the provider and config only.
"""

import asyncio
import json

import httpx

from freefall.config import Config
from freefall.decide import get_decider
from freefall.providers import _http, get_provider
from freefall.providers.base import Message
from freefall.types import Frame

FRAME = Frame(b"jpg", 4, 2, 0.0)
MSGS = [Message("system", "sys"), Message("user", "do it")]


def sse(events):
    body = "".join(f"data: {json.dumps(e)}\n\n" for e in events) + "data: [DONE]\n\n"
    return httpx.Response(200, content=body.encode(), headers={"content-type": "text/event-stream"})


def mock_client(monkeypatch, handler):
    seen = []

    def wrapped(request):
        seen.append(request)
        return handler(request)

    c = httpx.AsyncClient(transport=httpx.MockTransport(wrapped))
    monkeypatch.setattr(_http, "client", lambda base_url="": c)
    return seen


def cfg(monkeypatch, key="oc_sk_test"):
    if key is None:
        monkeypatch.delenv("OPENCODE_API_KEY", raising=False)
    else:
        monkeypatch.setenv("OPENCODE_API_KEY", key)
    return Config()


def collect(provider):
    async def go():
        return [c async for c in provider.stream(MSGS, images=[FRAME], max_tokens=50)]

    return asyncio.run(go())


def test_zen_and_go_base_urls_and_key(monkeypatch):
    c = cfg(monkeypatch)
    zen = get_provider("opencode:glm-5.3-flash", c)
    go = get_provider("opencode-go:glm-5.3-flash", c)
    assert (zen.name, zen.vendor, zen.base_url) == (
        "opencode:glm-5.3-flash",
        "opencode",
        "https://opencode.ai/inference/openai/v1",
    )
    assert (go.name, go.vendor, go.base_url) == (
        "opencode-go:glm-5.3-flash",
        "opencode-go",
        "https://opencode.ai/inference/go/openai/v1",
    )
    assert zen.headers()["authorization"] == "Bearer oc_sk_test"
    assert go.headers()["authorization"] == "Bearer oc_sk_test"
    assert c.api_key("opencode") == c.api_key("opencode-go") == "oc_sk_test"


def test_session_header_is_stable_and_identifies_freefall(monkeypatch):
    provider = get_provider("opencode-go:glm-5.3-flash", cfg(monkeypatch))
    first, again = provider.headers(), provider.headers()
    assert first["x-opencode-session"].startswith("ses_")
    assert first["x-opencode-session"] == again["x-opencode-session"]
    assert first["user-agent"].startswith("freefall/")
    # Another provider is another session.
    other = get_provider("opencode-go:glm-5.3-flash", cfg(monkeypatch))
    assert other.headers()["x-opencode-session"] != first["x-opencode-session"]


def test_other_vendors_send_no_opencode_header(monkeypatch):
    monkeypatch.setenv("OPENAI_COMPATIBLE_API_KEY", "k")
    provider = get_provider("openai-compatible:some-model", cfg(monkeypatch))
    assert "x-opencode-session" not in provider.headers()


def test_chat_completions_stream_with_the_session_header(monkeypatch):
    seen = mock_client(
        monkeypatch,
        lambda r: sse(
            [
                {"choices": [{"delta": {"content": "click 1 "}}]},
                {"choices": [{"delta": {"content": "2\n"}}], "usage": {"prompt_tokens": 9, "completion_tokens": 2}},
            ]
        ),
    )
    provider = get_provider("opencode:glm-5.3-flash", cfg(monkeypatch))
    assert collect(provider) == ["click 1 ", "2\n"]
    request = seen[0]
    assert str(request.url).endswith("/inference/openai/v1/chat/completions")
    assert request.headers["x-opencode-session"] == provider.headers()["x-opencode-session"]
    assert request.headers["authorization"] == "Bearer oc_sk_test"
    body = json.loads(request.content)
    assert body["model"] == "glm-5.3-flash" and body["stream"] is True
    assert body["messages"][-1]["content"][0]["type"] == "image_url"


def test_go_path_and_custom_base_url(monkeypatch):
    seen = mock_client(monkeypatch, lambda r: sse([{"choices": [{"delta": {"content": "ok"}}]}]))
    provider = get_provider("opencode-go:glm-5.3-flash", cfg(monkeypatch))
    assert collect(provider) == ["ok"]
    assert str(seen[0].url).endswith("/inference/go/openai/v1/chat/completions")

    c = cfg(monkeypatch)
    c.base_urls["opencode"] = "https://example.test/proxy/v1"
    assert get_provider("opencode:glm-5.3-flash", c).base_url == "https://example.test/proxy/v1"


def test_structured_decider_can_use_opencode(monkeypatch):
    decider = get_decider("structured:opencode:glm-5.3-flash", cfg(monkeypatch))
    assert decider.name == "structured:opencode:glm-5.3-flash"


def test_config_defaults(monkeypatch):
    c = cfg(monkeypatch, key=None)
    assert c.base_url_unchecked("opencode") == "https://opencode.ai/inference/openai/v1"
    assert c.base_url_unchecked("opencode-go") == "https://opencode.ai/inference/go/openai/v1"
    assert c.key_envs["opencode"] == ["OPENCODE_API_KEY"]
    assert c.key_envs["opencode-go"] == ["OPENCODE_API_KEY"]
