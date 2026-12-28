//! An own icon set: imported safely, published from its file, placed linked in another (RSB-67).

use serde_json::{Value, json};

use crate::Session;

fn ex(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

const HOUSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 12 12 2l10 10v10H2z"/></svg>"#;
const HOSTILE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" onload="alert(1)"><script>alert(1)</script><image href="http://example.invalid/x.png" width="4" height="4"/><rect width="24" height="24"/></svg>"#;

#[test]
fn an_import_reports_duplicates_and_bad_files_and_is_one_undo_step() {
    let mut s = Session::new();
    let icons = json!([
        {"name": "house", "svg": HOUSE, "tags": ["home"]},
        {"name": "house again", "svg": HOUSE},
        {"name": "broken", "svg": "<svg"},
        {"name": "empty", "svg": r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"/>"#},
        {"name": "hostile", "svg": HOSTILE},
        {"name": "huge", "svg": " ".repeat(300 * 1024)},
    ]);
    let r = ex(&mut s, "icons.import", json!({"set": "Brand", "icons": icons}));
    let names = |k: &str| r[k].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(names("imported"), ["house", "hostile"], "{r}");
    assert_eq!(names("skipped"), ["house again"]);
    assert_eq!(names("failed"), ["broken", "empty", "huge"]);
    assert_eq!(names("warnings").first().map(String::as_str), Some("hostile"), "{r}");
    let found = ex(&mut s, "icons.sets", json!({"query": "home"}));
    assert_eq!(found["sets"], json!([{"set": "Brand", "origin": "local", "icons": 2}]));
    assert_eq!((found["total"].as_u64(), found["icons"][0]["name"].as_str()), (Some(1), Some("house")));
    // Nothing is loaded from outside the file.
    assert!(s.doc().unwrap().images.is_empty());
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(ex(&mut s, "icons.sets", json!({}))["sets"], json!([]));
}

#[test]
fn a_published_set_is_found_and_placed_linked_in_another_file() {
    let dir = std::env::temp_dir().join(format!("reissbrett-iconsets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("icons.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    let first = ex(&mut kit, "icons.import", json!({"set": "Brand", "icons": [{"name": "house", "svg": HOUSE}]}));
    ex(&mut kit, "library.publish", json!({}));
    ex(&mut kit, "file.saveAs", json!({"path": path}));

    let mut s = Session::new();
    let library = ex(&mut s, "library.add", json!({"path": path}))["id"].clone();
    let found = ex(&mut s, "icons.sets", json!({"query": "house"}));
    assert_eq!((found["sets"][0]["origin"].as_str(), found["sets"][0]["status"].as_str()), (Some("library"), Some("ready")), "{found}");
    let key = found["icons"][0]["key"].clone();
    assert_eq!(key, first["imported"][0]["id"]);
    let placed = ex(&mut s, "library.place", json!({"library": library, "component": key, "x": 50, "y": 50}));
    assert_eq!(placed["provenance"]["main"]["origin"], "library", "{placed}");
    let found = ex(&mut s, "icons.sets", json!({}));
    assert_eq!(found["icons"][0]["component"], placed["component"]);
    assert_eq!(found["total"], 1, "the file's copy isn't a second icon");

    // A redrawn icon keeps its main component, so the published key stays.
    let square = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect width="24" height="24"/></svg>"#;
    let again = ex(&mut kit, "icons.import", json!({"set": "Brand", "icons": [{"name": "house", "svg": square}], "replace": true}));
    assert_eq!(again["replaced"][0]["id"], first["imported"][0]["id"], "{again}");

    // Without the library file the copy is still listed and usable.
    std::fs::remove_file(&path).unwrap();
    let offline = ex(&mut s, "icons.sets", json!({}));
    assert_eq!(offline["sets"][0]["status"], "unavailable", "{offline}");
    assert_eq!(offline["icons"][0]["component"], placed["component"]);
    let _ = std::fs::remove_dir_all(&dir);
}
