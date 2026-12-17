"""Cooperative pause/resume and recoverable-error control for long runs.

A model call cannot be paused mid-HTTP-request, so the writer checks this gate
at safe boundaries: before each model call and before each section. If a model
call fails after its own retries, the gate announces the error with the current
progress and waits; pressing play retries that same call from the stack frame
that stopped, so completed sections are never regenerated.
"""

from __future__ import annotations

import threading
from contextlib import contextmanager
from typing import Callable


class GenerationCancelled(BaseException):
    """Raised inside a paused or interrupted generation when the reader stops it.

    A BaseException on purpose: broad ``except Exception`` handlers around
    model calls must not swallow a stop request and keep generating.
    """


class GenerationControl:
    """Thread-safe pause/resume/cancel gate shared by the API and the engine."""

    def __init__(self, on_change: Callable[[dict], None] | None = None) -> None:
        self._cv = threading.Condition()
        self._state = "running"  # running | paused | error | cancelled
        self._reason = ""
        self._progress: dict = {}
        self._cancelled = False
        self._on_change = on_change

    @property
    def state(self) -> str:
        with self._cv:
            return self._state

    @property
    def cancelled(self) -> bool:
        with self._cv:
            return self._cancelled

    def snapshot(self) -> dict:
        with self._cv:
            return {
                "state": self._state,
                "reason": self._reason,
                **self._progress,
            }

    def _notify(self, payload: dict) -> None:
        callback = self._on_change
        if callback is None:
            return
        try:
            callback(payload)
        except Exception:
            # A broken progress listener must never stall the generation.
            pass

    def set_progress(self, **progress) -> None:
        with self._cv:
            self._progress = dict(progress)

    def pause(self) -> dict:
        payload = {}
        with self._cv:
            if not self._cancelled and self._state == "running":
                self._state = "paused"
                payload = {"state": "paused", **self._progress}
                self._cv.notify_all()
            else:
                payload = {}
        if payload:
            self._notify(payload)
        return self.snapshot()

    def resume(self) -> dict:
        payload = {}
        with self._cv:
            if not self._cancelled and self._state in ("paused", "error"):
                self._state = "running"
                self._reason = ""
                payload = {"state": "running", **self._progress}
                self._cv.notify_all()
        if payload:
            self._notify(payload)
        return self.snapshot()

    def cancel(self, notify: bool = True) -> None:
        with self._cv:
            already = self._cancelled
            self._cancelled = True
            self._state = "cancelled"
            self._cv.notify_all()
        if notify and not already:
            self._notify({"state": "cancelled", **self._progress})

    def checkpoint(self) -> None:
        """Wait while paused, raising if the reader stopped the turn."""
        with self._cv:
            while self._state == "paused" and not self._cancelled:
                self._cv.wait(0.5)
            if self._cancelled:
                raise GenerationCancelled("generation stopped")

    def interrupt(self, reason: str, **detail) -> bool:
        """Wait for the reader to resume after a recoverable model failure.

        The current stack frame is kept alive, so resuming retries the exact
        failed step with every completed section still in place.
        """
        with self._cv:
            if self._cancelled:
                raise GenerationCancelled("generation stopped")
            self._state = "error"
            self._reason = str(reason or "the model call failed")
            payload = {
                "state": "error",
                "reason": self._reason,
                **self._progress,
                **detail,
            }
            self._cv.notify_all()
        self._notify(payload)
        with self._cv:
            while self._state == "error" and not self._cancelled:
                self._cv.wait(0.5)
            if self._cancelled:
                raise GenerationCancelled("generation stopped")
        return True


_current = threading.local()


@contextmanager
def use_control(control: GenerationControl | None):
    previous = getattr(_current, "control", None)
    _current.control = control
    try:
        yield control
    finally:
        _current.control = previous


def current_control() -> GenerationControl | None:
    return getattr(_current, "control", None)


def checkpoint() -> None:
    control = current_control()
    if control is not None:
        control.checkpoint()
