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

fn nodes_with_ids(out: egui::FullOutput) -> Vec<(egui::accesskit::NodeId, egui::accesskit::Node)> {
    out.platform_output.accesskit_update.expect("an AccessKit update").nodes
}

/// Gives the keyboard to the control with AccessKit id `node` in one of the two font windows.
fn focus_node(u: &mut Ui, node: egui::accesskit::NodeId) {
    let layers = [crate::dialogs::missing_fonts::window_id(), crate::dialogs::fonts::window_id()];
    let id = u
        .ctx
        .viewport(|v| {
            layers.into_iter().find_map(|l| {
                v.prev_pass.widgets.get_layer(egui::LayerId::new(egui::Order::Middle, l)).map(|w| w.id).find(|id| id.accesskit_id() == node)
            })
        })
        .expect("a control of the font windows");
    u.ctx.memory_mut(|m| m.request_focus(id));
}

#[test]
fn the_title_bar_close_button_of_each_font_window_is_a_button_that_names_its_window() {
    use egui::accesskit::Role;
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    u.app.run("text.missingFonts", json!({}));
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    let mut nodes = Vec::new();
    for _ in 0..3 {
        nodes = nodes_with_ids(u.frame_output(vec![]));
    }
    for (name, other) in [("Close Fonts", "Close Missing fonts"), ("Close Missing fonts", "Close Fonts")] {
        let (id, node) =
            nodes.iter().find(|(_, n)| n.label() == Some(name)).unwrap_or_else(|| panic!("no {name:?}: the title-bar X has no name of its own"));
        assert_eq!(node.role(), Role::Button, "{name}");
        assert!(!nodes.iter().any(|(_, n)| n.label() == Some("Close window")), "egui's own name is replaced");
        // With the keyboard on it, the app knows its name too (`ui.inspect` › `focus.control`).
        focus_node(&mut u, *id);
        u.frame(vec![]);
        assert_eq!(crate::a11y::focused_name(&u.ctx), name);
        assert_ne!(crate::a11y::focused_name(&u.ctx), other);
    }
}

#[test]
fn the_fonts_and_missing_fonts_windows_do_not_cover_each_other_when_both_are_open() {
    let mut u = Ui::new(Session::new());
    u.app.run("text.missingFonts", json!({}));
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let rect = |id| u.ctx.memory(|m| m.area_rect(id)).expect("the window is open");
    let (fonts, missing) = (rect(crate::dialogs::fonts::window_id()), rect(crate::dialogs::missing_fonts::window_id()));
    assert!(!fonts.intersects(missing), "each title and body stays readable: {fonts:?} and {missing:?}");
}

#[test]
fn the_keyboard_moving_into_the_window_behind_brings_it_to_the_front() {
    use egui::accesskit::Role;
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    u.app.run("text.missingFonts", json!({}));
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    let mut nodes = Vec::new();
    for _ in 0..3 {
        nodes = nodes_with_ids(u.frame_output(vec![]));
    }
    let layer = |id| egui::LayerId::new(egui::Order::Middle, id);
    // The Fonts window was asked for last: it is in front.
    assert_eq!(u.ctx.top_layer_id(), Some(layer(crate::dialogs::fonts::window_id())));
    // Tab (or Shift+Tab) lands on the other window's Close button.
    let (close, _) = nodes
        .iter()
        .find(|(_, n)| n.role() == Role::Button && n.label() == Some("Close Missing fonts"))
        .expect("the Missing fonts window's close button");
    focus_node(&mut u, *close);
    for _ in 0..2 {
        u.frame(vec![]);
    }
    assert_eq!(u.ctx.top_layer_id(), Some(layer(crate::dialogs::missing_fonts::window_id())), "the window with the keyboard is in front");
    // A click on the other window's title is not undone while the keyboard stays where it is.
    u.ctx.move_to_top(layer(crate::dialogs::fonts::window_id()));
    for _ in 0..2 {
        u.frame(vec![]);
    }
    assert_eq!(u.ctx.top_layer_id(), Some(layer(crate::dialogs::fonts::window_id())));
}

#[test]
fn the_fonts_window_asks_for_consent_with_the_internet_address_note_before_any_download() {
    let mut u = Ui::new(Session::new());
    u.app.run_user("font.manager", json!({"tab": "store"}));
    u.frame(vec![]);
    u.app.ui.fonts.as_mut().unwrap().consent = Some("Reissbrett Consent".into());
    u.frame(vec![]);
    let texts = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(texts.iter().any(|t| t == "Allow downloading fonts?"), "{texts:?}");
    assert!(texts.iter().any(|t| t.contains("internet address") && t.contains("jsDelivr")), "{texts:?}");
    assert!(reissbrett_engine::fonts::downloads().is_empty(), "nothing downloads before the user allows it");
}

#[test]
fn the_installed_list_follows_a_font_changed_from_outside_the_window() {
    reissbrett_text::scan_system_fonts();
    if !reissbrett_text::installed_fonts_known() {
        return eprintln!("skipped: system fonts opted out");
    }
    let family = "Reissbrett Window Outside Change";
    let mut u = Ui::new(Session::new());
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let listed = |u: &Ui| state(u)["installed"].as_array().unwrap().iter().any(|f| f["family"] == family);
    assert!(!listed(&u));
    // Not through the window: a font loaded by a command, as `font.add` or `file.open` would.
    session_font(family, Some(0));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert!(listed(&u), "the open window lists the new family: {}", state(&u));
}

/// A document that embeds a font nothing else here provides: the family is the document's alone.
fn document_only_family(u: &mut Ui, family: &str) {
    use reissbrett_doc::{EmbeddedFont, EmbeddedFonts};
    let bytes = reissbrett_text::synthetic::font(family, Some(0));
    reissbrett_text::load_document_font_bytes(bytes.clone());
    let mut list = EmbeddedFonts::default();
    let font = EmbeddedFont {
        hash: reissbrett_format::content_hash(&bytes),
        families: vec![family.to_string()],
        name: family.to_string(),
        bytes: std::sync::Arc::new(bytes),
    };
    list.insert(font).expect("a small font fits");
    u.app.session.doc_mut().unwrap().embedded_fonts = std::sync::Arc::new(list);
}

#[test]
fn a_family_only_the_document_provides_warns_once_before_it_is_unembedded() {
    reissbrett_text::scan_system_fonts();
    if !reissbrett_text::installed_fonts_known() {
        return eprintln!("skipped: system fonts opted out");
    }
    let family = "Reissbrett Window Only Here";
    let mut u = Ui::new(Session::new());
    document_only_family(&mut u, family);
    u.app.run_user("font.manager", json!({"tab": "installed"}));
    u.frame(vec![]);
    u.app.ui.fonts.as_mut().unwrap().query = family.into();
    u.frame(vec![]);
    u.frame(vec![]);
    crate::dialogs::fonts::select(&mut u.app, family);
    u.frame(vec![]);
    let shown = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(!shown.iter().any(|t| t.contains("can't be removed here")), "that is the system fonts' line: {shown:?}");
    assert!(shown.iter().any(|t| t.starts_with("No other copy of this font is installed here")), "the checkbox warns: {shown:?}");
    assert!(!shown.iter().any(|t| t.starts_with("This family comes only from this document")), "said once, not twice: {shown:?}");
}

#[test]
fn the_same_font_file_name_from_two_folders_is_listed_once() {
    use reissbrett_engine::fonts::listing::FileInfo;
    let file = |name: &str| FileInfo { name: name.into(), rights: None };
    assert_eq!(crate::dialogs::fonts::file_names(&[file("Ayuthaya.ttf"), file("Ayuthaya.ttf"), file("Other.ttf")]), ["Ayuthaya.ttf", "Other.ttf"]);
}
