//! Context entries in `.figcraft` files: all three placements survive saving and reopening.

use reissbrett_doc::{ContextEntry, ContextPlacement, Document, NodeKind};
use serde_json::json;

use super::*;

fn entry(id: u64, title: Option<&str>, markdown: &str, placement: ContextPlacement) -> ContextEntry {
    ContextEntry { id, title: title.map(str::to_string), markdown: markdown.to_string(), placement, links: Vec::new(), size: None, stamp: None }
}

#[test]
fn rail_canvas_and_layer_entries_survive_save_and_reopen() {
    let mut d = Document::new("context");
    let page = d.first_page().unwrap();
    let frame = d.create(page, NodeKind::Frame, "Tour details", 0.0, 0.0, 100.0, 100.0).unwrap();
    d.context = vec![
        entry(
            1,
            Some("Design principles"),
            "# Calm\n\n- **Few** colours\n\n```rust\nlet x = 1;\n```\n[link](https://example.com)",
            ContextPlacement::Rail,
        ),
        entry(2, None, "Tone: *friendly*", ContextPlacement::Canvas { page, x: 12.5, y: -4.0 }),
        entry(7, Some("Hint"), "Show price last", ContextPlacement::Layer { target: frame, x: 110.0, y: 3.0 }),
    ];
    let (back, issues) = load_bytes(&save_bytes(&d, None).unwrap()).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(back.context, d.context);
    // Saved again after the reopen, nothing drifts and the ids stay.
    let (twice, _) = load_bytes(&save_bytes(&back, None).unwrap()).unwrap();
    assert_eq!(twice.context, d.context);
}

#[test]
fn a_file_without_context_entries_writes_none_and_opens_with_none() {
    let d = Document::new("plain");
    let text = serde_json::to_string(&to_json(&d).unwrap()).unwrap();
    assert!(!text.contains("\"context\""), "older readers see no new key: {text}");
    let (back, _) = from_json(&text).unwrap();
    assert!(back.context.is_empty());
}

fn with_context(entries: serde_json::Value) -> String {
    let d = Document::new("context");
    let mut v = to_json(&d).unwrap();
    v["context"] = entries;
    v.to_string()
}

#[test]
fn the_context_block_is_versioned_and_an_unversioned_list_still_opens() {
    let mut d = Document::new("context");
    d.context = vec![entry(3, Some("A"), "text", ContextPlacement::Rail)];
    let v = to_json(&d).unwrap();
    assert_eq!(v["context"]["version"], reissbrett_doc::CONTEXT_VERSION);
    assert_eq!(v["context"]["entries"][0]["id"], 3);
    // A bare list, as a hand-made or earlier file might have it.
    let (back, issues) = from_json(&with_context(json!([{"id": 4, "markdown": "bare", "placement": {"kind": "rail"}}]))).unwrap();
    assert!(issues.is_empty());
    assert_eq!(back.context[0].markdown, "bare");
}

#[test]
fn a_file_from_a_newer_build_opens_with_what_this_build_understands() {
    let page = Document::new("x").first_page().unwrap();
    let text = with_context(json!({"version": 99, "entries": [
        {"id": 1, "title": "Kept", "markdown": "text of a future placement", "placement": {"kind": "pinboard", "slot": 3}, "colour": "red"},
        {"id": 2, "markdown": "known", "placement": {"kind": "canvas", "page": page, "x": 1.0, "y": 2.0}},
        {"id": "nope"},
        7,
    ]}));
    let (doc, _) = from_json(&text).unwrap();
    let ids: Vec<u64> = doc.context.iter().map(|e| e.id).collect();
    assert_eq!(ids, [1, 2], "an unreadable entry is skipped, the rest stays");
    let first = &doc.context[0];
    assert_eq!((first.title.as_deref(), first.markdown.as_str()), (Some("Kept"), "text of a future placement"));
    assert_eq!(first.placement, ContextPlacement::Rail, "a placement it can't show falls back to the rail");
}

#[test]
fn hostile_context_is_repaired_not_trusted() {
    let big = "x".repeat(reissbrett_doc::MAX_CONTEXT_MARKDOWN + 10);
    let text = with_context(json!([
        {"id": 1, "markdown": big, "title": "t".repeat(reissbrett_doc::MAX_CONTEXT_TITLE + 5), "placement": {"kind": "rail"}},
        {"id": 1, "markdown": "a repeat of the id", "placement": {"kind": "rail"}},
        {"id": 2, "markdown": "bound to nothing", "placement": {"kind": "layer", "target": 987654321, "x": 1.0, "y": 1.0}},
        {"id": 3, "markdown": "free on no page", "placement": {"kind": "canvas", "page": 987654321, "x": 1e300, "y": -1e300}},
    ]));
    let (doc, issues) = from_json(&text).unwrap();
    assert!(!issues.is_empty());
    let ids: Vec<u64> = doc.context.iter().map(|e| e.id).collect();
    assert_eq!(ids, [1, 2, 3], "the repeat is dropped");
    assert!(doc.context[0].markdown.len() <= reissbrett_doc::MAX_CONTEXT_MARKDOWN);
    assert!(doc.context[0].title.as_ref().unwrap().chars().count() <= reissbrett_doc::MAX_CONTEXT_TITLE);
    // Entries whose layer or page does not exist read as rail entries and keep their text.
    for e in &doc.context[1..] {
        assert!(doc.context_orphaned(e), "{e:?}");
    }
    assert!(!doc.context_for_node(doc.first_page().unwrap()).is_empty());
    // Many more entries than a document keeps are cut, without a panic.
    let many: Vec<serde_json::Value> =
        (0..reissbrett_doc::MAX_CONTEXT_ENTRIES as u64 + 50).map(|i| json!({"id": i, "placement": {"kind": "rail"}})).collect();
    let (doc, _) = from_json(&with_context(json!(many))).unwrap();
    assert!(doc.context.len() <= reissbrett_doc::MAX_CONTEXT_ENTRIES);
}

#[test]
fn context_in_versions_and_branches_is_dropped_by_the_compatibility_copy() {
    use std::sync::Arc;
    let mut d = Document::new("context");
    d.context = vec![entry(1, Some("Principles"), "keep", ContextPlacement::Rail)];
    let version = Version::new("v1", "first", "", 1, Arc::new(d.clone()));
    // Saved with its history, the entries come back in the version too.
    let bytes = save_bytes_with_history(&d, None, std::slice::from_ref(&version), &[]).unwrap();
    let loaded = load_bytes_with_versions(&bytes).unwrap();
    assert_eq!(loaded.versions[0].document().unwrap().context, d.context);
    // The compatibility copy of the version has none, and the original is untouched.
    let stripped = loaded.versions[0].without_context().unwrap();
    assert!(stripped.document().unwrap().context.is_empty());
    assert_eq!(stripped.id, "v1");
    assert_eq!(loaded.versions[0].document().unwrap().context.len(), 1);
    let bytes = save_bytes_with_history(&d.without_context(), None, &[stripped], &[]).unwrap();
    let back = load_bytes_with_versions(&bytes).unwrap();
    assert!(back.doc.context.is_empty() && back.versions[0].document().unwrap().context.is_empty());
}

#[test]
fn a_resized_cards_size_is_saved_and_an_entry_without_one_has_the_default() {
    let mut d = Document::new("context");
    let page = d.first_page().unwrap();
    let mut sized = entry(1, None, "a", ContextPlacement::Canvas { page, x: 1.0, y: 2.0 });
    sized.size = Some([520.0, 320.0]);
    d.context = vec![sized, entry(2, None, "b", ContextPlacement::Canvas { page, x: 1.0, y: 2.0 })];
    let (back, issues) = load_bytes(&save_bytes(&d, None).unwrap()).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(back.context[0].card_size(), [520.0, 320.0]);
    assert_eq!((back.context[1].size, back.context[1].card_size()), (None, reissbrett_doc::CONTEXT_CARD_SIZE));
    // A size that can't be read, or is out of bounds, never costs the entry.
    let rail = json!({"kind": "rail"});
    let (odd, _) = from_json(&with_context(json!([
        {"id": 3, "markdown": "kept", "placement": rail, "size": "wide"},
        {"id": 4, "markdown": "huge", "placement": rail, "size": [1e9, -5.0]},
    ])))
    .unwrap();
    assert_eq!(odd.context[0].card_size(), reissbrett_doc::CONTEXT_CARD_SIZE);
    assert_eq!(odd.context[1].card_size(), [reissbrett_doc::CONTEXT_CARD_MAX[0], reissbrett_doc::CONTEXT_CARD_MIN[1]]);
}

#[test]
fn further_links_survive_save_and_reopen_and_a_file_without_them_is_unchanged() {
    let mut d = Document::new("context");
    let page = d.first_page().unwrap();
    let a = d.create(page, NodeKind::Frame, "A", 0.0, 0.0, 10.0, 10.0).unwrap();
    let b = d.create(page, NodeKind::Frame, "B", 20.0, 0.0, 10.0, 10.0).unwrap();
    d.context = vec![entry(1, None, "one link", ContextPlacement::Layer { target: a, x: 1.0, y: 2.0 })];
    let v = to_json(&d).unwrap();
    assert!(v["context"]["entries"][0].get("links").is_none(), "one link writes no list: {v}");
    d.context[0].links = vec![b];
    let (back, issues) = load_bytes(&save_bytes(&d, None).unwrap()).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(back.context, d.context);
}

#[test]
fn a_version_1_block_opens_as_it_was_and_unreadable_links_keep_the_entry() {
    let target = json!({"kind": "layer", "target": 5, "x": 1.0, "y": 2.0});
    let (back, _) = from_json(&with_context(json!({"version": 1, "entries": [{"id": 1, "markdown": "old", "placement": target}]}))).unwrap();
    assert_eq!((back.context[0].markdown.as_str(), back.context[0].links.len()), ("old", 0));
    assert_eq!(back.context[0].placement.kind(), "layer");
    let (back, _) =
        from_json(&with_context(json!({"version": 9, "entries": [{"id": 2, "markdown": "new", "placement": target, "links": "all"}]}))).unwrap();
    assert_eq!((back.context[0].placement.kind(), back.context[0].links.len()), ("layer", 0));
}
