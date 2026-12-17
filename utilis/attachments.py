"""Helpers for parsing attachment blocks quoted into chat prompts.

The composer quotes a file as an `Attached file: ...` block ending in `--- end
of ... ---`. Intent detection must look at the reader's own request, not words
inside an attachment body (an attached report containing "write" or "budget"
used to flip routing and document-type inference). Attachments also carry a
complete heading outline in brackets when their body is truncated, so a
"use this chapter format" turn can actually see the whole structure.
"""

from __future__ import annotations

import re

OUTLINE_START = "=== QUILL DOCUMENT OUTLINE START ==="
OUTLINE_END = "=== QUILL DOCUMENT OUTLINE END ==="

_ATTACHMENT_BLOCK = re.compile(
    r"(?ms)^[ \t]*Attached file: ([^\n]*)\n(.*?)^[ \t]*--- end of [^\n]*---[ \t]*$"
)
_ATTACHMENT_LINE = re.compile(r"(?m)^[ \t]*Attached file: [^\n]*\(could not be read:[^\n]*\)[ \t]*$")
_OUTLINE_BLOCK = re.compile(
    r"(?ms)^[ \t]*" + re.escape(OUTLINE_START) + r"[ \t]*\n(.*?)\n[ \t]*" + re.escape(OUTLINE_END) + r"[ \t]*$"
)
_HEADING = re.compile(r"^[ \t]*(#{1,6})[ \t]+(.+?)[ \t]*#*[ \t]*$")
_IMAGE = re.compile(r"!\[[^\]]*\]\([^)]*\)")
_ATTACHED_SUMMARY_LINE = re.compile(r"(?m)^[ \t]*Attached: [^\n]+$")
_TEMPLATE_REQUEST = re.compile(
    r"(?:"
    r"\b(?:use|follow|apply|adopt|adapt|match|copy|mirror|keep|preserve|"
    r"rewrite|reformat|restructure|format)\b[^\n]{0,100}?"
    r"\b(?:format|formatting|structure|layout|template|outline|headings?|chapters?)\b"
    r"|\b(?:chapter|report|document|thesis|paper|essay|assignment)\s+"
    r"(?:format|formatting|structure|layout|template|outline)\b"
    r"|\b(?:same|this|that|attached|provided|sample|uploaded)\s+"
    r"(?:format|formatting|structure|layout|template|outline)\b"
    r")",
    re.IGNORECASE,
)


def split_attachments(text: str) -> list[tuple[str, str]]:
    """Every quoted attachment block as `(header, body)` pairs."""
    return [
        (match.group(1).strip(), match.group(2))
        for match in _ATTACHMENT_BLOCK.finditer(str(text or ""))
    ]


def strip_attachments(text: str) -> str:
    """Remove quoted attachment bodies, leaving the reader's own words."""
    value = _ATTACHMENT_BLOCK.sub("", str(text or ""))
    value = _ATTACHMENT_LINE.sub("", value)
    value = _ATTACHED_SUMMARY_LINE.sub("", value)
    value = re.sub(r"\n{3,}", "\n\n", value)
    return value.strip()


def _clean_heading(line: str) -> str:
    """One outline heading with image markdown and emphasis removed."""
    match = _HEADING.match(str(line or "").strip())
    if not match:
        return ""
    text = _IMAGE.sub("", match.group(2))
    text = re.sub(r"\*\*|__", "", text)
    text = re.sub(r"\s+", " ", text).strip()
    if not text:
        return ""
    return f"{match.group(1)} {text}"


def _outline_headings(outline: str) -> list[str]:
    return [
        cleaned
        for raw in str(outline or "").splitlines()
        if (cleaned := _clean_heading(raw))
    ]


def extract_attachment_outline(text: str) -> str:
    """The full heading outline carried by a truncated attachment, if any."""
    blocks = split_attachments(text)
    outlines = []
    for _name, body in blocks:
        match = _OUTLINE_BLOCK.search(body)
        if match and match.group(1).strip():
            cleaned = _outline_headings(match.group(1))
            if cleaned:
                outlines.append("\n".join(cleaned))
            continue
        # Backwards compatibility with prompts that have no explicit outline
        # fence: use the attachment's own markdown headings when there are at
        # least two (a body that was not truncated or an older client).
        headings = _outline_headings(body)
        if len(headings) >= 2:
            outlines.append("\n".join(headings))
    return "\n\n".join(outlines).strip()


def is_template_request(text: str) -> bool:
    """True when the reader asks to use a supplied document format/structure."""
    request = strip_attachments(text)
    return bool(request) and bool(_TEMPLATE_REQUEST.search(request))
