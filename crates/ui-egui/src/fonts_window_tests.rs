use reissbrett_engine::Session;
use serde_json::{Value, json};

use crate::layers_drag_tests::Ui;

fn state(u: &Ui) -> Value {
    u.app.inspect()["fonts"].clone()
}

/// A copy of a small font file this machine has, in a folder of its own (none: nothing to add).
fn stand_in(name: &str) -> Option<std::path::PathBuf> {
    reissbrett_text::scan_system_fonts();
    let (bytes, ext) = reissbrett_text::family_origins().into_iter().flat_map(|(_, f)| f.files).find_map(|path| {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        let small = std::fs::metadata(&path).ok()?.len() < 8 << 20;
        (small && ["ttf", "otf"].contains(&ext.as_str())).then(|| std::fs::read(&path).ok().map(|b| (b, ext)))?
    })?;
    let dir = std::env::temp_dir().join(format!("reissbrett-fonts-window-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let file = dir.join(format!("rsb112-window.{ext}"));
    std::fs::write(&file, bytes).ok()?;
    Some(file)
}

#[test]
fn the_fonts_window_opens_on_its_tab_and_lists_added_fonts_as_the_users_own() {
    reissbrett_engine::fonts::download::use_store_dir(std::env::temp_dir().join(format!("reissbrett-ui-font-store-{}", std::process::id())));
    let Some(file) = stand_in("own") else { return eprintln!("skipped: no font file on this machine") };
    let mut u = Ui::new(Session::new());
    assert_eq!(state(&u), Value::Null);
    u.app.run_user("font.manager", json!({"tab": "store"}));
    u.frame(vec![]);
    assert_eq!(state(&u)["tab"], "store");
    assert!(!state(&u)["store"].as_array().unwrap().is_empty(), "the font store's index is searched without a request");

    let added = u.app.run("font.add", json!({"path": file.to_string_lossy()})).expect("font.add");
    let family = added["families"][0].as_str().unwrap().to_string();
    u.app.ui.fonts = None;
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let row =
        state(&u)["installed"].as_array().unwrap().iter().find(|f| f["family"] == family.as_str()).cloned().expect("the added family is listed");
    assert!(row["sources"].as_array().unwrap().contains(&json!("own")));
    assert_eq!(row["removable"], false, "the user's own font isn't deleted from here");
    assert!(file.exists());

    u.app.run("font.forget", json!({"path": file.to_string_lossy()}));
    assert!(file.exists(), "forgetting never deletes the user's file");
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

/// A session font with licence flags `fs_type`, under a family name of its own.
fn session_font(family: &str, fs_type: Option<u16>) {
    assert_eq!(reissbrett_text::load_font_bytes(reissbrett_text::synthetic::font(family, fs_type)), vec![family.to_string()]);
}

#[test]
fn embed_in_document_is_offered_with_its_size_and_not_for_a_font_whose_licence_forbids_it() {
    let (ok, locked) = ("Reissbrett Window Embed Ok", "Reissbrett Window Embed Locked");
    session_font(ok, Some(0));
    session_font(locked, Some(0x0002));
    reissbrett_text::scan_system_fonts();
    if !reissbrett_text::installed_fonts_known() {
        return eprintln!("skipped: system fonts opted out");
    }
    let mut u = Ui::new(Session::new());
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    u.frame(vec![]);
    u.frame(vec![]);

    crate::dialogs::fonts::select(&mut u.app, ok);
    // The line under the checkbox is shown from the frame after the family was selected.
    u.frame(vec![]);
    let shown = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(state(&u)["embedOffer"]["bytes"].as_u64().unwrap() > 0, "{}", state(&u));
    assert!(shown.iter().any(|t| t == "Embed in document"), "{shown:?}");
    assert!(shown.iter().any(|t| t.starts_with("Not embedded.")), "the size note is said: {shown:?}");

    crate::dialogs::fonts::select(&mut u.app, locked);
    let shown = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(state(&u)["embedOffer"]["refused"].as_str().unwrap().contains("licence"), "{}", state(&u));
    assert!(!shown.iter().any(|t| t == "Embed in document"), "not offered: {shown:?}");
    assert!(shown.iter().any(|t| t.contains("not offered")), "and the reason is said: {shown:?}");

    // Embedding runs the command (the same one the CLI and MCP have) and the line says what it did.
    crate::dialogs::fonts::select(&mut u.app, ok);
    u.app.run("font.embed", json!({"family": ok}));
    let shown = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(shown.iter().any(|t| t.starts_with("Embedded:")), "{shown:?}");
    u.app.run("font.unembed", json!({"family": ok}));
    let shown = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(shown.iter().any(|t| t.starts_with("Not embedded.")), "{shown:?}");
}
