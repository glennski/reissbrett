use reissbrett_engine::Session;
use serde_json::{Value, json};

use crate::import_report::Report;
use crate::layers_drag_tests::Ui;

/// A saved file with text in `families` (the first two layers share the first family).
fn saved(name: &str, families: &[&str]) -> String {
    let mut s = Session::new();
    for (i, f) in families.iter().chain(families.first()).enumerate() {
        s.execute("text.create", &json!({"text": "Hamburgefonstiv", "x": 0, "y": 40 * i, "props": {"fontFamily": f}})).unwrap();
    }
    let path = std::env::temp_dir().join(format!("reissbrett-missing-fonts-{name}-{}.figcraft", std::process::id()));
    let path = path.to_string_lossy().into_owned();
    s.execute("file.saveAs", &json!({"path": path})).unwrap();
    path
}

/// The installed fonts are indexed, as the desktop app does at startup.
fn fonts_indexed() -> bool {
    reissbrett_text::scan_system_fonts();
    reissbrett_text::installed_fonts_known()
}

fn listed(u: &Ui) -> Value {
    u.app.inspect()["missingFonts"].clone()
}

#[test]
fn opening_a_file_lists_its_missing_fonts_and_not_the_installed_ones() {
    if !fonts_indexed() {
        eprintln!("skipped: system fonts opted out");
        return;
    }
    let installed = reissbrett_text::family_names().into_iter().next();
    let mut families = vec!["Reissbrett Missing UI"];
    families.extend(installed.as_deref());
    let path = saved("open", &families);
    let mut u = Ui::new(Session::new());
    // Programmatic opens (control channel, MCP, scripts) never open the window.
    u.app.run("file.open", json!({"path": path}));
    u.frame(vec![]);
    assert_eq!(listed(&u), Value::Null);
    u.app.run("file.close", json!({}));

    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    u.frame(vec![]);
    assert_eq!(
        listed(&u),
        json!({"families": [{"family": "Reissbrett Missing UI", "layers": 2, "source": null}], "indexing": false, "consent": null})
    );
    u.frame(vec![]);
    let shown = u.frame_output(vec![]).shapes;
    assert!(crate::import_report_tests::shown_texts(shown).iter().any(|t| t == "2 text layers"));

    // It goes with its file.
    u.app.run("file.close", json!({}));
    u.frame(vec![]);
    assert_eq!(listed(&u), Value::Null);
}

#[test]
fn a_file_without_missing_fonts_opens_no_window() {
    if !fonts_indexed() {
        eprintln!("skipped: system fonts opted out");
        return;
    }
    let Some(installed) = reissbrett_text::family_names().into_iter().next() else {
        eprintln!("skipped: no fonts on this machine");
        return;
    };
    let path = saved("clean", &[&installed]);
    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    u.frame(vec![]);
    assert_eq!(listed(&u), Value::Null);
    assert!(u.app.ui.font_checks.is_empty(), "the check ran");
}

#[test]
fn it_waits_for_the_import_report_to_close() {
    if !fonts_indexed() {
        eprintln!("skipped: system fonts opted out");
        return;
    }
    let path = saved("report", &["Reissbrett Missing Report"]);
    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    let mut report =
        Report::from_result("file.open", &json!({}), &json!({"warnings": ["Synthetic note"], "summary": {"name": "Synthetic"}})).unwrap();
    report.uid = u.app.session.ds().unwrap().uid;
    u.app.ui.import_report = Some(report);
    u.frame(vec![]);
    assert_eq!(listed(&u), Value::Null, "the import report comes first");
    u.app.ui.import_report = None;
    u.frame(vec![]);
    assert_eq!(listed(&u)["families"][0]["family"], "Reissbrett Missing Report");
}

#[test]
fn text_menu_shows_the_window_for_the_file_in_front_even_with_nothing_missing() {
    assert!(fonts_indexed());
    let mut u = Ui::new(Session::new());
    assert!(u.app.run("text.missingFonts", json!({})).is_some());
    assert_eq!(listed(&u), json!({"families": [], "indexing": false, "consent": null}));
    u.frame(vec![]);
    let shown = u.frame_output(vec![]).shapes;
    assert!(crate::import_report_tests::shown_texts(shown).iter().any(|t| t == "All the fonts this file uses are installed"));
    let escape =
        vec![egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }];
    u.frame(escape);
    assert_eq!(listed(&u), Value::Null, "Escape closes it");
}

#[test]
fn asked_for_before_the_fonts_are_indexed_it_lists_them_once_they_are() {
    assert!(fonts_indexed());
    let path = saved("indexing", &["Reissbrett Missing Indexing"]);
    let mut u = Ui::new(Session::new());
    u.app.run("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    // As Text ▸ Missing fonts leaves it while the startup scan is still running.
    let uid = u.app.session.ds().unwrap().uid;
    u.app.ui.missing_fonts = Some(crate::missing_fonts::Shown::new(uid, Vec::new(), true));
    u.frame(vec![]);
    assert_eq!(
        listed(&u),
        json!({"families": [{"family": "Reissbrett Missing Indexing", "layers": 2, "source": null}], "indexing": false, "consent": null})
    );
}

#[test]
fn placing_images_or_clearing_recents_does_not_bring_it_back() {
    assert!(fonts_indexed());
    let path = saved("place", &["Reissbrett Missing Place"]);
    let svg = std::env::temp_dir().join(format!("reissbrett-missing-fonts-place-{}.svg", std::process::id()));
    std::fs::write(&svg, r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>"#).unwrap();
    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    u.frame(vec![]);
    assert_eq!(listed(&u)["families"][0]["family"], "Reissbrett Missing Place");
    u.app.ui.missing_fonts = None;
    // A placed SVG, the same file opened again (it only comes to the front), Clear recent.
    assert!(u.app.run_user("file.import", json!({"path": svg.to_string_lossy()})).is_some());
    assert!(u.app.run_user("file.open", json!({"path": path})).is_some());
    u.app.run_user("file.openRecent", json!({"clear": true}));
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_file(&svg).unwrap();
    u.frame(vec![]);
    assert!(u.app.ui.font_checks.is_empty());
    assert_eq!(listed(&u), Value::Null);
}

/// The middle of the button labelled `label` in the window, from the AccessKit tree.
pub(crate) fn click_button(u: &mut Ui, label: &str) {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let update = u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update");
    let node = update.nodes.iter().map(|(_, n)| n).find(|n| n.label() == Some(label)).unwrap_or_else(|| panic!("no {label:?} button"));
    let b = node.bounds().unwrap();
    let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32);
    u.button(at, true);
    u.button(at, false);
    u.frame(vec![]);
}

#[test]
fn a_family_the_font_store_has_offers_download_and_asks_before_any_download() {
    // A store folder of the tests' own, where downloading was never turned on.
    reissbrett_engine::fonts::download::use_store_dir(std::env::temp_dir().join(format!("reissbrett-ui-font-store-{}", std::process::id())));
    assert!(fonts_indexed());
    let Some(store) = ["Lato", "Merriweather"].into_iter().find(|f| !reissbrett_text::has_family(f)) else {
        eprintln!("skipped: these fonts are installed");
        return;
    };
    let path = saved("download", &["Reissbrett Missing Download", store]);
    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    u.frame(vec![]);
    // By name, whatever the case: the store's family comes before the made-up one.
    assert_eq!(
        listed(&u)["families"],
        json!([{"family": store, "layers": 1, "source": "Google Fonts"}, {"family": "Reissbrett Missing Download", "layers": 2, "source": null}])
    );
    let shown = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert_eq!(shown.iter().filter(|t| *t == "Download").count(), 1, "only the family the store has: {shown:?}");

    click_button(&mut u, "Download");
    assert_eq!(listed(&u)["consent"], store, "downloading is off: the user is asked first");
    let shown = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(shown.iter().any(|t| t == "Allow downloading fonts?"), "{shown:?}");
    assert!(reissbrett_engine::fonts::downloads().is_empty(), "nothing downloads before the user allows it");

    click_button(&mut u, "Not now");
    assert_eq!(listed(&u)["consent"], Value::Null);
    assert!(!reissbrett_engine::fonts::downloads_allowed() && reissbrett_engine::fonts::downloads().is_empty());
}

#[test]
fn picking_a_font_the_store_has_opens_the_window_on_its_download() {
    reissbrett_engine::fonts::download::use_store_dir(std::env::temp_dir().join(format!("reissbrett-ui-font-store-{}", std::process::id())));
    assert!(fonts_indexed());
    let Some(store) = ["Bungee Shade", "Merriweather", "Lato"].into_iter().find(|f| !reissbrett_text::has_family(f)) else {
        eprintln!("skipped: these fonts are installed");
        return;
    };
    let mut u = Ui::new(Session::new());
    u.app.run("text.create", json!({"text": "Hamburgefonstiv", "props": {"fontFamily": "Reissbrett Missing Pick"}}));
    // A family the store doesn't have, or one that is installed, opens nothing.
    crate::missing_fonts::fetch(&mut u.app, "Reissbrett Missing Pick");
    if let Some(installed) = reissbrett_text::family_names().first() {
        crate::missing_fonts::fetch(&mut u.app, installed);
    }
    assert_eq!(listed(&u), Value::Null);

    u.app.run("text.style", json!({"fontFamily": store}));
    crate::missing_fonts::fetch(&mut u.app, store);
    assert_eq!(listed(&u)["consent"], store, "downloading is off: the user is asked first");
    assert!(listed(&u)["families"].as_array().unwrap().iter().any(|f| f["family"] == store));
    assert!(reissbrett_engine::fonts::downloads().is_empty(), "nothing downloads before the user allows it");
}

/// The family of the first text layer of the open file.
fn first_text_family(u: &Ui) -> String {
    use reissbrett_doc::NodeKind;
    let doc = &u.app.session.ds().unwrap().doc;
    doc.nodes()
        .find_map(|n| match &n.kind {
            NodeKind::Text(t) => Some(t.style.font_family.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn replace_runs_font_replace_and_the_family_stays_listed_as_missing() {
    if !fonts_indexed() {
        eprintln!("skipped: system fonts opted out");
        return;
    }
    let Some(with) = reissbrett_text::family_names().into_iter().next() else {
        eprintln!("skipped: no fonts on this machine");
        return;
    };
    let path = saved("replace", &["Reissbrett Missing Replace"]);
    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    u.frame(vec![]);
    assert_eq!(listed(&u)["families"][0]["family"], "Reissbrett Missing Replace");

    // Nothing is chosen yet: Replace does nothing.
    click_button(&mut u, "Replace");
    assert_eq!(first_text_family(&u), "Reissbrett Missing Replace");

    u.app.ui.missing_fonts.as_mut().unwrap().choice.insert("reissbrett missing replace".into(), with.clone());
    click_button(&mut u, "Replace");
    assert_eq!(first_text_family(&u), with, "the file's text uses the replacement");
    let shown = listed(&u);
    assert_eq!(shown["families"][0]["family"], "Reissbrett Missing Replace", "it stays listed as missing: {shown}");
    assert_eq!(shown["replaced"][0]["with"], json!(with));
    assert_eq!(shown["choice"], Value::Null, "the choice was used");

    // One undo step takes it back; the window can simply be closed.
    u.app.run("edit.undo", json!({}));
    assert_eq!(first_text_family(&u), "Reissbrett Missing Replace");
    click_button(&mut u, "Close");
    assert_eq!(listed(&u), Value::Null);
    assert_eq!(first_text_family(&u), "Reissbrett Missing Replace", "closing changes nothing");
}

#[test]
fn use_it_again_puts_back_the_layers_the_text_styles_and_the_variables_and_nothing_else() {
    use reissbrett_doc::{NodeKind, Style, StyleKind, TextStyle, VariableValue};
    if !fonts_indexed() {
        eprintln!("skipped: system fonts opted out");
        return;
    }
    let names = reissbrett_text::family_names();
    let [original, stand_in, ..] = names.as_slice() else {
        eprintln!("skipped: fewer than two fonts on this machine");
        return;
    };
    // Layers: original, stand_in, original.
    let path = saved("again", &[original, stand_in]);
    let mut u = Ui::new(Session::new());
    u.app.run("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    let uid = u.app.session.ds().unwrap().uid;
    let text_style =
        |family: &str| StyleKind::Text { style: TextStyle { font_family: family.into(), ..TextStyle::default() }, paragraph: Default::default() };
    let doc = u.app.session.doc_mut().unwrap();
    doc.styles.push(Style {
        id: "S:1".into(),
        name: "Heading".into(),
        description: String::new(),
        kind: text_style(original),
        bound: Default::default(),
    });
    u.app.run("variable.createCollection", json!({"name": "Type", "modes": ["Light"]}));
    u.app.run("variable.create", json!({"collection": "Type", "name": "Family", "type": "string", "value": original}));
    let var = u.app.session.doc().unwrap().variables.get("Family").unwrap().id.clone();
    let first = u.app.session.doc().unwrap().nodes().find(|n| matches!(n.kind, NodeKind::Text(_))).unwrap().id;
    u.app.session.doc_mut().unwrap().get_mut(first).unwrap().bound.insert("fontFamily".into(), var);

    // As the window does: `original` replaced by `stand_in`, and installed (again) since.
    let r = u.app.run("font.replace", json!({"family": original, "with": stand_in})).unwrap();
    let layers = r["layers"].as_array().unwrap().iter().filter_map(Value::as_u64).map(reissbrett_doc::NodeId).collect();
    let mut shown = crate::missing_fonts::Shown::new(uid, Vec::new(), false);
    shown.replaced.push(crate::missing_fonts::Replacement { family: original.clone(), with: stand_in.clone(), layers, edits: r["edits"].clone() });
    u.app.ui.missing_fonts = Some(shown);
    u.app.run("text.missingFonts", json!({}));
    u.frame(vec![]);
    assert_eq!(listed(&u)["families"][0]["family"], json!(original), "still listed");

    click_button(&mut u, &format!("Use {original} again"));
    let doc = u.app.session.doc().unwrap();
    let fonts: Vec<String> = doc
        .nodes()
        .filter_map(|n| match &n.kind {
            NodeKind::Text(t) => Some(t.style.font_family.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(fonts.iter().filter(|f| *f == original).count(), 2, "its layers use it again: {fonts:?}");
    assert_eq!(fonts.iter().filter(|f| *f == stand_in).count(), 1, "the layer that used the replacement before does still");
    assert!(matches!(&doc.styles[0].kind, StyleKind::Text { style, .. } if style.font_family == *original), "the text style uses it again");
    let family_var = doc.variables.get("Family").unwrap();
    assert!(family_var.values.values().all(|v| matches!(v, VariableValue::String(s) if s == original)), "the variable names it again");
    assert_eq!(listed(&u)["replaced"], Value::Null);
}

#[test]
fn a_family_the_file_carries_is_listed_as_in_document_and_not_as_missing() {
    if !fonts_indexed() {
        eprintln!("skipped: system fonts opted out");
        return;
    }
    // The family is only in the file: the font is never installed in this process.
    let family = "Reissbrett Missing UI Carried";
    let bytes = reissbrett_text::synthetic::font(family, Some(0));
    let mut maker = Session::new();
    maker.execute("text.create", &json!({"text": "Hamburgefonstiv", "x": 0, "y": 0, "props": {"fontFamily": family}})).unwrap();
    let mut fonts = reissbrett_doc::EmbeddedFonts::default();
    fonts
        .insert(reissbrett_doc::EmbeddedFont {
            hash: reissbrett_format::content_hash(&bytes),
            families: vec![family.to_string()],
            name: family.to_string(),
            bytes: std::sync::Arc::new(bytes),
        })
        .unwrap();
    maker.doc_mut().unwrap().embedded_fonts = std::sync::Arc::new(fonts);
    let path = std::env::temp_dir().join(format!("reissbrett-missing-fonts-carried-{}.figcraft", std::process::id()));
    let path = path.to_string_lossy().into_owned();
    maker.execute("file.saveAs", &json!({"path": path})).unwrap();

    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    u.frame(vec![]);
    assert_eq!(listed(&u), Value::Null, "nothing is missing, so the window does not open by itself");
    u.app.run_user("text.missingFonts", json!({}));
    u.frame(vec![]);
    let shown = listed(&u);
    assert_eq!(shown["families"], json!([]), "{shown}");
    assert_eq!(shown["inDocument"], json!([family]), "{shown}");
    let texts = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(texts.iter().any(|t| t == "In document") && texts.iter().any(|t| t == family), "{texts:?}");
    assert!(!texts.iter().any(|t| t == "Download"), "no download is offered: {texts:?}");
}

#[test]
fn the_missing_fonts_window_takes_the_keyboard_and_keeps_its_top_edge_when_it_grows() {
    if !fonts_indexed() {
        return eprintln!("skipped: system fonts opted out");
    }
    let path = saved("keyboard", &["Reissbrett Missing Keyboard"]);
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let id = u.ctx.memory(|m| m.focused()).expect("the keyboard is somewhere");
    let layer = u.ctx.viewport(|v| v.prev_pass.widgets.get(id).map(|w| w.layer_id)).unwrap();
    assert_eq!(layer.id, crate::dialogs::missing_fonts::window_id(), "the keyboard is in the window");
    assert!(crate::a11y::focused_name(&u.ctx).starts_with("Replace with"), "{}", crate::a11y::focused_name(&u.ctx));

    let rect = |u: &Ui| u.ctx.memory(|m| m.area_rect(crate::dialogs::missing_fonts::window_id())).expect("the window is open");
    let before = rect(&u);
    u.app.ui.missing_fonts.as_mut().unwrap().consent = Some("Reissbrett Missing Keyboard".into());
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let after = rect(&u);
    assert!(after.height() > before.height() + 1.0, "the consent prompt makes it taller");
    assert!((after.min.y - before.min.y).abs() < 0.5, "the controls stay where they were: {before:?} then {after:?}");
    // The download consent says who sees the user's internet address (as the browser's text does).
    let texts = crate::import_report_tests::shown_texts(u.frame_output(vec![]).shapes);
    assert!(texts.iter().any(|t| t.contains("internet address") && t.contains("jsDelivr")), "{texts:?}");
}

#[test]
fn a_replaced_family_keeps_its_row() {
    if !fonts_indexed() {
        return eprintln!("skipped: system fonts opted out");
    }
    let Some(with) = reissbrett_text::family_names().into_iter().next() else { return eprintln!("skipped: no fonts on this machine") };
    let path = saved("order", &["Reissbrett Missing Order A", "Reissbrett Missing Order B", "Reissbrett Missing Order C"]);
    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    u.frame(vec![]);
    let names =
        |u: &Ui| -> Vec<String> { listed(u)["families"].as_array().unwrap().iter().map(|f| f["family"].as_str().unwrap().to_string()).collect() };
    let before = names(&u);
    assert_eq!(before.len(), 3, "{before:?}");
    u.app.ui.missing_fonts.as_mut().unwrap().choice.insert(before[0].to_lowercase(), with);
    click_button(&mut u, "Replace");
    assert_eq!(names(&u), before, "the replaced family stays where it was");
}

#[test]
fn text_added_while_the_window_is_open_shows_in_its_list() {
    if !fonts_indexed() {
        return eprintln!("skipped: system fonts opted out");
    }
    let path = saved("live", &["Reissbrett Missing Live"]);
    let mut u = Ui::new(Session::new());
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    u.frame(vec![]);
    assert_eq!(listed(&u)["families"][0]["layers"], 2);
    u.app.run("text.create", json!({"text": "More", "props": {"fontFamily": "Reissbrett Missing Live"}}));
    u.app.run("text.create", json!({"text": "Other", "props": {"fontFamily": "Reissbrett Missing Live Two"}}));
    u.frame(vec![]);
    let families = listed(&u)["families"].clone();
    let layers = |name: &str| families.as_array().unwrap().iter().find(|f| f["family"] == name).map(|f| f["layers"].clone());
    assert_eq!(layers("Reissbrett Missing Live"), Some(json!(3)), "{families}");
    assert_eq!(layers("Reissbrett Missing Live Two"), Some(json!(1)), "{families}");
}

#[test]
fn the_controls_of_the_missing_fonts_window_have_names_roles_and_states() {
    use egui::accesskit::Role;
    if !fonts_indexed() {
        return eprintln!("skipped: system fonts opted out");
    }
    reissbrett_engine::fonts::download::use_store_dir(std::env::temp_dir().join(format!("reissbrett-ui-font-store-{}", std::process::id())));
    let Some(store) = ["Lato", "Merriweather"].into_iter().find(|f| !reissbrett_text::has_family(f)) else {
        return eprintln!("skipped: these fonts are installed");
    };
    let made_up = "Reissbrett Missing Names";
    let path = saved("names", &[made_up, store]);
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    u.app.run_user("file.open", json!({"path": path}));
    std::fs::remove_file(&path).unwrap();
    let tree = |u: &mut Ui| {
        u.frame(vec![]);
        u.frame_output(vec![]).platform_output.accesskit_update.expect("an AccessKit update").nodes.into_iter().map(|(_, n)| n).collect::<Vec<_>>()
    };
    let nodes = tree(&mut u);
    let find = |nodes: &[egui::accesskit::Node], role: Role, label: &str| {
        nodes.iter().find(|n| n.role() == role && n.label() == Some(label)).cloned().unwrap_or_else(|| panic!("no {role:?} named {label:?}"))
    };
    // The title-bar X, the window's own Close, and the store family's Download are buttons.
    find(&nodes, Role::Button, "Close Missing fonts");
    find(&nodes, Role::Button, "Close");
    find(&nodes, Role::Button, "Download");
    // Each family's dropdown names the family it is for, says what it shows and that it is closed.
    for family in [made_up, store] {
        let combo = find(&nodes, Role::ComboBox, &format!("Replace with (for {family})"));
        assert_eq!(combo.value(), Some("Choose a font"));
        assert_eq!(combo.is_expanded(), Some(false));
    }
    // Replace is there but off until a replacement is chosen.
    let replaces = |nodes: &[egui::accesskit::Node]| {
        nodes.iter().filter(|n| n.role() == Role::Button && n.label() == Some("Replace")).map(|n| n.is_disabled()).collect::<Vec<_>>()
    };
    assert_eq!(replaces(&nodes), vec![true, true]);
    let with = reissbrett_text::family_names().into_iter().next().expect("an installed font");
    u.app.ui.missing_fonts.as_mut().unwrap().choice.insert(store.to_lowercase(), with.clone());
    let nodes = tree(&mut u);
    assert_eq!(replaces(&nodes).iter().filter(|off| !**off).count(), 1, "only the family with a choice can be replaced");
    assert_eq!(find(&nodes, Role::ComboBox, &format!("Replace with (for {store})")).value(), Some(with.as_str()));
}
