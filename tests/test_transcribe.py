"""Voice-note transcription route checks.

Run with: PYTHONPATH=$PWD .venv/bin/python tests/test_transcribe.py
"""

import base64
import os
import sys
from types import SimpleNamespace

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import api
import utilis.model as model_module


class _ModelError(Exception):
    def __init__(self, message, status_code=404):
        super().__init__(message)
        self.status_code = status_code


class _FakeTranscriptions:
    def __init__(self, fail_models=()):
        self.calls = []
        self.fail_models = set(fail_models)

    def create(self, model, file):
        self.calls.append((model, file))
        if model in self.fail_models:
            raise _ModelError(f"Error code: 404 - model {model} not found", 404)
        return SimpleNamespace(text="spoken words")


class _FakeClient:
    def __init__(self, fail_models=()):
        self.audio = SimpleNamespace(transcriptions=_FakeTranscriptions(fail_models))


def _run(body, fail_models=()):
    seen = {}
    client = _FakeClient(fail_models)

    class FakeAgent:
        def __init__(self, config):
            seen["config"] = config
            self.OpenAi = client

    original = model_module.Agent
    model_module.Agent = FakeAgent
    try:
        handler = object.__new__(api.Handler)
        out = []
        handler._json = lambda code, payload: out.append((code, payload))
        handler._transcribe(body)
        return out[0], client.audio.transcriptions.calls, seen
    finally:
        model_module.Agent = original


def main():
    checks = []
    audio = base64.b64encode(b"RIFF....WAVE").decode()
    provider = {
        "id": "groq",
        "protocol": "openai_chat",
        "base_url": "https://api.groq.com/openai/v1",
        "api_key": "test-key",
        "model": "openai/gpt-oss-20b",
    }

    (code, payload), calls, _ = _run({
        "provider": provider,
        "audio": audio,
        "mime": "audio/webm;codecs=opus",
        "filename": "quill-voice.webm",
    })
    checks.append((code == 200 and payload.get("text") == "spoken words", "Groq transcription succeeds"))
    checks.append((calls and calls[0][0] == "whisper-large-v3", "Groq uses whisper-large-v3, not the chat model"))
    checks.append((calls and calls[0][1] == ("quill-voice.webm", base64.b64decode(audio), "audio/webm"),
                   "codec parameters are stripped from the upload MIME"))

    openai_provider = {**provider, "id": "openai", "base_url": "https://api.openai.com/v1"}
    (code, payload), calls, _ = _run({
        "provider": openai_provider,
        "audio": audio,
        "mime": "audio/ogg",
        "filename": "quill-voice.ogg",
    }, fail_models={"whisper-1"})
    checks.append((code == 200 and payload.get("model") == "gpt-4o-mini-transcribe",
                   "OpenAI falls back to the next STT model on model-not-found"))
    checks.append(([c[0] for c in calls] == ["whisper-1", "gpt-4o-mini-transcribe"],
                   "fallback tried both candidate models in order"))
    checks.append((calls and calls[-1][1][0] == "quill-voice.ogg" and calls[-1][1][2] == "audio/ogg",
                   "OGG filename and MIME stay in step"))

    cli_body = {
        "provider": {**provider, "id": "codex", "protocol": "cli", "base_url": "codex exec"},
        "audio": audio,
    }
    (code, payload), calls, _ = _run(cli_body)
    checks.append((code == 400 and "OpenAI-compatible" in payload.get("error", "") and not calls,
                   "CLI provider is refused before any upstream request"))

    empty_body = {"provider": provider, "audio": ""}
    (code, payload), calls, _ = _run(empty_body)
    checks.append((code == 400 and payload.get("error") == "audio is required" and not calls,
                   "empty audio is rejected with a clear validation error"))

    for ok, name in checks:
        print(("PASS  " if ok else "FAIL  ") + name)
    passed = sum(1 for ok, _ in checks if ok)
    print(f"\n{'ALL PASS' if passed == len(checks) else 'FAILURES'}: {passed}/{len(checks)}")
    return 0 if passed == len(checks) else 1


if __name__ == "__main__":
    raise SystemExit(main())
