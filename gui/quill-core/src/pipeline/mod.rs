//! The assistant's chat routing, in Rust: `api.py`'s `_route_chat_turn` and the tasks of
//! `_chat_dispatch` that need a model call and nothing else.
//!
//! [`route_turn`] reads a turn the way the sidecar did: a template request, an edit of the
//! open draft, a question about it, a forced task, or the classifier's verdict. When the
//! task it lands on can be answered here it answers, emitting the events the sidecar's
//! `/chat/stream` sent and returning the same reply; otherwise it names the task for the
//! caller to hand to the sidecar, so a turn is classified exactly once.
//!
//! Answered here: SMALLTALK, EXPLAIN (over the open draft), SEARCH (inside the open draft,
//! `components/documentSearch.py`) and FORMAT (the edit of the open draft).
//!
//! Handed off, with the dependency that forces it:
//! * WRITE, and REWRITE and CRITIQUE (which write the draft first; a template rewrite runs
//!   the section writer): long-form generation (`writingEngine`), web research and
//!   embeddings.
//! * RESEARCH: `researchEngine` (search, crawling).
//! * SURVEY (a forced WRITE in survey mode): the same writer, plus the concept engine's
//!   embeddings.
//! * EXPLAIN with no draft: it falls back to `ResearchEngine`.
//!
//! The draft is only ever a string here. The sidecar parked it in a throwaway `chat:` row
//! and deleted the row afterwards; nothing of that exists to leave behind.

mod attachments;
mod intent;
mod pattern;
mod search;
mod tasks;
mod text;

#[cfg(test)]
mod tests;

use std::time::Instant;

use serde_json::{json, Value};

pub use self::attachments::{extract_attachment_outline, is_template_request};
use self::intent::{
    has_substantive_draft, is_document_question, is_document_transform_request,
    is_new_work_request, normalize_task_type,
};
pub use self::intent::{is_document_edit_request, is_format_request};
use self::tasks::Model;
use crate::assist::head;
use crate::chat::{ChatOptions, ChatReply, ChatTurn, ResolvedProvider};
use crate::doctype::strip_attachments;
use crate::error::{AppError, AppResult};

/// How a turn ended.
pub enum Turn {
    /// Answered here, in the reply the sidecar's `reply` event carried.
    Answered(ChatReply),
    /// A task this module does not run. `task` is the value to put in the sidecar request's
    /// `task` field (`WRITE`, `REWRITE`, `CRITIQUE`, `RESEARCH`, `EXPLAIN` or `SURVEY`), so
    /// the sidecar skips classification and runs exactly this.
    HandOff { task: String },
}

/// The event channel and the live turn's bookkeeping behind it.
struct Emitter<'a> {
    emit: &'a mut (dyn FnMut(&str, Value) + Send),
    turn_id: String,
    started: Instant,
    /// The last stage label, so a retry that re-enters the same engine is not listed twice.
    last_stage: String,
}

impl Emitter<'_> {
    fn elapsed(&self) -> f64 {
        (self.started.elapsed().as_secs_f64() * 100.0).round() / 100.0
    }

    /// A `stage` event, as `stream_chat` forwards it to `quill://chat-stage`.
    fn stage(&mut self, step: &str, source: &str, took: f64) {
        if step == self.last_stage {
            return;
        }
        self.last_stage = step.to_string();
        let payload = json!({
            "step": step,
            "source": source,
            "took": (took * 1000.0).round() / 1000.0,
            "data": null,
            "t": self.elapsed(),
        });
        self.send("quill://chat-stage", payload);
    }

    fn send(&mut self, channel: &str, mut payload: Value) {
        if !self.turn_id.is_empty() {
            payload["turnId"] = Value::String(self.turn_id.clone());
        }
        (self.emit)(channel, payload);
    }

    /// A `draft` event: the document so far, as `stream_chat` forwards it to
    /// `quill://chat-draft`.
    fn draft(&mut self, markdown: &str, task: &str) {
        if markdown.trim().is_empty() {
            return;
        }
        self.send(
            "quill://chat-draft",
            json!({ "markdown": markdown, "task": task }),
        );
    }
}

/// What a turn asks for besides its messages, after the sidecar's own defaulting
/// (`_concept_mode`, `str(body.get(..) or default)`).
///
/// `concept_mode`, `natural_voice`, `writing_profile` and `document_type` shape only the
/// writer, which stays in the sidecar, so they are not read here: the caller keeps them in
/// the request it hands the turn to. The sidecar's `research_mode` flag has no field in
/// [`ChatOptions`] (no client sends it); `task: Some("research")` is the same request.
struct Request {
    token_saving: bool,
    variant: String,
    forced_task: String,
}

fn non_blank(value: &Option<String>, default: &str) -> String {
    value
        .as_deref()
        .filter(|v| !v.is_empty())
        .unwrap_or(default)
        .to_string()
}

impl Request {
    fn from(options: &ChatOptions) -> Request {
        Request {
            token_saving: options.token_saving.unwrap_or(false),
            variant: non_blank(&options.variant, "balanced"),
            forced_task: non_blank(&options.task, "auto"),
        }
    }
}

/// `_VARIANT_INSTRUCTIONS`.
fn variant_instruction(variant: &str) -> &'static str {
    match variant.to_lowercase().as_str() {
        "fast" => "\n\nEFFORT: fast. Give the shortest answer that is still complete; prefer a tight list over a long essay and skip optional context.",
        "deep" => "\n\nEFFORT: deep. Think the problem through before answering, check the draft for specifics, and write the fuller version where it adds evidence.",
        _ => "",
    }
}

/// The transcript the way `/chat/stream` read it: every message with its role (`user` when
/// blank) and its text trimmed, those with no text dropped.
fn transcript(messages: &[ChatTurn]) -> AppResult<Vec<(String, String)>> {
    if messages.is_empty() {
        return Err(AppError::Other("messages must be a non-empty list".into()));
    }
    let turns: Vec<(String, String)> = messages
        .iter()
        .filter_map(|turn| {
            let text = turn.content.trim();
            let role = if turn.role.is_empty() {
                "user"
            } else {
                &turn.role
            };
            (!text.is_empty()).then(|| (role.to_string(), text.to_string()))
        })
        .collect();
    if turns.is_empty() {
        return Err(AppError::Other("messages contained no text".into()));
    }
    Ok(turns)
}

/// Routes one assistant turn: answers it when its task needs only a model call, and names
/// the task for the sidecar when it does not.
///
/// `draft` is the open document's text. `emit` receives the events the sidecar streamed, on
/// the channels `chat::stream_chat` forwards them to (`quill://chat-stage`,
/// `quill://chat-draft`) and with the same payloads, except that they carry no `turnId`:
/// use [`route_turn_tagged`] to have each event tagged with the turn's id, as `stream_chat`
/// does.
pub async fn route_turn(
    provider: &ResolvedProvider,
    messages: &[ChatTurn],
    draft: &str,
    options: &ChatOptions,
    emit: &mut (dyn FnMut(&str, Value) + Send),
) -> AppResult<Turn> {
    route_turn_tagged("", provider, messages, draft, options, emit).await
}

/// [`route_turn`], with every emitted event carrying `"turnId": turn_id` as `stream_chat`'s
/// do (an empty id leaves the key out).
pub async fn route_turn_tagged(
    turn_id: &str,
    provider: &ResolvedProvider,
    messages: &[ChatTurn],
    draft: &str,
    options: &ChatOptions,
    emit: &mut (dyn FnMut(&str, Value) + Send),
) -> AppResult<Turn> {
    let transcript = transcript(messages)?;
    let request = Request::from(options);
    let mut out = Emitter {
        emit,
        turn_id: turn_id.to_string(),
        started: Instant::now(),
        last_stage: String::new(),
    };
    let model = Model {
        provider,
        max_tokens: request.token_saving.then_some(900),
    };
    route(&model, &request, &transcript, draft.trim(), &mut out).await
}

/// `_route_chat_turn`.
async fn route(
    model: &Model<'_>,
    request: &Request,
    transcript: &[(String, String)],
    draft: &str,
    out: &mut Emitter<'_>,
) -> AppResult<Turn> {
    let (_, raw_question) = transcript.last().expect("a transcript has a last turn");
    let question = raw_question.as_str();
    // Intent and document-type checks read the reader's own request, not the body of an
    // attached document.
    let request_text = strip_attachments(question);
    let request_text = request_text.trim();
    let template_outline = extract_attachment_outline(question);
    let template_intent = !template_outline.is_empty() && is_template_request(question);
    let history = transcript[..transcript.len() - 1]
        .iter()
        .filter_map(|(role, text)| {
            let cleaned = strip_attachments(text);
            let cleaned = cleaned.trim();
            (!cleaned.is_empty()).then(|| format!("{role}: {cleaned}"))
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut task = if history.is_empty() {
        question.to_string()
    } else {
        format!("{history}\n\nuser: {question}")
    };
    let clean_task = if history.is_empty() {
        request_text.to_string()
    } else {
        format!("{history}\n\nuser: {request_text}")
    };
    let draft_has_text = has_substantive_draft(draft);

    if template_intent {
        let target = if is_new_work_request(request_text) || !draft_has_text {
            "WRITE"
        } else {
            "REWRITE"
        };
        return dispatch(model, out, target, &task, draft, question).await;
    }

    // A format or rewrite request is an edit of the open draft, not a new subject, and a
    // question about the draft is not a request for a new one. Both are settled before
    // classification, which has read each of them as a request to write.
    if draft_has_text && is_document_transform_request(request_text) {
        return dispatch(model, out, "FORMAT", &task, draft, question).await;
    }
    if draft_has_text && is_document_question(request_text) {
        return dispatch(model, out, "SEARCH", &task, draft, question).await;
    }

    let mut draft = draft;
    if request.token_saving {
        // A budget, not a different assistant: it caps the answer and asks for the short
        // version. The draft is trimmed after the intent checks, because Search and Format
        // read the whole document and neither sends it to the model wholesale.
        draft = head(draft, 6000);
        task.push_str("\n\n[Token-saving mode: answer concisely, do not repeat the draft.]");
    }
    task.push_str(variant_instruction(&request.variant));

    let mut forced = request.forced_task.trim().to_lowercase();
    if forced == "search" {
        if draft_has_text {
            return dispatch(model, out, "SEARCH", &task, draft, question).await;
        }
        // No draft to search: fall back to web research rather than refusing.
        forced = "research".into();
    }
    if forced == "survey" {
        return Ok(Turn::HandOff {
            task: "SURVEY".into(),
        });
    }
    if matches!(
        forced.as_str(),
        "write" | "rewrite" | "research" | "critique" | "explain"
    ) {
        return dispatch(model, out, &forced.to_uppercase(), &task, draft, question).await;
    }

    let label = tasks::classify(model, out, &clean_task).await?;
    let task_type = normalize_task_type(&label, request_text, draft_has_text, draft_has_text);
    dispatch(model, out, task_type, &task, draft, question).await
}

/// `_chat_dispatch`, for the tasks that run here. The rest are named for the sidecar.
async fn dispatch(
    model: &Model<'_>,
    out: &mut Emitter<'_>,
    task_type: &str,
    task: &str,
    draft: &str,
    question: &str,
) -> AppResult<Turn> {
    let answer = match task_type {
        "SMALLTALK" => tasks::small_talk(model, task).await?,
        "EXPLAIN" if !draft.trim().is_empty() => tasks::explain(model, question, draft).await?,
        "SEARCH" => tasks::search(model, question, draft).await?,
        "FORMAT" => {
            let formatted = tasks::format(model, out, question, draft).await?;
            return Ok(Turn::Answered(format_reply(formatted)?));
        }
        other => {
            return Ok(Turn::HandOff {
                task: other.to_string(),
            })
        }
    };
    Ok(Turn::Answered(reply(task_type, answer, false)))
}

/// The reply of a turn answered here, in the shape `/chat/stream`'s `reply` event carried.
fn reply(task: &str, text: String, wrote_document: bool) -> ChatReply {
    ChatReply {
        reply: text,
        transport: "native".into(),
        task: task.to_string(),
        sources: Vec::new(),
        wrote_document,
        questions: Vec::new(),
    }
}

/// `_normalise_chat_answer` for FORMAT: a provider failure must never be stored as prose,
/// and a halt stub is not the reader's document.
fn format_reply(markdown: String) -> AppResult<ChatReply> {
    let failure = markdown.starts_with("still failing after")
        || markdown.starts_with("OpenRouter needs")
        || markdown
            .strip_prefix("Error code: ")
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    if failure {
        return Err(AppError::Other(markdown));
    }
    let halted = markdown.trim_start().starts_with("# Generation Halted")
        || markdown.contains("THIS RUN PRODUCED NO CONTENT");
    Ok(reply("FORMAT", markdown, !halted))
}
