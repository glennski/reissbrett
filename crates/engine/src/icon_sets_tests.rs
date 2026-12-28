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

/// A fresh folder for one test.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("reissbrett-iconsets-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(r: &Value, k: &str) -> Vec<String> {
    r[k].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn a_folder_imports_the_svg_files_directly_in_it() {
    let dir = scratch("folder");
    std::fs::create_dir_all(dir.join("set").join("sub")).unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.join("set").join(name), text).unwrap();
    write("house.svg", HOUSE);
    write("Hostile.SVG", HOSTILE);
    write("huge.svg", &format!("{HOUSE}{}", " ".repeat(300 * 1024)));
    write("._house.svg", "not a picture");
    write("notes.txt", "not a picture");
    write("sub/below.svg", HOUSE);
    let mut s = Session::new();
    let folder = dir.join("set").to_string_lossy().into_owned();
    let r = ex(&mut s, "icons.import", json!({"set": "Brand", "files": [folder], "licence": " CC BY 4.0, Example "}));
    assert_eq!((names(&r, "imported"), names(&r, "failed")), (vec!["Hostile".into(), "house".into()], vec!["huge".to_string()]), "{r}");
    assert_eq!(names(&r, "warnings").first().map(String::as_str), Some("Hostile"), "{r}");
    assert!(s.doc().unwrap().images.is_empty(), "nothing is loaded from outside a file");
    let found = ex(&mut s, "icons.sets", json!({"query": "house"}));
    assert_eq!(found["icons"][0]["licence"], "CC BY 4.0, Example", "{found}");

    // A folder with no pictures of its own says so.
    std::fs::create_dir_all(dir.join("none")).unwrap();
    let r = ex(&mut s, "icons.import", json!({"set": "Brand", "files": [dir.join("none").to_string_lossy()]}));
    assert_eq!(names(&r, "failed"), ["none"], "{r}");

    // The limit of one import counts what is in the folder, before anything is read or drawn.
    let many = dir.join("many");
    std::fs::create_dir_all(&many).unwrap();
    for k in 0..=500 {
        std::fs::write(many.join(format!("{k}.svg")), HOUSE).unwrap();
    }
    let e = s.execute("icons.import", &json!({"set": "Many", "files": [many.to_string_lossy()]})).unwrap_err().to_string();
    assert!(e.contains("500"), "{e}");
    assert_eq!(ex(&mut s, "icons.sets", json!({"set": "Many"}))["total"], 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn automation_reads_files_and_folders_inside_its_roots_only() {
    use crate::automation::file_access::{Roots, confined};
    let dir = scratch("roots");
    let (inside, outside) = (dir.join("inside"), dir.join("outside"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("house.svg"), HOUSE).unwrap();
    }
    std::fs::write(outside.join("secret.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>"#)
        .unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(outside.join("secret.svg"), inside.join("link.svg")).unwrap();
    let roots = std::sync::Arc::new(Roots::new(&[inside.to_string_lossy().into_owned()], &[]).unwrap());
    let mut s = Session::new();
    let files = json!([inside, outside, outside.join("secret.svg")]);
    let r = confined(Some(&roots), || ex(&mut s, "icons.import", json!({"set": "Brand", "files": files})));
    assert_eq!(names(&r, "imported"), ["house"], "{r}");
    let failed = r["failed"].as_array().unwrap();
    assert_eq!(failed.len(), if cfg!(unix) { 3 } else { 2 }, "{r}");
    assert!(failed.iter().all(|f| f["error"].as_str().unwrap().contains("automation path rejected")), "{r}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_version_of_a_set_reaches_the_placed_icon_of_another_file() {
    let dir = scratch("update");
    let path = dir.join("icons.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    ex(&mut kit, "icons.import", json!({"set": "Brand", "icons": [{"name": "house", "svg": HOUSE}]}));
    ex(&mut kit, "library.publish", json!({}));
    ex(&mut kit, "file.saveAs", json!({"path": path}));

    let mut s = Session::new();
    let library = ex(&mut s, "library.add", json!({"path": path}))["id"].clone();
    let key = ex(&mut s, "icons.sets", json!({}))["icons"][0]["key"].clone();
    let placed = ex(&mut s, "library.place", json!({"library": library, "component": key, "x": 50, "y": 50}));
    let instance = crate::params::id_of(&placed["id"]).unwrap();
    // What the placed icon draws.
    let shape = |s: &Session| {
        let doc = s.doc().unwrap();
        let below = doc.node(instance).unwrap().children[0];
        format!("{:?}", doc.node(below).unwrap().kind)
    };
    let before = shape(&s);

    let dot = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="6"/></svg>"#;
    ex(&mut kit, "icons.import", json!({"set": "Brand", "icons": [{"name": "house", "svg": dot}], "replace": true}));
    ex(&mut kit, "library.publish", json!({}));
    ex(&mut kit, "file.save", json!({}));
    ex(&mut s, "library.acceptUpdates", json!({}));
    assert!(s.doc().unwrap().contains(instance), "the instance stays");
    assert_ne!(shape(&s), before, "and draws the new picture");
    let _ = std::fs::remove_dir_all(&dir);
}
