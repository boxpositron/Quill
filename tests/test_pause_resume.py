"""Pause/play and continue-after-model-error behaviour.

A model call cannot pause mid-request, so the writer checks the generation
control at section boundaries and before provider calls. A provider error after
its retries must hold the turn instead of unwinding the writer, letting play
retry only the failed call with the completed sections intact.

Run with `PYTHONPATH=$PWD .venv/bin/python tests/test_pause_resume.py`.
"""

import os
import re
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import api
from components import writingEngine as WE
from components.writingEngine import WritingEngine
from utilis.generationControl import (
    GenerationCancelled,
    GenerationControl,
    use_control,
)
from utilis.model import Agent

RESULTS = []


def check(name, cond, detail=""):
    RESULTS.append(bool(cond))
    print(("PASS  " if cond else "FAIL  ") + name + ("" if cond else f"   [{detail}]"))


def wait_until(predicate, timeout=4.0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if predicate():
            return True
        time.sleep(0.01)
    return predicate()


class _FakeEmbedder:
    def embed(self, texts, batch_size=32):
        return [[1.0, 0.0] for _ in texts]

    def embed_one(self, text):
        return [1.0, 0.0]

    def similarity(self, a, b):
        return 1.0


def _check_control():
    events = []
    control = GenerationControl(events.append)
    control.set_progress(section="Methods", index=2, total=4, completed=1, written=1)

    state = {}
    entered = threading.Event()

    def pause_worker():
        try:
            with use_control(control):
                control.checkpoint()
                entered.set()
                state["done"] = True
        except BaseException as exc:  # noqa: BLE001 - record what happened
            state["error"] = type(exc).__name__

    waiter = threading.Thread(target=pause_worker)
    control.pause()
    waiter.start()
    check("a paused worker waits before starting the section",
          wait_until(lambda: control.state == "paused") and not entered.wait(0.15))
    check("pausing reports the current section progress",
          any(e.get("state") == "paused" and e.get("section") == "Methods" for e in events),
          repr(events))
    control.resume()
    waiter.join(4)
    check("resuming lets the worker continue",
          state.get("done") is True and not waiter.is_alive(), repr(state))
    check("resuming emits a running event",
          any(e.get("state") == "running" for e in events), repr(events))

    events2 = []
    control2 = GenerationControl(events2.append)
    out = {}

    def error_worker():
        try:
            with use_control(control2):
                control2.interrupt("request timed out", stage="write")
                out["resumed"] = True
        except GenerationCancelled:
            out["cancelled"] = True

    waiter2 = threading.Thread(target=error_worker)
    waiter2.start()
    check("a recoverable error holds instead of unwinding",
          wait_until(lambda: control2.state == "error") and waiter2.is_alive())
    check("the error event carries its reason",
          any(e.get("state") == "error" and "timed out" in e.get("reason", "") for e in events2),
          repr(events2))
    control2.cancel()
    waiter2.join(4)
    check("stopping a held worker cancels it cleanly",
          out.get("cancelled") is True and not waiter2.is_alive(), repr(out))


def _check_agent_model_resume():
    from utilis import model as model_module

    agent = Agent({
        "protocol": "openai_chat",
        "base_url": "http://127.0.0.1:1/v1",
        "api_key": "test",
        "model": "test-model",
    })
    calls = []

    def complete(name, prompt, instructions, temperature):
        calls.append(name)
        if len(calls) == 1:
            raise RuntimeError("provider timed out")
        return "Recovered paragraph."

    agent._complete = complete
    events = []
    control = GenerationControl(events.append)
    out = {}
    saved_wait = model_module.LIMITER.wait_for
    model_module.LIMITER.wait_for = lambda tokens: None
    try:
        def worker():
            try:
                with use_control(control):
                    out["text"] = agent.model("Write one line", system_prompt="Be brief.")
            except BaseException as exc:  # noqa: BLE001
                out["error"] = f"{type(exc).__name__}: {exc}"

        thread = threading.Thread(target=worker)
        thread.start()
        check("a model failure pauses at the failed call",
              wait_until(lambda: control.state == "error") and thread.is_alive(),
              repr(events))
        held = [e for e in events if e.get("state") == "error"]
        check("the held turn reports the provider reason",
              bool(held) and "provider timed out" in held[-1].get("reason", ""),
              repr(held))
        check("no result is produced while the model error is held",
              "text" not in out and len(calls) == 1, repr(out))
        control.resume()
        thread.join(4)
    finally:
        model_module.LIMITER.wait_for = saved_wait
    check("play retries the same model call and returns its answer",
          out.get("text") == "Recovered paragraph." and len(calls) == 2,
          repr((out, calls)))


class _FlakyQuill:
    def __init__(self):
        self.calls = []

    def Quill(self, prompt, temperature=None):
        title = prompt.split("SECTION TITLE:", 1)[-1].splitlines()[0].strip()
        self.calls.append(title)
        if title == "Methods" and self.calls.count("Methods") == 1:
            raise RuntimeError("request timed out")
        return (
            f"{title} shows urban lifestyle sustainability needs lower household "
            "energy use and better public transport in the district. The pilot "
            "retrofit cut household electricity use by fifteen percent in 45 blocks."
        )


def _check_writer_resume():
    saved_support = WE.WritingEngine.MIN_SECTION_SUPPORT
    WE.WritingEngine.MIN_SECTION_SUPPORT = 0.0
    try:
        stub = _FlakyQuill()
        writer = WritingEngine(model=stub, embedder=_FakeEmbedder())
        control = GenerationControl()
        events = []
        control._on_change = events.append
        drafts = []
        out = {}

        def worker():
            try:
                with use_control(control):
                    out["markdown"] = writer.writer(
                        {"plan": "# Introduction\n\n# Methods"},
                        "Urban sustainability\n\nRESEARCH:\n" + "corpus " * 200,
                        evidence={
                            "corpus_chars": 1400,
                            "relevant_pages": 1,
                            "quality": 1.0,
                            "source_grounded": True,
                        },
                        on_draft=drafts.append,
                    )
            except BaseException as exc:  # noqa: BLE001
                out["error"] = f"{type(exc).__name__}: {exc}"

        thread = threading.Thread(target=worker)
        thread.start()
        check("the writer holds at the failed section",
              wait_until(lambda: control.state == "error") and thread.is_alive(),
              repr(events))
        snap = control.snapshot()
        check("the error names the section that stopped",
              snap.get("section") == "Methods" and snap.get("index") == 2
              and snap.get("total") == 2 and snap.get("completed") == 1,
              repr(snap))
        check("completed sections are not regenerated before resume",
              stub.calls == ["Introduction", "Methods"], repr(stub.calls))
        check("the live draft already carries the finished section only",
              bool(drafts) and "# Introduction" in drafts[-1]
              and "# Methods" not in drafts[-1], repr(drafts[-1:]))
        check("the error reason reaches the listener",
              any(e.get("state") == "error" and "timed out" in e.get("reason", "")
                  for e in events), repr(events))

        control.resume()
        thread.join(6)
        markdown = out.get("markdown", "")
        headings = re.findall(r"^#{1,6}\s+(.+)$", markdown, flags=re.M)
        check("the resumed writer finishes without an error",
              not out.get("error") and bool(markdown), repr(out))
        check("the finished document keeps the template headings once in order",
              headings == ["Introduction", "Methods"], repr(headings))
        check("only the failed section was retried after play",
              stub.calls == ["Introduction", "Methods", "Methods"], repr(stub.calls))
    finally:
        WE.WritingEngine.MIN_SECTION_SUPPORT = saved_support


def _check_chat_control_routes():
    turn = api.ChatTurn()
    with api._CHAT_LOCK:
        api.CHAT_TURNS[turn.id] = turn

    class _Handler(api.Handler):
        def __init__(self):
            pass

        def _json(self, code, payload):
            return code, payload

    handler = _Handler()
    try:
        code, payload = api.Handler._pause_chat(handler, {"turn_id": turn.id})
        check("the chat pause route pauses the live turn",
              code == 200 and payload.get("state") == "paused"
              and turn.control.state == "paused", repr((code, payload)))
        check("pause emits a control event",
              any(e.get("event") == "control" and e.get("state") == "paused"
                  for e in turn.events), repr(turn.events))

        code, payload = api.Handler._resume_chat(handler, {"turn_id": turn.id})
        check("the chat resume route wakes the paused turn",
              code == 200 and payload.get("state") == "running"
              and turn.control.state == "running", repr((code, payload)))
        check("resume emits a running control event",
              any(e.get("event") == "control" and e.get("state") == "running"
                  for e in turn.events), repr(turn.events))

        api.Handler._pause_chat(handler, {"turn_id": turn.id})
        code, payload = api.Handler._cancel_chat(handler, {"turn_id": turn.id})
        check("stop still cancels a paused turn",
              code == 200 and turn.cancelled and turn.control.cancelled,
              repr((code, payload, turn.cancelled, turn.control.cancelled)))

        code, _ = api.Handler._pause_chat(handler, {"turn_id": "missing"})
        check("pause for an ended turn answers 404", code == 404, str(code))
    finally:
        with api._CHAT_LOCK:
            api.CHAT_TURNS.pop(turn.id, None)


def main() -> int:
    _check_control()
    _check_agent_model_resume()
    _check_writer_resume()
    _check_chat_control_routes()
    passed = sum(RESULTS)
    print(f"\n{'ALL PASS' if passed == len(RESULTS) else 'FAILURES'}: {passed}/{len(RESULTS)}")
    return 0 if passed == len(RESULTS) else 1


if __name__ == "__main__":
    raise SystemExit(main())
