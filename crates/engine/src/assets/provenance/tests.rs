//! Provenance and the library-first search with a separate library file (RSB-69).

use crate::Session;
use serde_json::{Value, json};

fn ex(s: &mut Session, cmd: &str, p: Value) -> Value {
    match s.execute(cmd, &p) {
        Ok(v) => v,
        Err(e) => panic!("{cmd} {p}: {e}"),
    }
}

fn frame(s: &mut Session, name: &str, x: f64) -> Value {
    ex(s, "frame.create", json!({"x": x, "y": 0, "width": 80, "height": 30, "name": name}))["id"].clone()
}

/// The `component.list` entry of `id`.
fn listed(s: &mut Session, id: &Value) -> Value {
    let all = ex(s, "component.list", json!({}));
    all.as_array().and_then(|a| a.iter().find(|c| c["id"] == *id)).cloned().unwrap_or_default()
}

/// A library file: "Button" and the set "Chip" with `State=Default` and `State=Hover`.
fn publish_kit(path: &str) -> Session {
    let mut s = Session::new();
    let f = frame(&mut s, "Button", 0.0);
    ex(&mut s, "component.create", json!({"ids": [f]}));
    let chips: Vec<Value> = ["State=Default", "State=Hover"].iter().enumerate().map(|(i, n)| frame(&mut s, n, 100.0 * (i as f64 + 1.0))).collect();
    let mains: Vec<Value> = chips.iter().map(|c| ex(&mut s, "component.create", json!({"ids": [c]}))["id"].clone()).collect();
    let set = ex(&mut s, "component.combineVariants", json!({"ids": mains}))["id"].clone();
    ex(&mut s, "node.set", json!({"id": set, "props": {"name": "Chip"}}));
    ex(&mut s, "library.publish", json!({}));
    ex(&mut s, "file.saveAs", json!({"path": path}));
    s
}

#[test]
fn library_first_search_placing_updates_and_a_missing_library() {
    let dir = std::env::temp_dir().join(format!("reissbrett-provenance-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.figcraft").to_string_lossy().into_owned();
    let mut lib = publish_kit(&path);

    let mut s = Session::new();
    let library = ex(&mut s, "library.add", json!({"path": path}))["id"].clone();

    // Found before anything is imported, by name and by a variant value.
    let found = ex(&mut s, "component.search", json!({"query": "button"}));
    assert_eq!(found["libraries"][0]["status"], "ready", "{found}");
    assert_eq!(found["library"][0]["name"], "Button", "{found}");
    assert!(found["library"][0].get("imported").is_none());
    assert!(found["library"][0].get("variants").is_none(), "a plain component has no variants key: {found}");
    assert_eq!(found["local"], json!([]));
    let key = found["library"][0]["key"].clone();
    let chip = ex(&mut s, "component.search", json!({"properties": {"State": "hover"}}));
    assert_eq!(chip["library"][0]["kind"], "componentSet", "{chip}");
    let hover = chip["library"][0]["variants"][1]["key"].clone();
    assert_eq!(chip["library"].as_array().map(Vec::len), Some(1));

    // Two repeated tasks: one main, two instances of it.
    let place = json!({"library": library, "component": key, "x": 100, "y": 100});
    let first = ex(&mut s, "library.place", place.clone());
    let second = ex(&mut s, "library.place", place);
    assert_eq!(first["component"], second["component"]);
    assert_eq!(s.doc().unwrap().libraries.components.len(), 1);
    let main = &first["provenance"]["main"];
    assert_eq!((first["provenance"]["kind"].as_str(), main["origin"].as_str()), (Some("instance"), Some("library")), "{first}");
    assert_eq!((&main["key"], &main["library"]["id"], main["status"].as_str()), (&key, &library, Some("current")));
    let again = ex(&mut s, "library.import", json!({"library": library, "component": key}));
    assert_eq!((again["added"].as_bool(), &again["component"]), (Some(false), &first["component"]));
    let inspected = ex(&mut s, "node.get", json!({"id": second["id"]}));
    assert_eq!(inspected["provenance"]["origin"], "library", "{inspected}");
    let found = ex(&mut s, "component.search", json!({"query": "button"}));
    assert_eq!(found["library"][0]["imported"]["component"], first["component"]);

    // A variant of the set comes as a variant of the linked set.
    let v = ex(&mut s, "library.place", json!({"library": library, "component": hover, "x": 300, "y": 100}));
    let v = &v["provenance"]["main"];
    assert_eq!((v["kind"].as_str(), v["variant"]["State"].as_str(), &v["key"]), (Some("variant"), Some("Hover"), &hover), "{v}");

    // A local component of the same name is made, and named as such.
    let own = frame(&mut s, "Button", 500.0);
    let made = ex(&mut s, "component.create", json!({"ids": [own]}));
    assert_eq!(made["similar"][0]["origin"], "library", "{made}");
    assert_eq!(made["similar"][0]["match"], "sameName");
    let local = listed(&mut s, &made["id"])["provenance"].clone();
    assert_eq!((local["origin"].as_str(), local["published"].as_bool()), (Some("local"), Some(false)));
    let found = ex(&mut s, "component.search", json!({"query": "button"}));
    assert_eq!((found["library"].as_array().map(Vec::len), found["local"].as_array().map(Vec::len)), (Some(1), Some(1)), "{found}");
    let gap = ex(&mut s, "component.search", json!({"query": "toggle"}));
    assert_eq!((&gap["library"], &gap["local"]), (&json!([]), &json!([])));

    // A newer publication is reported until accepted.
    ex(&mut lib, "node.set", json!({"id": key, "props": {"fill": "#ff0000"}}));
    ex(&mut lib, "library.publish", json!({}));
    ex(&mut lib, "file.save", json!({}));
    let entry = listed(&mut s, &first["component"])["provenance"].clone();
    assert_eq!(
        (entry["status"].as_str(), entry["version"].as_u64(), entry["latestVersion"].as_u64()),
        (Some("updateAvailable"), Some(1), Some(2)),
        "{entry}"
    );
    ex(&mut s, "library.acceptUpdates", json!({}));
    assert_eq!(listed(&mut s, &first["component"])["provenance"]["status"], "current");

    // Without the library file the link stays, and the copy is still offered for reuse.
    std::fs::remove_file(&path).unwrap();
    let entry = listed(&mut s, &first["component"])["provenance"].clone();
    assert_eq!(
        (entry["origin"].as_str(), entry["status"].as_str(), entry["readOnly"].as_bool()),
        (Some("library"), Some("unavailable"), Some(true)),
        "{entry}"
    );
    let found = ex(&mut s, "component.search", json!({"query": "button"}));
    assert_eq!(found["libraries"][0]["status"], "unavailable", "{found}");
    assert_eq!(found["library"][0]["component"], first["component"], "{found}");
    let _ = std::fs::remove_dir_all(dir);
}
