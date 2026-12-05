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

fn nodes_of(out: egui::FullOutput) -> Vec<egui::accesskit::Node> {
    out.platform_output.accesskit_update.expect("an AccessKit update").nodes.into_iter().map(|(_, n)| n).collect()
}

/// The layer the control with the keyboard is drawn in (none: nothing has the keyboard).
fn focused_layer(u: &Ui) -> Option<egui::LayerId> {
    let id = u.ctx.memory(|m| m.focused())?;
    u.ctx.viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.layer_id))
}

fn escape() -> Vec<egui::Event> {
    vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }]
}

#[test]
fn opening_the_fonts_window_puts_the_keyboard_in_it_and_its_tabs_are_named_tabs() {
    use egui::accesskit::Role;
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    let mut nodes = Vec::new();
    for _ in 0..3 {
        nodes = nodes_of(u.frame_output(vec![]));
    }
    let layer = focused_layer(&u).expect("the keyboard is somewhere");
    assert_eq!(layer.id, crate::dialogs::fonts::window_id(), "the keyboard is in the Fonts window, not behind it");
    assert_eq!(crate::a11y::focused_name(&u.ctx), "Search installed fonts");
    let tab = |label: &str| nodes.iter().find(|n| n.role() == Role::Tab && n.label() == Some(label)).unwrap_or_else(|| panic!("no tab {label}"));
    assert_eq!(tab("Installed").is_selected(), Some(true));
    assert_eq!(tab("Font store").is_selected(), Some(false));

    // Asked for again from another place (a menu), it takes the keyboard back.
    u.ctx.memory_mut(|m| m.surrender_focus(m.focused().unwrap()));
    u.frame(vec![]);
    assert_eq!(focused_layer(&u), None);
    u.app.run_user("font.manager", json!({"tab": "store"}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert_eq!(focused_layer(&u).map(|l| l.id), Some(crate::dialogs::fonts::window_id()));
    assert_eq!(crate::a11y::focused_name(&u.ctx), "Search the font store");
}

#[test]
fn an_installed_family_row_has_a_name_that_starts_with_what_it_shows_and_says_whether_it_is_selected() {
    use egui::accesskit::Role;
    let family = "Reissbrett Window Row Name";
    session_font(family, Some(0));
    reissbrett_text::scan_system_fonts();
    if !reissbrett_text::installed_fonts_known() {
        return eprintln!("skipped: system fonts opted out");
    }
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    u.frame(vec![]);
    u.app.ui.fonts.as_mut().unwrap().query = family.into();
    let mut nodes = Vec::new();
    for _ in 0..3 {
        nodes = nodes_of(u.frame_output(vec![]));
    }
    let row = |nodes: &[egui::accesskit::Node]| {
        nodes
            .iter()
            .find(|n| n.role() == Role::ListBoxOption && n.label().is_some_and(|l| l.starts_with(family)))
            .unwrap_or_else(|| panic!("the row of {family} has no accessible name"))
            .is_selected()
    };
    assert_eq!(row(&nodes), Some(false));
    crate::dialogs::fonts::select(&mut u.app, family);
    u.frame(vec![]);
    assert_eq!(row(&nodes_of(u.frame_output(vec![]))), Some(true));
}

#[test]
fn the_fonts_window_keeps_its_top_edge_when_its_content_changes_height() {
    let mut u = Ui::new(Session::new());
    let mut rects = Vec::new();
    for tab in ["installed", "store", "add", "installed"] {
        u.app.run_user("font.manager", json!({"tab": tab}));
        for _ in 0..3 {
            u.frame(vec![]);
        }
        rects.push(u.ctx.memory(|m| m.area_rect(crate::dialogs::fonts::window_id())).expect("the window is open"));
    }
    assert!(rects.iter().any(|r| (r.height() - rects[0].height()).abs() > 1.0), "the tabs differ in height: {rects:?}");
    assert!(rects.iter().all(|r| (r.min.y - rects[0].min.y).abs() < 0.5), "a tab switch moves the window: {rects:?}");
}

#[test]
fn escape_closes_the_window_in_front_when_fonts_and_missing_fonts_are_both_open() {
    let mut u = Ui::new(Session::new());
    u.app.run("text.missingFonts", json!({}));
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let both = |u: &Ui| (u.app.ui.fonts.is_some(), u.app.ui.missing_fonts.is_some());
    assert_eq!(both(&u), (true, true));
    // Where each window sits differs, so neither hides the other's title.
    let at = |u: &Ui, id| u.ctx.memory(|m| m.area_rect(id)).expect("shown").min;
    let (f, m) = (at(&u, crate::dialogs::fonts::window_id()), at(&u, crate::dialogs::missing_fonts::window_id()));
    assert!(f != m, "the windows are placed apart");
    // The Fonts window was asked for last: it is in front, and Escape closes it first.
    u.frame(escape());
    assert_eq!(both(&u), (false, true));
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    u.frame(vec![]);
    // Asking for Missing fonts again brings it to the front.
    u.app.run("text.missingFonts", json!({}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u.frame(escape());
    assert_eq!(both(&u), (true, false));
}
