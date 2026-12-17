"""Issue #1855 (bug 3): a question answered with `answer "..."` (or say)
and done, in a run that never acted, is not checked with step_done. The
screen cannot show an answer, so the verifier often said "not done yet" and
the model wrote the same answer card again, up to max_turns times."""

import asyncio

from freefall.decide.fake import FakeDecider

from test_brain import make

ANSWER = 'answer "TextEdit is in front."\ndone "TextEdit is in front."\n'


def run(scripts, task="what app is in front?", **cfg):
    decider = FakeDecider({"risk": 0, "step_done": 0.1})  # the screen never shows an answer
    brain, provider, backend, _ = make(
        scripts, decider=decider, app_response_timeout_s=0.05, early_done_threshold=None, **{"max_turns": 6, **cfg}
    )
    brain.cfg.dry_run = False
    return asyncio.run(brain.run(task)), brain, provider, decider


def step_done_calls(decider):
    return sum("step_done" in c["questions"] for c in decider.calls)


def test_an_answer_is_sent_once_and_not_judged_on_screen():
    result, brain, provider, decider = run([ANSWER] * 6)
    assert result.status == "done" and result.turns == 1
    assert result.summary == "TextEdit is in front."
    assert len(provider.calls) == 1 and brain.said == ["TextEdit is in front."]
    assert step_done_calls(decider) == 0


def test_a_spoken_answer_is_not_judged_on_screen_either():
    result, brain, provider, decider = run(['say "TextEdit."\ndone "TextEdit."\n'] * 6)
    assert result.status == "done" and result.turns == 1 and step_done_calls(decider) == 0


def test_a_run_that_acted_is_still_verified():
    # The run changed the app: its done is still checked on screen, and a low
    # verdict still means another turn.
    scripts = ['click 10 10\nanswer "Clicked it."\ndone "Clicked it."\n', 'answer "Done."\ndone "Done."\n']
    result, brain, provider, decider = run(scripts, task="click the button", max_turns=2)
    assert step_done_calls(decider) >= 1
    assert len(provider.calls) == 2 and result.status != "done"


def test_a_bare_done_without_an_answer_is_still_verified():
    result, brain, provider, decider = run(['done "already open"\n'] * 2, task="open Notes", max_turns=2)
    assert step_done_calls(decider) >= 1 and result.status == "unverified"
