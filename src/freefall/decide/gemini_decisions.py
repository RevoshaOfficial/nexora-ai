"""Gemini Decisions API adapter (Gemini Decision 2)."""

import json
from time import perf_counter

import httpx

from ..providers import ProviderError
from ..providers._http import client
from .structured import answers, levels, validate


def _question(q):
    item = {"type": "noul" if q.kind == "predicate" else q.kind, "instructions": q.instructions}
    if q.kind == "predicate":
        return item
    if q.kind == "choice":
        # Stable short IDs avoid imposing the API's option-key length limit
        # on accessibility labels. Map the returned ID back afterwards.
        item["criteria"] = {f"option_{i}": option for i, option in enumerate(q.options or [])}
    else:
        item["criteria"] = levels(q)
    return item


class GeminiDecisions:
    """One batched Gemini Decision 2 request per shared observation."""

    def __init__(self, *, api_key: str | None, base_url: str):
        self.api_key = api_key
        self.base_url = base_url.rstrip("/")
        self.name = "gemini:gemini-decision-2"

    async def decide(self, questions, *, text="", images=(), state=None):
        if not questions:
            return []
        validate(questions)
        if not self.api_key:
            raise ProviderError("no Gemini API key (set GEMINI_API_KEY)")

        parts = []
        if text:
            parts.append({"type": "text", "text": text})
        if state is not None:
            parts.append({"type": "text", "text": "State:\n" + json.dumps(state, ensure_ascii=False)})
        parts.extend({"type": "image", "data": frame.b64(), "mime_type": frame.mime} for frame in images)
        shared_input = parts if len(parts) != 1 else parts[0]
        if not shared_input:
            shared_input = ""

        started = perf_counter()
        body = {
            "model": "gemini-decision-2",
            "input": shared_input,
            "questions": {q.name: _question(q) for q in questions},
        }
        response = await client(self.base_url).post(
            f"{self.base_url}/decisions",
            json=body,
            headers={"x-goog-api-key": self.api_key},
            timeout=httpx.Timeout(30.0, connect=10.0),
        )
        response.raise_for_status()
        raw_answers = response.json().get("answers")
        if not isinstance(raw_answers, dict):
            raise ProviderError("Gemini Decisions API returned no answers")

        rows = []
        for q in questions:
            raw = raw_answers.get(q.name)
            if not isinstance(raw, dict):
                raise ProviderError("Gemini Decisions API returned an incomplete answer")
            row = {"name": q.name, "type": q.kind}
            if q.kind == "predicate":
                row["probability"] = raw.get("noul")
            elif q.kind == "choice":
                selected = raw.get("choice")
                try:
                    row["choice"] = (q.options or [])[int(selected.removeprefix("option_"))]
                    probabilities = raw.get("probabilities") or {}
                    row["probabilities"] = {
                        option: probabilities.get(f"option_{i}")
                        for i, option in enumerate(q.options or [])
                    }
                except (ValueError, IndexError, AttributeError):
                    raise ProviderError("Gemini Decisions API returned an unknown choice") from None
            else:
                row["score"] = raw.get("score")
                row["probabilities"] = raw.get("probabilities")
            if raw.get("confidence") is not None:
                row["confidence"] = raw["confidence"]
            rows.append(row)
        return answers(questions, rows, self.name, started)


def create(model, config):
    if model and model != "gemini-decision-2":
        raise ValueError("Gemini Decisions requires gemini-decision-2")
    return GeminiDecisions(
        api_key=config.api_key("gemini"),
        base_url=config.base_url("gemini") or "https://generativelanguage.googleapis.com/v1beta",
    )
