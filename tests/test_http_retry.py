"""A busy model server fails a task on one request no more.

From a real KDE session: "pesquise sobre girafas" stopped on "HTTP 503 ... high
demand" and another task on a ReadTimeout, both before the model wrote a
line. sse_json now tries again, but only while nothing was read: a reply that
already started is never asked for twice.
"""

import asyncio

import httpx
import pytest

from freefall.providers import _http
from freefall.providers.base import ProviderError
from test_gemini_providers import mock_http

SSE = b'data: {"n": 1}\n\ndata: {"n": 2}\n\n'


@pytest.fixture(autouse=True)
def no_waits(monkeypatch):
    monkeypatch.setattr(_http, "RETRY_DELAYS_S", (0.0, 0.0))


def collect():
    async def run():
        stream = _http.sse_json("https://model.test/v1/x", headers={}, payload={"q": 1})
        return [e["n"] async for e in stream]

    return asyncio.run(run())


def serve(replies):
    calls = []

    def handle(request):
        calls.append(request)
        reply = replies[min(len(calls), len(replies)) - 1]
        if isinstance(reply, Exception):
            raise reply
        return reply

    return calls, handle


def ok():
    return httpx.Response(200, content=SSE, headers={"content-type": "text/event-stream"})


def test_a_busy_server_is_tried_again_and_the_reply_is_read_once():
    calls, handle = serve([httpx.Response(503, text="high demand"), ok()])
    with mock_http(handle):
        assert collect() == [1, 2]
    assert len(calls) == 2


def test_a_dropped_connection_is_tried_again():
    calls, handle = serve([httpx.ConnectError("reset"), httpx.ReadTimeout("slow"), ok()])
    with mock_http(handle):
        assert collect() == [1, 2]
    assert len(calls) == 3


def test_it_gives_up_after_the_last_try_with_the_server_error():
    calls, handle = serve([httpx.Response(503, text="high demand")])
    with mock_http(handle), pytest.raises(ProviderError, match="HTTP 503"):
        collect()
    assert len(calls) == 1 + len(_http.RETRY_DELAYS_S)


@pytest.mark.parametrize("status", [400, 401, 403, 404, 429])
def test_a_request_the_server_refuses_is_not_repeated(status):
    # A bad request, a bad key or an exhausted quota fails the same way again.
    calls, handle = serve([httpx.Response(status, text="no")])
    with mock_http(handle), pytest.raises(ProviderError, match=f"HTTP {status}"):
        collect()
    assert len(calls) == 1


def test_a_reply_that_already_started_is_never_asked_for_again():
    calls = []

    class Broken(httpx.AsyncByteStream):
        async def __aiter__(self):
            yield b'data: {"n": 1}\n\n'
            raise httpx.ReadTimeout("stalled mid-reply")

    def handle(request):
        calls.append(request)
        return httpx.Response(200, stream=Broken(), headers={"content-type": "text/event-stream"})

    seen = []

    async def run():
        async for e in _http.sse_json("https://model.test/v1/x", headers={}, payload={}):
            seen.append(e["n"])

    with mock_http(handle), pytest.raises(httpx.ReadTimeout):
        asyncio.run(run())
    assert seen == [1] and len(calls) == 1
