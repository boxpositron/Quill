//! An agent editing while a window follows: who wrote each update, edit_document's in-place
//! change, and the presence an agent leaves in a document.

use quill_core::{collab, documents, ydoc};
use rmcp::model::Implementation;
use serde_json::{Value, json};

use super::{Harness, harness, harness_as};
use crate::versions;

const ESSAY: &str = "Intro line.\n\nSome **bold words here** and plain.\n\nLast.";

/// Who wrote each of a document's updates, oldest first.
async fn writers(h: &Harness, id: &str) -> Vec<String> {
    let rows = collab::updates_after(&h.pool, id, 0, 100).await.expect("updates");
    rows.into_iter().map(|row| row.client_id).collect()
}

/// A paragraph's text runs as (text, bold).
fn runs(body: &Value, block: usize) -> Vec<(String, bool)> {
    body["content"][block]["content"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| {
            let bold = run["marks"].as_array().is_some_and(|marks| marks.iter().any(|m| m["type"] == "bold"));
            (run["text"].as_str().expect("text").to_string(), bold)
        })
        .collect()
}

fn run(text: &str, bold: bool) -> (String, bool) {
    (text.to_string(), bold)
}

async fn essay(h: &Harness) -> String {
    h.new_document("Essay", Some(ESSAY)).await
}

#[tokio::test]
async fn every_update_is_stored_under_the_clients_name() {
    let h = harness_as(Implementation::new("Claude Code", "1")).await;
    let id = h.new_document("Essay", Some("Born in a tool call.")).await;
    h.ok("append_to_document", json!({ "id": id, "markdown": "More." })).await;
    h.ok("edit_document", json!({ "document_id": id, "find": "More", "replace": "Less" })).await;
    h.ok("write_document", json!({ "id": id, "markdown": "Again." })).await;
    assert_eq!(writers(&h, &id).await, ["mcp:Claude Code"; 4]);

    let anonymous = harness_as(Implementation::new("", "1")).await;
    let id = anonymous.new_document("Essay", Some("Unnamed.")).await;
    assert_eq!(writers(&anonymous, &id).await, ["mcp:agent"]);
}

#[tokio::test]
async fn edit_document_changes_one_passage_in_place_and_keeps_the_formatting_around_it() {
    let h = harness().await;
    let id = essay(&h).await;
    let before = h.editor_body(&id).await;
    assert_eq!(runs(&before, 1), [run("Some ", false), run("bold words here", true), run(" and plain.", false)]);

    h.ok("edit_document", json!({ "document_id": id, "find": "words", "replace": "phrases" })).await;
    let body = h.editor_body(&id).await;
    assert_eq!(runs(&body, 1), [run("Some ", false), run("bold phrases here", true), run(" and plain.", false)]);
    assert_eq!((&body["content"][0], &body["content"][2]), (&before["content"][0], &before["content"][2]));
    assert_eq!(ydoc::pending_count(&h.pool, &id).await.expect("count"), 2, "the write and one small edit");

    let stored = documents::get(&h.pool, &id).await.expect("document");
    assert!(stored.content.contains("<strong>bold phrases here</strong>"), "{}", stored.content);
    let history = versions::load(h.dir.path(), &id);
    assert!(history.last().expect("a version").html.contains("bold words here"));

    h.ok("edit_document", json!({ "document_id": id, "find": "bold phrases here", "replace": "strong" })).await;
    assert_eq!(
        runs(&h.editor_body(&id).await, 1),
        [run("Some ", false), run("strong", true), run(" and plain.", false)],
        "replacing a whole bold run keeps it bold"
    );

    h.ok("edit_document", json!({ "document_id": id, "find": " and plain.", "replace": "" })).await;
    assert_eq!(runs(&h.editor_body(&id).await, 1), [run("Some ", false), run("strong", true)]);

    h.ok("edit_document", json!({ "document_id": id, "find": "Some strong", "replace": "Several kinds of 😀" })).await;
    let text: String = runs(&h.editor_body(&id).await, 1).into_iter().map(|(text, _)| text).collect();
    assert_eq!(text, "Several kinds of 😀");
    h.ok("edit_document", json!({ "document_id": id, "find": "Several kinds of 😀", "replace": "Kinds" })).await;
    let body = h.editor_body(&id).await;
    assert_eq!(body["content"].as_array().expect("blocks").len(), 3);
    let text: String = runs(&body, 1).into_iter().map(|(text, _)| text).collect();
    assert_eq!(text, "Kinds");
}

#[tokio::test]
async fn edit_document_refuses_a_passage_that_is_absent_ambiguous_or_spans_paragraphs() {
    let h = harness().await;
    let id = h.new_document("Essay", Some("one two one.\n\nSecond paragraph.")).await;
    let before = h.ok("get_document", json!({ "id": id })).await;
    let updates = ydoc::pending_count(&h.pool, &id).await.expect("count");

    for (find, reason) in [
        ("absent", "does not occur"),
        ("one", "occurs 2 times"),
        ("one.\nSecond", "more than one paragraph"),
        ("**two**", "does not occur"),
        ("", "empty"),
    ] {
        let (failed, why) = h.call("edit_document", json!({ "document_id": id, "find": find, "replace": "x" })).await;
        assert!(failed && why.contains(reason), "{find:?}: {why}");
    }
    assert_eq!(ydoc::pending_count(&h.pool, &id).await.expect("count"), updates);
    assert_eq!(h.ok("get_document", json!({ "id": id })).await, before);
    assert!(collab::presence(&h.pool, &id).await.expect("presence").is_empty());

    let (failed, why) = h.call("edit_document", json!({ "document_id": "missing", "find": "a", "replace": "b" })).await;
    assert!(failed && why.contains("not found"), "{why}");
}

#[tokio::test]
async fn set_presence_and_leave_document_round_trip() {
    let h = harness_as(Implementation::new("Claude Code", "1")).await;
    let id = essay(&h).await;
    assert!(collab::presence(&h.pool, &id).await.expect("presence").is_empty());

    h.ok("set_presence", json!({ "document_id": id, "status": "Reading" })).await;
    let here = collab::presence(&h.pool, &id).await.expect("presence");
    assert_eq!(
        here.iter().map(|p| (p.agent.as_str(), p.status.as_str(), p.near.as_str())).collect::<Vec<_>>(),
        [("Claude Code", "Reading", "")]
    );

    h.ok("set_presence", json!({ "document_id": id, "status": "Rewriting the ending", "near": "Last." })).await;
    let here = collab::presence(&h.pool, &id).await.expect("presence");
    assert_eq!((here.len(), here[0].status.as_str(), here[0].near.as_str()), (1, "Rewriting the ending", "Last."));

    let (failed, why) = h.call("set_presence", json!({ "document_id": "missing", "status": "Reading" })).await;
    assert!(failed && why.contains("not found"), "{why}");

    h.ok("leave_document", json!({ "document_id": id })).await;
    assert!(collab::presence(&h.pool, &id).await.expect("presence").is_empty());
}

#[tokio::test]
async fn writes_leave_presence_at_the_place_they_changed() {
    let h = harness_as(Implementation::new("Claude Code", "1")).await;
    let id = essay(&h).await;
    let here = || async { collab::presence(&h.pool, &id).await.expect("presence") };

    h.ok("edit_document", json!({ "document_id": id, "find": "words", "replace": "phrases", "status": "Tightening" }))
        .await;
    let now = here().await;
    assert_eq!(
        (now[0].agent.as_str(), now[0].status.as_str(), now[0].near.as_str()),
        ("Claude Code", "Tightening", "phrases")
    );

    h.ok("edit_document", json!({ "document_id": id, "find": " here", "replace": "" })).await;
    let now = here().await;
    assert_eq!((now[0].status.as_str(), now[0].near.as_str()), ("Editing", "Some bold phrases"));

    h.ok("append_to_document", json!({ "id": id, "markdown": "Appended words come next.\n\nAnd more." })).await;
    assert_eq!(here().await[0].near, "Appended words come next.");

    h.ok(
        "write_document",
        json!({ "id": id, "markdown": "Intro line.\n\nSome different words.\n\nLast.", "status": "Rewriting" }),
    )
    .await;
    let now = here().await;
    assert_eq!((now[0].status.as_str(), now[0].near.as_str()), ("Rewriting", "Some different words."));
    assert_eq!(now.len(), 1, "one row per agent and document");
}
