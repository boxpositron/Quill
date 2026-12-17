"""A "use this document's chapter format" request must use its complete outline.

The attached document's body is truncated to fit the context budget, so the
composer keeps a full heading outline in the prompt. Routing must read the
reader's own request rather than words inside the attached body, the template
intent must win over the generic FORMAT shortcut, and the rewrite must use the
template headings verbatim instead of inventing a proposal outline.
"""

import os
import re
import sys
import types

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

import api
from components import orchestrator as O
from components.orchestrator import Task, infer_document_type
from utilis.attachments import (
    OUTLINE_END,
    OUTLINE_START,
    extract_attachment_outline,
    is_template_request,
    strip_attachments,
)

RESULTS = []

OUTLINE = "\n".join([
    "# CHAPTER ONE – INTRODUCTION",
    "## 1.1 BACKGROUND OF REPORT",
    "### Bridging the Theory–Paper Gap",
    "# CHAPTER TWO – LITERATURE REVIEW",
    "## 2.1 URBAN LIFESTYLE SUSTAINABILITY",
])

ATTACHMENT_MESSAGE = f"""can u use the chapter format used here

Attached file: MY SWEP REPORT - MIJI CALEB.docx (body truncated to fit the context budget; full heading outline included below)

{OUTLINE_START}
{OUTLINE}
{OUTLINE_END}

**A TECHNICAL REPORT ON THE STUDENT WORK EXPERIENCE PROGRAMME**
We should write about the budget proposal for a report.
--- end of MY SWEP REPORT - MIJI CALEB.docx ---"""

OLD_DRAFT = (
    "# Summary\n\n"
    "Urban lifestyle sustainability needs lower household energy use and better public transport in the district. "
    "The pilot retrofit cut household electricity use by fifteen percent in 45 blocks. "
) * 3


def check(name, cond, detail=""):
    RESULTS.append(bool(cond))
    print(("PASS  " if cond else "FAIL  ") + name + ("" if cond else f"   [{detail}]"))


class _AttachmentHelpers:
    pass


def _check_helpers():
    check("the reader's words are separated from the attachment body",
          strip_attachments(ATTACHMENT_MESSAGE) == "can u use the chapter format used here",
          strip_attachments(ATTACHMENT_MESSAGE))
    check("the complete heading outline is extracted",
          extract_attachment_outline(ATTACHMENT_MESSAGE) == OUTLINE,
          extract_attachment_outline(ATTACHMENT_MESSAGE))
    check("a format request is recognised",
          is_template_request(ATTACHMENT_MESSAGE))
    check("a generic format-this request is not a template request",
          not is_template_request("can u format this document please"))
    check("an attachment with no request text is not a template request",
          not is_template_request(
              "Attached file: sample.docx (truncated)\n"
              "Use this format for the report.\n"
              "--- end of sample.docx ---"
          ))
    check("document type inference ignores the attachment body",
          infer_document_type(
              "write a report on green roofs\n\n"
              "Attached file: sample.docx (truncated)\n"
              "A budget proposal and timeline for a thesis.\n"
              "--- end of sample.docx ---"
          ) == "report")
    check("the attachment body cannot supply the document type on its own",
          infer_document_type(
              "write something on green roofs\n\n"
              "Attached file: sample.docx (truncated)\n"
              "A budget proposal and timeline for a thesis.\n"
              "--- end of sample.docx ---"
          ) == "")
    image_outline = "\n".join([
        "# REPORT", "### ![](data:image/jpeg;base64,AAAA)", "## Methods",
    ])
    image_message = (
        "use this report format\n\n"
        "Attached file: sample.docx (body truncated)\n\n"
        f"{OUTLINE_START}\n{image_outline}\n{OUTLINE_END}\n\n"
        "Body text.\n--- end of sample.docx ---"
    )
    check("an image-only heading line is dropped from the outline",
          extract_attachment_outline(image_message) == "# REPORT\n## Methods",
          extract_attachment_outline(image_message))


class _RouteStub:
    def __init__(self, payload):
        self.payload = payload
        self.calls = []
        self.prompts = []
        self.kwargs = []
        self.seen_document_ids = []
        self.database = types.SimpleNamespace(
            set=lambda *a, **k: None,
            list_keys=lambda: [],
            get=lambda *a, **k: {},
            delete=lambda *a, **k: None,
        )

    def TemplateRewrite(self, prompt, document_id="", **kwargs):
        self.calls.append("TemplateRewrite")
        self.prompts.append(prompt)
        self.kwargs.append(kwargs)
        self.seen_document_ids.append(document_id)
        return self.payload

    def Write(self, prompt, document_id="", **kwargs):
        self.calls.append("Write")
        self.prompts.append(prompt)
        self.kwargs.append(kwargs)
        self.seen_document_ids.append(document_id)
        return self.payload

    def ReWrite(self, prompt, document_id="", **kwargs):
        self.calls.append("ReWrite")
        self.prompts.append(prompt)
        self.kwargs.append(kwargs)
        self.seen_document_ids.append(document_id)
        return self.payload

    def Format(self, prompt, document_id="", **kwargs):
        self.calls.append("Format")
        self.prompts.append(prompt)
        self.seen_document_ids.append(document_id)
        return self.payload


def _check_routing():
    from utilis.documentparser import DocumentParser
    from utilis.model import Agent

    stub = _RouteStub({
        "markdown": "# CHAPTER ONE – INTRODUCTION\n\nProse.",
        "write_gate": {"written": 1, "placeholder": 0},
    })

    class _Router:
        def __init__(self, provider):
            self.task_executor = stub

    saved_route = api.TaskRouter
    saved_parse = DocumentParser.parse_text
    saved_nous = Agent.Nous
    api.TaskRouter = _Router
    DocumentParser.parse_text = lambda self, text, name="chat-draft.md", persist=False: {
        "unique_id": "REPLACED", "title": name, "markdown": text, "sections": [],
    }
    Agent.Nous = lambda self, prompt: (_ for _ in ()).throw(
        AssertionError("a template request must not need the task classifier")
    )
    try:
        answer = api._route_chat_turn(
            {"api_key": "sk-test", "base_url": "https://example.test/v1"},
            [("user", ATTACHMENT_MESSAGE)],
            OLD_DRAFT,
        )
    finally:
        api.TaskRouter = saved_route
        DocumentParser.parse_text = saved_parse
        Agent.Nous = saved_nous

    check("the template turn reaches TemplateRewrite",
          stub.calls == ["TemplateRewrite"], repr(stub.calls))
    check("the optimizer receives only the reader's request, not the attachment body",
          stub.prompts == ["can u use the chapter format used here"], repr(stub.prompts))
    check("the full outline is passed to the rewrite",
          stub.kwargs and stub.kwargs[0].get("template_outline") == OUTLINE,
          repr(stub.kwargs))
    check("the reply is a written REWRITE",
          answer.get("task") == "REWRITE" and answer.get("wrote_document") is True,
          repr(answer))


class _FakeDb:
    def __init__(self, doc):
        self.rows = {"doc1": doc, "written:doc1": {}}
        self.saved = {}

    def get(self, key):
        return self.rows.get(key)

    def set(self, key, value):
        self.saved[key] = value


class _TemplateModel:
    protocol = "test"
    _model = "test-model"

    def __init__(self):
        self.prompts = []

    def Quill(self, prompt, temperature=None):
        self.prompts.append(prompt)
        title = prompt.split("SECTION TITLE:", 1)[-1].splitlines()[0].strip()
        return (
            f"{title} shows urban lifestyle sustainability needs lower household energy use "
            "and better public transport in the district. The pilot retrofit cut household "
            "electricity use by fifteen percent in 45 blocks."
        )


class _FakeEmbedder:
    def embed(self, texts, batch_size=32):
        return [[1.0, 0.0] for _ in texts]

    def embed_one(self, text):
        return [1.0, 0.0]


def _check_rewrite():
    from components import writingEngine as WE

    old = (O.Humanizer, O.PlagiarismEngine)
    saved_embedder = WE.Embedder._instance
    O.Humanizer = lambda agent: types.SimpleNamespace(run=lambda text, h=None: (text, None))
    O.PlagiarismEngine = lambda agent=None: types.SimpleNamespace(
        run=lambda text, sources=None, unique_id=None: {"score": 90, "verdict": "clean"}
    )
    WE.Embedder._instance = _FakeEmbedder()
    try:
        task = Task.__new__(Task)
        task.database = _FakeDb({"unique_id": "doc1", "title": "Summary", "markdown": OLD_DRAFT})
        model = _TemplateModel()
        task.agent = model
        result = task.TemplateRewrite(
            "can u use the chapter format used here", "doc1",
            template_outline=OUTLINE,
        )
    finally:
        (O.Humanizer, O.PlagiarismEngine) = old
        WE.Embedder._instance = saved_embedder

    markdown = str(result.get("markdown") or "")
    found = re.findall(r"^#{1,6}\s+(.+)$", markdown, flags=re.M)
    expected = ["CHAPTER ONE – INTRODUCTION", "1.1 BACKGROUND OF REPORT",
                "Bridging the Theory–Paper Gap", "CHAPTER TWO – LITERATURE REVIEW",
                "2.1 URBAN LIFESTYLE SUSTAINABILITY"]
    check("the rewrite succeeds", not result.get("error") and bool(markdown), repr(result.get("error")))
    check("the rewrite reproduces the template headings in order",
          found == expected, repr(found))
    check("the template style drives the writer",
          any("USE THE SUPPLIED TEMPLATE OUTLINE" in prompt for prompt in model.prompts))
    check("no generic proposal type rule replaces the template",
          not any("DOCUMENT TYPE — PROPOSAL" in prompt for prompt in model.prompts))
    check("the payload records the template source structure",
          result.get("source_structure") == expected, repr(result.get("source_structure")))
    check("the existing draft's evidence is not replaced by placeholders",
          "INSUFFICIENT EVIDENCE" not in markdown, markdown[:300])
    saved = task.database.saved.get("written:doc1") or {}
    check("the rewritten document is persisted", saved.get("markdown") == markdown)


def main() -> int:
    _check_helpers()
    _check_routing()
    _check_rewrite()
    passed = sum(RESULTS)
    print(f"\n{'ALL PASS' if passed == len(RESULTS) else 'FAILURES'}: {passed}/{len(RESULTS)}")
    return 0 if passed == len(RESULTS) else 1


if __name__ == "__main__":
    raise SystemExit(main())
