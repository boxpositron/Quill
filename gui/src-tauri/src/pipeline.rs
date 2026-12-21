//! Client and supervisor for the Python pipeline API (`api.py`).
//!
//! The app starts a run over HTTP and listens to a server-sent event stream for
//! progress. Runs take 400-1400s, so the events are the point: a spinner for
//! twenty minutes tells the reader nothing, while per-section verdicts show the
//! document taking shape.
//!
//! Whether the server is up at all is `sidecar.rs`'s problem; this module owns
//! the three commands that drive it and the status the webview renders, because
//! a pipeline the reader did not start by hand must still be startable,
//! stoppable and describable from the UI.
//!
//! `Offline` is reused for "the pipeline service is not running" because it is
//! the same expectation as an absent sync server: Quill is local-first, and a
//! missing sidecar must degrade rather than raise something the reader must
//! dismiss. A sidecar that is down is normal in development, not a fault.

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use tauri::{Emitter, Manager, State};

use crate::error::{AppError, AppResult};
use crate::sidecar;
use quill_core::chat::{
    self, base_url, map_transport, refused, resolve_provider, sse_field, ChatOptions, ChatReply,
    ChatTurn, ResolvedProvider, SseField,
};

pub use crate::sidecar::Supervisor;

const STATUS_EVENT: &str = "quill://pipeline-status";

pub use quill_core::sidecar::PipelineStatus;
use quill_core::sidecar::{stopped, FAILED, READY};

#[tauri::command]
pub async fn pipeline_status(state: State<'_, Supervisor>) -> AppResult<PipelineStatus> {
    Ok(sidecar::status(&state).await)
}

/// Today's token usage per model, straight from the sidecar's `/usage`.
///
/// The Settings usage table needs the sidecar's own count -- it records what
/// every call reported or was estimated at -- and the webview must never talk
/// to the sidecar without going through this process.
#[tauri::command]
pub async fn usage_stats() -> AppResult<serde_json::Value> {
    chat::usage_stats().await
}

/// The environment checks the Settings page shows.
///
/// Answered by the sidecar rather than by this process on purpose: the sidecar
/// is the thing that reads `QUILL_SEARXNG_URL` and owns the ledger, and an
/// AppImage launched from a file manager inherits a different environment from
/// the shell that built it. Asking the process that will actually run the work
/// is the only way this report can be true.
#[tauri::command]
pub async fn system_status() -> AppResult<serde_json::Value> {
    chat::system_status().await
}

/// Start the sidecar, or adopt the one already running.
///
/// Idempotent by contract: the webview calls this on mount and again after a
/// reload, and a second server would do nothing but fail to bind the port.
#[tauri::command]
pub async fn pipeline_start(
    app: tauri::AppHandle,
    state: State<'_, Supervisor>,
) -> AppResult<PipelineStatus> {
    configure_bundled(&app)?;
    let base = base_url();
    let status = match state.start(&base).await {
        Ok(()) => {
            tracing::info!("the pipeline sidecar is ready at {base}");
            PipelineStatus {
                state: READY.to_string(),
                detail: format!("the pipeline is serving {base}"),
            }
        }
        Err(reason) => {
            tracing::warn!(%reason, "the pipeline sidecar did not come up");
            PipelineStatus {
                state: FAILED.to_string(),
                detail: reason,
            }
        }
    };
    Ok(emit(&app, status))
}

#[tauri::command]
pub async fn pipeline_stop(
    app: tauri::AppHandle,
    state: State<'_, Supervisor>,
) -> AppResult<PipelineStatus> {
    state.shutdown().await;
    tracing::info!("pipeline sidecar stopped");
    Ok(emit(&app, stopped()))
}

/// Reap the sidecar as the app exits. Called from `RunEvent::Exit`, which Tauri
/// emits while its runtime is still up, so awaiting the kill is safe here.
pub fn stop_on_exit(app: &tauri::AppHandle) {
    let supervisor = app.state::<Supervisor>();
    tauri::async_runtime::block_on(supervisor.shutdown());
}

/// Every transition is broadcast, not only the one the caller asked for: the
/// sidecar can stop on its own, and a webview that missed the command's reply
/// still has to learn about it.
fn emit(app: &tauri::AppHandle, status: PipelineStatus) -> PipelineStatus {
    if let Err(err) = app.emit(STATUS_EVENT, &status) {
        tracing::warn!(%err, "the pipeline status event could not be emitted");
    }
    status
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunSnapshot {
    pub id: String,
    pub status: String,
    pub prompt: String,
    #[serde(default)]
    pub document_id: String,
    #[serde(default)]
    pub concept_mode: String,
    #[serde(default)]
    pub elapsed: f64,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub written: Option<u32>,
    #[serde(default)]
    pub placeholders: Option<u32>,
    #[serde(default)]
    pub session_name: String,
    #[serde(default)]
    pub event_count: u32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StartedRun {
    pub run_id: String,
    pub status: String,
    pub events: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ApiHealth {
    pub ok: bool,
    pub runs: u32,
    pub searxng: String,
    pub gap_research: bool,
}

/// One SSE record, forwarded to the webview as a `quill://run-event` event.
#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunEvent {
    pub run_id: String,
    pub seq: u32,
    pub event: String,
    #[serde(default)]
    pub t: f64,
    #[serde(default)]
    pub data: serde_json::Value,
}

#[tauri::command]
pub async fn api_health() -> AppResult<ApiHealth> {
    let res = reqwest::get(format!("{}/health", base_url()))
        .await
        .map_err(map_transport)?;
    res.json::<ApiHealth>().await.map_err(map_transport)
}

/// The `POST /runs` body.
///
/// `skip_serializing_if` is load-bearing: an absent optional must be *omitted*,
/// never sent as `null`. `api.py` reads these with `str(body.get("x") or "")`, so
/// `null` happens to behave the same there today -- which is the trap. The bytes
/// are a contract other consumers may already depend on.
#[derive(Serialize)]
struct RunRequest<'a> {
    prompt: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    document_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    session_name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    concept_mode: Option<&'a str>,
    provider: ResolvedProvider,
}

/// Builds the `POST /runs` body from the four IPC parameters.
///
/// Split out of `api_start_run` so the serialisation is testable without a
/// sidecar: it used to be reachable only by starting a real run against a real
/// server, which meant the wire format had no test at all. The parameters stay
/// four because `gui/src/platform/store.js` sends them by that name over the
/// Tauri IPC boundary; grouping them into a struct would break that contract
/// with the webview to save nothing.
fn run_request_body<'a>(
    prompt: &'a str,
    document_id: Option<&'a str>,
    session_name: Option<&'a str>,
    concept_mode: Option<&'a str>,
    provider: ResolvedProvider,
) -> RunRequest<'a> {
    RunRequest {
        prompt,
        document_id,
        session_name,
        concept_mode,
        provider,
    }
}

/// Answers one assistant turn, sidecar first.
///
/// The sidecar goes first because it can ground an answer in the pipeline's own
/// research. When it is not running, the same request goes straight to the
/// provider from here -- the key is already in hand, so refusing to answer
/// because a local helper process is down would be a worse failure than a
/// slightly less informed answer.
///
/// Falling back happens only when the sidecar is *unreachable*. A sidecar that
/// answered with a refusal has already decided the turn failed, and re-asking
/// the provider directly would replace that reason with an ungrounded answer --
/// the exact silent success this path exists to stop.
/// Start the sidecar unless it is already answering.
///
/// Chat is the one path that can be reached without the old thesis-run card, so
/// it is also the one that must not silently fall through to the direct provider
/// just because nobody remembered to press Start. A missing or broken sidecar is
/// still allowed to fall back; this only gives it the chance to be used.
pub async fn ensure_started(app: &tauri::AppHandle) -> Result<(), String> {
    let data = app_data(app).map_err(|err| err.to_string())?;
    sidecar::ensure_started(&app.state::<Supervisor>(), &data).await
}

/// Point a packaged run at its bundled sidecar and the app-data workspace.
fn configure_bundled(app: &tauri::AppHandle) -> AppResult<()> {
    sidecar::configure_bundled(&app_data(app)?)
}

fn app_data(app: &tauri::AppHandle) -> AppResult<std::path::PathBuf> {
    app.path()
        .app_data_dir()
        .map_err(|err| AppError::Other(format!("cannot resolve the app data directory: {err}")))
}

/// Converts one imported file through MarkItDown in the sidecar.
///
/// PDF is the format that needs it: MarkItDown's PDF path uses pdfplumber to
/// keep tables and headings, while the Rust fallback can only read a flat text
/// layer. The command falls back to `import.rs` when the sidecar is absent or
/// too old to know `/convert`.
pub async fn convert_with_sidecar(app: &tauri::AppHandle, path: &str) -> Result<String, String> {
    let _ = ensure_started(app).await;
    chat::convert_document(path).await
}

/// One short inline continuation. Failure is an empty string, not an error:
/// ghost text is an optional assist and must never interrupt typing.
#[tauri::command]
pub async fn api_complete(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    before: String,
    after: Option<String>,
) -> AppResult<String> {
    if !chat::completion_worth_asking(&before) {
        return Ok(String::new());
    }
    let _ = ensure_started(&app).await;
    chat::complete_text(&state.pool, &before, &after.unwrap_or_default()).await
}

/// Build a local writing profile from the reader's own documents.
#[tauri::command]
pub async fn api_profile(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    texts: Vec<String>,
) -> AppResult<serde_json::Value> {
    if texts.is_empty() {
        return Err(AppError::Validation("no documents to profile".into()));
    }
    let _ = ensure_started(&app).await;
    let _ = state;
    chat::profile(&texts).await
}

/// The document-type rule and writing profile a request resolves to.
///
/// The inspector shows exactly these strings and nothing more. They are the
/// configuration a turn carries, not the rendered system prompt, so no provider
/// key or hidden instruction can leak through this route.
#[tauri::command]
pub async fn api_prompt(
    app: tauri::AppHandle,
    prompt: String,
    document_type: Option<String>,
    kind: Option<String>,
    writing_profile: Option<String>,
) -> AppResult<serde_json::Value> {
    let _ = ensure_started(&app).await;
    chat::prompt_info(
        &prompt,
        &document_type.unwrap_or_else(|| "auto".into()),
        &kind.unwrap_or_default(),
        &writing_profile.unwrap_or_default(),
    )
    .await
}

/// What the assistant understood the request to be about, and its terms.
#[tauri::command]
pub async fn api_concept(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    prompt: String,
    draft: Option<String>,
) -> AppResult<serde_json::Value> {
    if !prompt.trim().is_empty() {
        let _ = ensure_started(&app).await;
    }
    chat::concept(&state.pool, &prompt, &draft.unwrap_or_default()).await
}

/// Transcribe one short voice recording.
#[tauri::command]
pub async fn api_transcribe(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    audio: String,
    mime: Option<String>,
    filename: Option<String>,
) -> AppResult<serde_json::Value> {
    if audio.trim().is_empty() {
        return Err(AppError::Validation("no audio to transcribe".into()));
    }
    if let Err(reason) = ensure_started(&app).await {
        return Err(AppError::Other(format!(
            "the local writing service could not start, so the voice note was not transcribed: {reason}"
        )));
    }
    chat::transcribe(
        &state.pool,
        &audio,
        &mime.unwrap_or_else(|| "audio/webm".into()),
        &filename.unwrap_or_else(|| "recording.webm".into()),
    )
    .await
}

/// Stop waiting on one chat turn. The sidecar ends the stream and drops the
/// late reply; the worker thread may still finish its current provider call.
#[tauri::command]
pub async fn api_cancel_chat(turn_id: String) -> AppResult<()> {
    chat::post_chat_control(&turn_id, "cancel").await
}

/// Pause the running chat turn at its next safe checkpoint. The sidecar keeps
/// the writer's completed sections in memory; play resumes from there.
#[tauri::command]
pub async fn api_pause_chat(turn_id: String) -> AppResult<()> {
    chat::post_chat_control(&turn_id, "pause").await
}

/// Resume a paused or error-holding chat turn from where it stopped.
#[tauri::command]
pub async fn api_resume_chat(turn_id: String) -> AppResult<()> {
    chat::post_chat_control(&turn_id, "resume").await
}

/// Resolve citations and search open indexes for copied passages.
#[tauri::command]
pub async fn api_verify(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    text: String,
) -> AppResult<serde_json::Value> {
    let _ = state;
    if chat::long_enough_to_check(&text) {
        let _ = ensure_started(&app).await;
    }
    chat::verify(&text).await
}

/// Audit each claim in the draft against the document's stored passages.
#[tauri::command]
pub async fn api_audit(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    text: String,
    document_id: Option<String>,
) -> AppResult<serde_json::Value> {
    let _ = state;
    if chat::long_enough_to_check(&text) {
        let _ = ensure_started(&app).await;
    }
    chat::audit(&text, &document_id.unwrap_or_default()).await
}

/// A small clarifying questionnaire, returned as JSON the panel can render.
#[tauri::command]
pub async fn api_questionnaire(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    messages: Vec<ChatTurn>,
    draft: Option<String>,
    token_saving: Option<bool>,
) -> AppResult<serde_json::Value> {
    if !messages.is_empty() {
        let _ = ensure_started(&app).await;
    }
    chat::questionnaire(
        &state.pool,
        &messages,
        &draft.unwrap_or_default(),
        token_saving.unwrap_or(false),
    )
    .await
}

// The command signature mirrors the JS call one field at a time; grouping it
// into a struct would only move the same argument list behind `serde`.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn api_chat(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    messages: Vec<ChatTurn>,
    draft: Option<String>,
    concept_mode: Option<String>,
    variant: Option<String>,
    token_saving: Option<bool>,
    natural_voice: Option<bool>,
    writing_profile: Option<String>,
    task: Option<String>,
    document_type: Option<String>,
) -> AppResult<ChatReply> {
    if messages.is_empty() {
        return Err(AppError::Validation("no messages to answer".into()));
    }
    let _ = ensure_started(&app).await;
    let provider = resolve_provider(&state.pool).await?;
    let options = ChatOptions {
        draft,
        concept_mode,
        variant,
        token_saving,
        natural_voice,
        writing_profile,
        task,
        document_type,
    };
    let payload = chat::chat_payload(provider, &messages, options);

    chat::chat_via_sidecar_or_direct(&payload).await
}

/// Answers one assistant turn, reporting each stage to the webview as it runs.
///
/// `/chat` answers once, at the end. That is enough for the text and useless for
/// the wait: for as long as it takes, the panel knows only that something is
/// happening. This posts to `/chat/stream`, which emits the same reply plus the
/// stages the engine was already logging, and forwards each one as
/// `quill://chat-stage` tagged with the turn that asked.
///
/// The tag is not decoration. Turns are not serialised -- a reader can ask a
/// second question while the first is answering -- and every turn's events land
/// on the same channel, so without it one turn's progress would render inside
/// another's bubble.
///
/// A sidecar too old to know `/chat/stream` answers 404, and an absent one fails
/// the connection; both fall back to the ordinary path rather than failing a turn
/// this app is otherwise able to answer.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn api_chat_stream(
    app: tauri::AppHandle,
    state: crate::commands::SharedState<'_>,
    turn_id: String,
    messages: Vec<ChatTurn>,
    draft: Option<String>,
    concept_mode: Option<String>,
    variant: Option<String>,
    token_saving: Option<bool>,
    natural_voice: Option<bool>,
    writing_profile: Option<String>,
    task: Option<String>,
    document_type: Option<String>,
) -> AppResult<ChatReply> {
    if messages.is_empty() {
        return Err(AppError::Validation("no messages to answer".into()));
    }
    let _ = ensure_started(&app).await;
    let provider = resolve_provider(&state.pool).await?;
    let options = ChatOptions {
        draft,
        concept_mode,
        variant,
        token_saving,
        natural_voice,
        writing_profile,
        task,
        document_type,
    };
    let payload = chat::chat_payload(provider, &messages, options);

    let mut emit = |channel: &str, event: serde_json::Value| {
        let _ = app.emit(channel, event);
    };
    match chat::stream_chat(&mut emit, &turn_id, &payload).await {
        Ok(Some(reply)) => Ok(reply),
        // No stream: an older sidecar, or no sidecar at all.
        Ok(None) => chat::chat_via_sidecar_or_direct(&payload).await,
        // The turn ran and reported a refusal. Re-asking the same question
        // without the stream would replace that reason with an answer.
        Err(other) => Err(other),
    }
}

#[tauri::command]
pub async fn api_start_run(
    state: crate::commands::SharedState<'_>,
    prompt: String,
    document_id: Option<String>,
    session_name: Option<String>,
    concept_mode: Option<String>,
) -> AppResult<StartedRun> {
    if prompt.trim().is_empty() {
        return Err(AppError::Validation("prompt is required".into()));
    }
    let provider = resolve_provider(&state.pool).await?;
    let body = run_request_body(
        prompt.trim(),
        document_id.as_deref(),
        session_name.as_deref(),
        concept_mode.as_deref(),
        provider,
    );
    let res = reqwest::Client::new()
        .post(format!("{}/runs", base_url()))
        .json(&body)
        .send()
        .await
        .map_err(map_transport)?;
    if !res.status().is_success() {
        return Err(refused(res).await);
    }
    res.json::<StartedRun>().await.map_err(map_transport)
}

#[tauri::command]
pub async fn api_run_status(run_id: String) -> AppResult<RunSnapshot> {
    let res = reqwest::get(format!("{}/runs/{}", base_url(), run_id))
        .await
        .map_err(map_transport)?;
    if !res.status().is_success() {
        return Err(refused(res).await);
    }
    res.json::<RunSnapshot>().await.map_err(map_transport)
}

#[tauri::command]
pub async fn api_cancel_run(run_id: String) -> AppResult<()> {
    let res = reqwest::Client::new()
        .delete(format!("{}/runs/{}", base_url(), run_id))
        .send()
        .await
        .map_err(map_transport)?;
    // 202 cancelling, 409 already finished - both are fine outcomes here.
    if res.status().is_success() || res.status().as_u16() == 409 {
        Ok(())
    } else {
        Err(AppError::Other(format!(
            "cancel failed: HTTP {}",
            res.status()
        )))
    }
}

/// Stream a run's events to the webview until the run ends or the stream drops.
///
/// Resumable by design: the caller passes the last `seq` it saw, because a GUI
/// that reloads mid-run would otherwise lose the document taking shape in front
/// of it. Each SSE record carries its own `id:`, and the API replays everything
/// after it.
#[tauri::command]
pub async fn api_stream_run(
    app: tauri::AppHandle,
    run_id: String,
    since: Option<u32>,
) -> AppResult<()> {
    let url = match since {
        Some(seq) => format!("{}/runs/{}/events?since={}", base_url(), run_id, seq),
        None => format!("{}/runs/{}/events", base_url(), run_id),
    };
    let res = reqwest::Client::new()
        .get(&url)
        .send()
        .await
        .map_err(map_transport)?;
    if !res.status().is_success() {
        return Err(AppError::Other(format!(
            "stream failed: HTTP {}",
            res.status()
        )));
    }

    let (tx, mut rx) = mpsc::channel::<RunEvent>(256);
    let id = run_id.clone();
    // Pump in the background so this command returns immediately; the webview
    // receives events by emission rather than by the command's return value.
    tokio::spawn(async move {
        // bytes_stream(), not AsyncRead: reqwest::Response is not an AsyncRead.
        // SSE records can straddle a chunk boundary, so the buffer carries the
        // incomplete tail into the next chunk instead of dropping it.
        let mut event_name = String::new();
        let mut stream = res.bytes_stream();
        let mut buffer = String::new();
        while let Some(chunk) = stream.next().await {
            let Ok(chunk) = chunk else { break };
            buffer.push_str(&String::from_utf8_lossy(&chunk));
            while let Some(nl) = buffer.find('\n') {
                let line: String = buffer.drain(..=nl).collect();
                let line = line.trim_end_matches(['\r', '\n']).to_string();
                let payload = match sse_field(&line) {
                    SseField::Event(name) => {
                        event_name = name.trim().to_string();
                        continue;
                    }
                    SseField::Ignored => continue,
                    SseField::Data(payload) => payload.trim(),
                };
                if payload.is_empty() {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
                    continue;
                };
                let seq = value.get("seq").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let event = RunEvent {
                    run_id: id.clone(),
                    seq,
                    event: if event_name.is_empty() {
                        value
                            .get("event")
                            .and_then(|v| v.as_str())
                            .unwrap_or("message")
                            .to_string()
                    } else {
                        event_name.clone()
                    },
                    t: value.get("t").and_then(|v| v.as_f64()).unwrap_or(0.0),
                    data: value.clone(),
                };
                if event.event == "end" {
                    return;
                }
                if tx.send(event).await.is_err() {
                    return;
                }
            }
        }
    });

    while let Some(event) = rx.recv().await {
        if app.emit("quill://run-event", &event).is_err() {
            break;
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::{run_request_body, ResolvedProvider};

    /// The provider every wire-format test carries. The key value is fixed and
    /// obviously fake so a failure diff can never print a real credential.
    fn provider() -> ResolvedProvider {
        ResolvedProvider {
            id: "openai".into(),
            vendor: "compatible".into(),
            protocol: "openai_chat".into(),
            base_url: "https://api.example.test/v1".into(),
            model: "gpt-4o-mini".into(),
            thinking_model: String::new(),
            writing_model: String::new(),
            api_key: "test-key".into(),
        }
    }

    /// The exact provider block every run carries. Extracted because it appears in
    /// three assertions and a drift in any one of them is a real regression, not
    /// a copy-paste slip to be tidied away individually.
    const PROVIDER_JSON: &str = r#""provider":{"id":"openai","vendor":"compatible","protocol":"openai_chat","base_url":"https://api.example.test/v1","model":"gpt-4o-mini","thinking_model":"","writing_model":"","api_key":"test-key"}"#;

    /// Exact bytes, in declaration order.
    #[test]
    fn a_run_request_with_every_field_serialises_all_four_keys() {
        let body = run_request_body(
            "a lighthouse keeper logs the storm",
            Some("doc-42"),
            Some("Nightwatch"),
            Some("reference"),
            provider(),
        );
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            format!(
                r#"{{"prompt":"a lighthouse keeper logs the storm","document_id":"doc-42","session_name":"Nightwatch","concept_mode":"reference",{PROVIDER_JSON}}}"#
            )
        );
    }

    /// Absent optionals are *omitted*, not sent as `null`. `api.py` happens to
    /// read these with `str(body.get("x") or "")`, so `null` would behave the
    /// same there today -- which is exactly why this needs pinning rather than
    /// inferring from the sidecar's behaviour. The wire format is a contract
    /// other consumers may already depend on.
    #[test]
    fn a_run_request_without_optionals_omits_them_entirely() {
        let body = run_request_body(
            "a lighthouse keeper logs the storm",
            None,
            None,
            None,
            provider(),
        );
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            format!(r#"{{"prompt":"a lighthouse keeper logs the storm",{PROVIDER_JSON}}}"#)
        );
    }

    /// A prompt is reader-supplied free text. Quotes, backslashes and newlines
    /// must survive as escapes rather than breaking the request body.
    #[test]
    fn a_prompt_that_needs_json_escaping_is_escaped_not_dropped() {
        let body = run_request_body(
            "he said \"hold the line\"\\ then\n\twent back",
            None,
            None,
            Some("reference"),
            provider(),
        );
        assert_eq!(
            serde_json::to_string(&body).unwrap(),
            format!(
                r#"{{"prompt":"he said \"hold the line\"\\ then\n\twent back","concept_mode":"reference",{PROVIDER_JSON}}}"#
            )
        );
    }

    /// The credential travels in the body, and it travels as the key that was
    /// read from the store -- not a placeholder and not an empty string. This is
    /// the regression the registry work exists to prevent: a key saved in the
    /// keyring and never sent looks identical to every other passing test until
    /// this one runs.
    #[test]
    fn the_resolved_credential_is_what_travels() {
        let body = run_request_body("a thesis", None, None, None, provider());
        let json = serde_json::to_string(&body).unwrap();
        assert!(json.contains(r#""api_key":"test-key""#), "{json}");
    }
}
