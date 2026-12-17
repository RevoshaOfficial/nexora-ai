"""Run with src, tests and pytest on PYTHONPATH. Never dispatch a command."""

import asyncio
import shutil
from pathlib import Path
from tempfile import TemporaryDirectory
from time import perf_counter
from test_local_controls import APPS, FIREFOX, cases
from freefall import assistant
from freefall.assistant import controls


async def main(root):
    shutil.copytree(Path(__file__).resolve().parent / "assistant-defaults", root / "config")
    assistant.ROOT = root
    router = assistant.load(root)
    router.settings["timings"] = False
    controls.catalog = lambda: APPS
    controls._expires = float("inf")
    times = []
    for phrase, op, expected in cases():
        start = perf_counter()
        action, route, _ = await router.route(
            phrase, app=FIREFOX, editing=(FIREFOX, None), contextual=True, controls_enabled=True, local_ready=False
        )
        times.append(1000 * (perf_counter() - start))
        assert route == "Native" and action.operation == op, phrase
        assert not expected or expected == (action.text if action.kind == "named_window" else action.query), phrase
    print(f"{len(times)} native, p95 {sorted(times)[(95 * len(times) - 1) // 100]:.3f} ms")


if __name__ == "__main__":
    with TemporaryDirectory() as directory:
        asyncio.run(main(Path(directory)))
