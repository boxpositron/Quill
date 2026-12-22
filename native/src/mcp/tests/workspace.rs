//! The tools around documents: knowledge, writing styles, resources, tags, links, boards and maps.

use serde_json::{Value, json};

use super::harness;

#[tokio::test]
async fn knowledge_is_added_searched_shared_and_gathered_as_context() {
    let h = harness().await;
    let id = h.new_document("Essay", None).await;
    let other = h.new_document("Other", None).await;
    let entry = h
        .json(
            "add_knowledge",
            json!({
                "document_id": id, "kind": "quote", "title": "Orwell",
                "body": "Good prose is like a windowpane.", "tags": ["style"]
            }),
        )
        .await;
    assert_eq!((entry["kind"].as_str(), entry["global"].as_bool()), (Some("quote"), Some(false)));
    let entry_id = entry["id"].as_str().expect("id").to_string();

    let search = |scope: &str, query: &str| h.count("search_knowledge", json!({ "scope": scope, "query": query }));
    assert_eq!(search(&id, "windowpane").await, 1);
    assert_eq!(search(&other, "windowpane").await, 0, "another document cannot see it yet");
    assert_eq!(search("global", "").await, 0);
    assert_eq!(search("all", "windowpane").await, 1);

    h.ok("share_knowledge", json!({ "id": entry_id })).await;
    assert_eq!(search(&other, "windowpane").await, 1);
    assert_eq!(search("global", "windowpane").await, 1);
    let context = h.ok("knowledge_context", json!({ "document_id": other, "query": "windowpane prose" })).await;
    assert!(context.contains("[quote] Orwell") && context.contains("windowpane"), "{context}");

    let changed = h.json("update_knowledge", json!({ "id": entry_id, "title": "George Orwell" })).await;
    assert_eq!(changed["title"], "George Orwell");
    assert_eq!(changed["body"], "Good prose is like a windowpane.");
    h.ok("delete_knowledge", json!({ "id": entry_id })).await;
    assert_eq!(search("all", "").await, 0);
}

#[tokio::test]
async fn styles_are_analyzed_created_activated_and_offered_as_a_resource() {
    let h = harness().await;
    let samples = json!(["You don't need a plan. Just start writing. Why wait?"]);
    let analysis = h.json("analyze_style_samples", json!({ "samples": samples })).await;
    assert!(analysis["traits"]["warmth"].as_f64().expect("warmth") > 0.3, "{analysis}");
    assert!(analysis["voice"].as_str().expect("voice").starts_with("A "));

    assert!(h.resource("kahku://styles/active").await.contains("No writing style is active"));
    let style = h.json("create_style", json!({ "name": "Chatty", "samples": samples })).await;
    let id = style["id"].as_str().expect("id").to_string();
    assert_eq!(style["profile"]["voice"], analysis["voice"], "the profile comes from the samples");
    assert_eq!(style["active"], false);

    h.ok("activate_style", json!({ "id": id })).await;
    assert_eq!(h.json("list_styles", json!({})).await[0]["active"], true);
    let active = h.resource("kahku://styles/active").await;
    assert!(active.starts_with("Write in the style \"Chatty\".") && active.contains("Voice: A "), "{active}");
    assert!(h.ok("get_style", json!({ "id": id })).await.contains("Do:\n- Keep sentences"));

    let copy = h.json("copy_style", json!({ "id": id, "name": "Chattier" })).await;
    assert_eq!((copy["name"].as_str(), copy["active"].as_bool()), (Some("Chattier"), Some(false)));
    let edited = h.json("update_style", json!({ "id": id, "profile": { "voice": "Plain." } })).await;
    assert_eq!((edited["profile"]["voice"].as_str(), edited["active"].as_bool()), (Some("Plain."), Some(true)));
    h.ok("activate_style", json!({})).await;
    assert!(h.resource("kahku://styles/active").await.contains("No writing style is active"));
    h.ok("delete_style", json!({ "id": id })).await;
    assert_eq!(h.count("list_styles", json!({})).await, 1);
}

#[tokio::test]
async fn documents_are_resources_as_markdown() {
    let h = harness().await;
    let id = h.new_document("Readable", Some("Plain text.")).await;
    let listed = serde_json::to_value(h.client.list_all_resources().await.expect("resources")).expect("json");
    let uris: Vec<&str> = listed.as_array().expect("list").iter().filter_map(|r| r["uri"].as_str()).collect();
    assert!(uris.contains(&format!("kahku://documents/{id}").as_str()), "{uris:?}");
    assert!(uris.contains(&"kahku://styles/active"), "{uris:?}");
    assert_eq!(h.resource(&format!("kahku://documents/{id}")).await, "Plain text.");
}

#[tokio::test]
async fn tags_and_links_change_through_their_tools() {
    let h = harness().await;
    let id = h.new_document("Planner", None).await;
    h.ok("update_document", json!({ "id": id, "labels": ["Essays", "Drafts"] })).await;
    h.ok("set_tag_color", json!({ "name": "Essays", "color": "#cc5500" })).await;
    h.ok("rename_tag", json!({ "from": "Essays", "to": "Drafts" })).await;
    let tags = h.json("list_tags", json!({})).await;
    assert_eq!(tags.as_array().expect("tags").len(), 1, "the two labels merged");
    assert_eq!((tags[0]["name"].as_str(), tags[0]["documents"].as_u64()), (Some("Drafts"), Some(1)));
    h.ok("delete_tag", json!({ "name": "Drafts" })).await;
    assert_eq!(h.count("list_tags", json!({})).await, 0);

    let link =
        h.json("save_link", json!({ "url": "https://example.org", "title": "Example", "document_id": id })).await;
    let link_id = link["id"].as_str().expect("id").to_string();
    let noted = h.json("save_link", json!({ "id": link_id, "note": "Cite this" })).await;
    assert_eq!((noted["url"].as_str(), noted["note"].as_str()), (Some("https://example.org"), Some("Cite this")));
    assert_eq!(h.count("list_links", json!({ "document_id": id, "query": "cite" })).await, 1);
    h.ok("delete_link", json!({ "id": link_id })).await;
    assert_eq!(h.count("list_links", json!({})).await, 0);
}

#[tokio::test]
async fn boards_change_through_their_tools() {
    let h = harness().await;
    let id = h.new_document("Planner", None).await;
    h.ok("add_card", json!({ "document_id": id, "column": "ideas", "title": "Opening image" })).await;
    h.ok("add_column", json!({ "document_id": id, "title": "Cut", "position": 0 })).await;
    h.ok("rename_column", json!({ "document_id": id, "column": "Research", "title": "Reading" })).await;

    let read = h.ok("get_board", json!({ "document_id": id })).await;
    assert!(read.contains("## Ideas") && read.contains("- Opening image"), "{read}");
    let (_, json_part) = read.split_once("\n{").expect("the board as JSON follows the outline");
    let board: Value = serde_json::from_str(&format!("{{{json_part}")).expect("board");
    let titles: Vec<&str> =
        board["columns"].as_array().expect("columns").iter().filter_map(|c| c["title"].as_str()).collect();
    assert_eq!(titles, ["Cut", "Ideas", "Reading", "Drafting", "Done"]);

    let card = board["columns"][1]["cards"][0]["id"].as_str().expect("card").to_string();
    h.ok("move_card", json!({ "document_id": id, "card_id": card, "column": "Done" })).await;
    let moved = h.ok("get_board", json!({ "document_id": id })).await;
    assert!(moved.find("## Done").expect("column") < moved.find("- Opening image").expect("card"), "{moved}");
    h.ok("remove_card", json!({ "document_id": id, "card_id": card })).await;
    assert!(h.call("remove_card", json!({ "document_id": id, "card_id": card })).await.0, "already gone");
    let (failed, why) = h.call("add_card", json!({ "document_id": id, "column": "Nowhere", "title": "x" })).await;
    assert!(failed && why.contains("Cut, Ideas, Reading"), "{why}");
}

#[tokio::test]
async fn maps_change_through_their_tools() {
    let h = harness().await;
    let id = h.new_document("Planner", None).await;
    let created = h.ok("create_map", json!({ "title": "Argument", "document_id": id })).await;
    let words: Vec<&str> = created.split_whitespace().collect();
    let (map_id, root) = (words[2], words[6].trim_end_matches('.'));

    let added = h.ok("add_idea", json!({ "map_id": map_id, "text": "Evidence" })).await;
    let idea = added.trim_start_matches("Added idea ").trim_end_matches('.').to_string();
    h.ok("rename_idea", json!({ "map_id": map_id, "idea_id": idea, "text": "Strong evidence" })).await;
    let map = h.ok("get_map", json!({ "id": map_id })).await;
    assert!(map.contains("- Argument\n  - Strong evidence"), "{map}");
    assert_eq!(h.json("list_maps", json!({ "document_id": id })).await[0]["ideas"], 2);

    assert!(h.call("remove_idea", json!({ "map_id": map_id, "idea_id": root })).await.0, "the central idea stays");
    h.ok("remove_idea", json!({ "map_id": map_id, "idea_id": idea })).await;
    assert_eq!(h.json("list_maps", json!({})).await[0]["ideas"], 1);
}
