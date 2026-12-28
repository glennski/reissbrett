use crate::common::Client;
use serde_json::json;

#[test]
fn rename_file_keeps_the_title_as_typed_and_refuses_a_blank_one() {
    let mut c = Client::new();
    let title = "Übung & Größe 1 / Desktop";
    assert_eq!(c.ok("rename_file", json!({"title": title}))["title"], title);
    assert_eq!(c.run("doc.list", json!({}))[0]["name"], title);
    assert_eq!(c.ok("inspect_document", json!({}))["name"], title);
    for bad in [json!({"title": "  "}), json!({"title": "a\nb"}), json!({})] {
        assert_eq!(c.call("rename_file", bad.clone())["isError"], true, "{bad}");
    }
    assert_eq!(c.run("doc.list", json!({}))[0]["name"], title);
}
