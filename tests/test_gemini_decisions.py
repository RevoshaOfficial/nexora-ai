from __future__ import annotations

import pytest

from freefall.decide.base import Question
from freefall.decide.gemini_decisions import GeminiDecisions, _question


@pytest.fixture
def anyio_backend():
    return "asyncio"


class _Response:
    def raise_for_status(self):
        return None

    def json(self):
        return {
            "answers": {
                "intent": {"type": "noul", "noul": 0.91, "confidence": 0.91},
                "target": {"type": "choice", "choice": "option_1", "probabilities": {"option_0": 0.1, "option_1": 0.9}, "confidence": 0.9},
                "risk": {"type": "score", "score": 0.2, "probabilities": {"0": 0.8, "1": 0.2}, "confidence": 0.8},
            }
        }


@pytest.mark.anyio
async def test_gemini_decisions_maps_question_types_and_answers(monkeypatch):
    captured = {}

    class _Client:
        async def post(self, url, **kwargs):
            captured["url"] = url
            captured.update(kwargs)
            return _Response()

    monkeypatch.setattr("freefall.decide.gemini_decisions.client", lambda _: _Client())
    decider = GeminiDecisions(api_key="test-key", base_url="https://example.test/v1beta")
    questions = [
        Question("intent", "predicate", "Is the user addressing the assistant?"),
        Question("target", "choice", "Which target?", options=["first target", "second target"]),
        Question("risk", "score", "How risky?", levels=2),
    ]

    result = await decider.decide(questions, text="hello", state={"screen": "desktop"})

    assert captured["url"] == "https://example.test/v1beta/decisions"
    assert captured["headers"] == {"x-goog-api-key": "test-key"}
    assert captured["json"]["model"] == "gemini-decision-2"
    assert captured["json"]["questions"]["intent"]["type"] == "noul"
    assert captured["json"]["questions"]["target"]["criteria"] == {
        "option_0": "first target", "option_1": "second target"
    }
    assert result[0].probability == 0.91
    assert result[1].choice == "second target"
    assert result[1].probabilities == {"first target": 0.1, "second target": 0.9}
    assert result[2].score == 0.2


def test_gemini_decision_score_uses_rubric_levels():
    q = Question("risk", "score", "Rate risk", levels=3)
    result = _question(q)
    assert result["type"] == "score"
    assert len(result["criteria"]) == 3
