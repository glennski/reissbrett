//! The Assets tab's variant preview, library filter and description search, driven headless.
//! Ported from FigCraft (MIT OR Apache-2.0, see ATTRIBUTION.md).

use egui::accesskit::Role;
use reissbrett_engine::Session;
use serde_json::{Value, json};

use super::{Listing, Source, build_listing};
use crate::component_swap_default_tests::{centre, click, tree};
use crate::layers_drag_tests::Ui;
use crate::live_tests::{flat, texts};

fn ok(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute(cmd, &p).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"))
}

/// The Assets tab of a window on `s`, read through its accessibility tree.
fn assets(s: Session) -> Ui {
    let mut u = Ui::new(s);
    u.app.ui.left_tab = crate::LeftTab::Assets;
    u.ctx.enable_accesskit();
    u
}

/// Click the button named `label`; what it does happens in the click's last frame.
fn tap(u: &mut Ui, label: &str) {
    u.frame(vec![]);
    let nodes = tree(u);
    let button = nodes.iter().find(|n| n.role() == Role::Button && n.label() == Some(label) && n.bounds().is_some()).expect(label);
    click(u, centre(button));
}

/// [`tap`], then a frame to settle.
fn press(u: &mut Ui, label: &str) {
    tap(u, label);
    u.frame(vec![]);
}

/// `key` pressed and let go with `modifiers`.
fn stroke(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
    [true, false].map(|pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }).to_vec()
}

/// The mains the instances in `u`'s file link to.
fn links(u: &Ui) -> Vec<reissbrett_doc::NodeId> {
    let doc = u.app.session.doc().unwrap();
    doc.nodes()
        .filter_map(|n| match n.kind {
            reissbrett_doc::NodeKind::Instance { component, .. } => Some(component),
            _ => None,
        })
        .collect()
}

/// A "Size options" set of "Size=Small" and "Size=Large" in `s`; its id.
fn size_set(s: &mut Session) -> Value {
    let a = ok(s, "frame.create", json!({"name": "Size=Small", "width": 40, "height": 40}))["id"].clone();
    let b = ok(s, "frame.create", json!({"name": "Size=Large", "x": 100, "width": 80, "height": 40}))["id"].clone();
    let set = ok(s, "component.createSet", json!({"ids": [a, b]}))["id"].clone();
    ok(s, "node.set", json!({"id": set, "props": {"name": "Size options"}}));
    set
}

/// A file using the library `kit` publishes, saved to `path`; the file and the library's id.
fn using(kit: &mut Session, path: &str) -> (Session, Value) {
    ok(kit, "library.publish", json!({}));
    ok(kit, "file.saveAs", json!({"path": path}));
    let mut s = Session::new();
    let lib = ok(&mut s, "library.add", json!({"path": path}))["id"].clone();
    s.libraries.load(path).unwrap();
    (s, lib)
}

fn republish(kit: &mut Session) {
    ok(kit, "library.publish", json!({}));
    ok(kit, "file.save", json!({}));
}

#[test]
fn preview_a_variant_then_cancel_or_insert_and_undo() {
    let mut s = Session::new();
    size_set(&mut s);
    let second = s.doc().unwrap().nodes().find(|n| n.name == "Size=Large").unwrap().id;
    ok(&mut s, "variable.createCollection", json!({"name": "Theme", "modes": ["Light", "Dark"]}));
    ok(
        &mut s,
        "variable.create",
        json!({"collection": "Theme", "name": "Surface", "type": "color",
        "values": {"Light": "#FFFFFF", "Dark": "#111111"}}),
    );
    ok(&mut s, "variable.bind", json!({"ids": [second], "field": "fill", "variable": "Surface"}));
    let destination = ok(&mut s, "page.add", json!({"name": "Destination"}))["id"].clone();
    ok(&mut s, "variable.setMode", json!({"ids": [destination], "collection": "Theme", "mode": "Dark"}));
    let mut u = assets(s);
    let before = u.app.session.ds().unwrap().doc.clone();
    let showing = |u: &mut Ui, label: &str| tree(u).iter().any(|n| n.role() == Role::Image && n.label() == Some(label));
    let fill = |doc: &reissbrett_doc::Document, id| {
        let pix = super::thumbnail_pixmap(doc, id, 64.0).unwrap();
        let image = crate::render_worker::screen_image(&pix, doc.color_profile);
        image[(image.width() / 2, image.height() / 2)]
    };
    for action in ["Cancel", "Insert instance"] {
        press(&mut u, "Size options");
        assert!(showing(&mut u, "Size=Small"));
        let at = centre(tree(&mut u).iter().find(|n| n.role() == Role::Button && n.label() == Some("Size=Large")).unwrap());
        u.button(at, true);
        // Keep the texture upload from the release frame to sample the image the dialog displays.
        let release = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() };
        u.app.before_input(&u.ctx);
        let mut out = u.ctx.run_ui(egui::RawInput { events: vec![release], ..Default::default() }, |ui| u.app.ui(ui));
        // This frame bypassed the harness, so resume its clock at egui's release time.
        u.advance_clock(u.ctx.input(|i| i.time));
        let preview = u.ctx.data(|d| d.get_temp::<super::Preview>(egui::Id::unique("asset_preview"))).unwrap();
        let texture = preview.image.unwrap().id();
        let egui::ImageData::Color(image) = &out.textures_delta.set[&texture][0].image;
        let shown = image[(image.width() / 2, image.height() / 2)];
        out.textures_delta.clear();
        assert_ne!(shown, fill(&before, second), "the destination mode changes the displayed fill");
        assert!(showing(&mut u, "Size=Large"));
        assert!(std::sync::Arc::ptr_eq(&before, &u.app.session.ds().unwrap().doc));
        tap(&mut u, action);
        if action == "Cancel" {
            u.frame(vec![]);
            assert!(std::sync::Arc::ptr_eq(&before, &u.app.session.ds().unwrap().doc));
        } else {
            assert_eq!(shown, fill(u.app.session.doc().unwrap(), u.app.session.selection()[0]));
        }
    }
    assert_eq!(links(&u), [second]);
    // In the very next frame after Insert, without a click elsewhere, Undo takes it back.
    u.frame(stroke(egui::Key::Z, egui::Modifiers::COMMAND));
    assert_eq!(u.app.session.doc().unwrap().nodes().count(), before.nodes().count());
}

#[test]
fn closing_the_preview_gives_the_keyboard_back_to_its_tile() {
    let mut s = Session::new();
    size_set(&mut s);
    let mut u = assets(s);
    for close in ["Cancel", "Escape"] {
        press(&mut u, "Size options");
        if close == "Cancel" {
            press(&mut u, "Cancel");
        } else {
            u.frame(stroke(egui::Key::Escape, egui::Modifiers::NONE));
        }
        for _ in 0..3 {
            u.frame(vec![]);
        }
        assert_eq!(crate::a11y::focused_name(&u.ctx), "Size options", "after {close}");
    }
}

#[test]
fn enter_on_preview_buttons_only_acts_on_the_preview() {
    use egui::accesskit::{Action, ActionRequest, TreeId};

    let mut s = Session::new();
    size_set(&mut s);
    ok(&mut s, "tool.rectangle", json!({}));
    let mut u = assets(s);
    let before = u.app.session.ds().unwrap().doc.clone();
    let large = before.nodes().find(|n| n.name == "Size=Large").unwrap().id;
    for action in ["Cancel", "Insert instance"] {
        press(&mut u, "Size options");
        press(&mut u, "Size=Large");
        let nodes = u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
        let (button, _) = nodes.into_iter().find(|(_, n)| n.role() == Role::Button && n.label() == Some(action)).unwrap();
        u.frame(vec![egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::Focus,
            target_tree: TreeId::ROOT,
            target_node: button,
            data: None,
        })]);
        u.frame(stroke(egui::Key::Enter, egui::Modifiers::NONE));
        assert!(u.ctx.data(|d| d.get_temp::<super::Preview>(egui::Id::unique("asset_preview"))).is_none());
        if action == "Insert instance" {
            assert_eq!(links(&u), [large]);
            u.frame(stroke(egui::Key::Z, egui::Modifiers::COMMAND));
        }
        assert_eq!(u.app.session.doc().unwrap(), before.as_ref());
    }
}

#[test]
fn foldered_asset_button_starts_with_the_visible_name() {
    let mut s = Session::new();
    component(&mut s, "Controls/Button", "");
    let mut u = assets(s);
    assert!(tree(&mut u).iter().any(|n| n.role() == Role::Button && n.label() == Some("Button (Controls/Button)")));
}

/// While the preview is open, F6 can't take the keyboard to the canvas and Delete can't remove
/// the selected layer behind it: Cancel leaves the file as it was.
#[test]
fn the_open_preview_keeps_editor_keys_off_the_file() {
    let mut s = Session::new();
    size_set(&mut s);
    let r = ok(&mut s, "shape.rectangle", json!({"x": 300, "y": 0, "width": 40, "height": 40}))["id"].clone();
    ok(&mut s, "select.set", json!({"ids": [r]}));
    let mut u = assets(s);
    let before = u.app.session.ds().unwrap().doc.clone();
    press(&mut u, "Size options");
    for key in [egui::Key::F6, egui::Key::Delete] {
        u.frame(stroke(key, egui::Modifiers::NONE));
    }
    u.frame(vec![]);
    assert!(std::sync::Arc::ptr_eq(&before, &u.app.session.ds().unwrap().doc), "the keys reached the file");
    press(&mut u, "Cancel");
    assert!(std::sync::Arc::ptr_eq(&before, &u.app.session.ds().unwrap().doc));
}

/// A library set this file already uses previews and inserts the copy `library.place` places
/// from while the library's update waits: a variant only the update adds isn't offered.
#[test]
fn a_library_set_with_a_pending_update_previews_its_imported_copy() {
    let dir = std::env::temp_dir().join(format!("reissbrett-asset-preview-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    let set = size_set(&mut kit);
    let (mut s, lib) = using(&mut kit, &path);
    ok(&mut s, "library.place", json!({"library": lib, "component": set, "x": 0, "y": 0}));
    let huge = ok(&mut kit, "component.addVariant", json!({"ids": [set]}))["id"].clone();
    ok(&mut kit, "node.set", json!({"id": huge, "props": {"name": "Size=Huge"}}));
    republish(&mut kit);
    let newer = s.libraries.load(&path).unwrap();
    assert!(reissbrett_engine::library::pending(s.doc().unwrap(), &newer).count() > 0, "the file sees the update waiting");
    let large = s.doc().unwrap().nodes().find(|n| n.name == "Size=Large").unwrap().id;
    let mut u = assets(s);
    press(&mut u, "Size options");
    let offered = |u: &mut Ui, label: &str| tree(u).iter().any(|n| n.label() == Some(label) && n.bounds().is_some());
    assert!(offered(&mut u, "Size=Large"));
    assert!(!offered(&mut u, "Size=Huge"), "the update isn't accepted, so its new variant can't be placed yet");
    press(&mut u, "Size=Large");
    press(&mut u, "Insert instance");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(links(&u).iter().filter(|c| **c == large).count(), 1, "one instance of the file's copy of the shown variant");
}

#[test]
fn first_library_preview_applies_newly_imported_text_styles() {
    let mut kit = Session::new();
    size_set(&mut kit);
    let variant = kit.doc().unwrap().nodes().find(|n| n.name == "Size=Large").unwrap().id;
    let label = ok(&mut kit, "text.create", json!({"parent": variant, "text": "Large"}))["id"].clone();
    let style = ok(&mut kit, "style.create", json!({"name": "Label", "type": "text", "value": {"fontSize": 18}}))["id"].clone();
    ok(&mut kit, "style.apply", json!({"id": label, "style": style}));
    ok(&mut kit, "node.set", json!({"id": label, "props": {"fontSize": 30}}));
    let lib = ok(&mut kit, "library.publish", json!({}))["id"].as_str().unwrap().to_owned();
    let publication = kit.doc().unwrap().published.clone().unwrap();
    let label_size = |doc: &reissbrett_doc::Document, root| {
        let label = doc.node(root).unwrap().children.iter().find_map(|id| doc.node(*id)?.kind.text()).unwrap();
        label.style_at(0).font_size
    };
    assert_eq!(label_size(&publication.doc, variant), 30.0);
    let path = "figcraft://library.test/variant-preview";
    let mut s = Session::new();
    s.libraries.insert(path, Ok(publication));
    ok(&mut s, "library.add", json!({"path": path}));
    let (preview, shown) = super::preview_instance(&s, &super::Source::Library(lib.clone()), variant).unwrap();
    assert!(s.doc().unwrap().libraries.styles.is_empty());
    let placed = ok(&mut s, "library.place", json!({"library": lib, "component": variant}));
    let instance = reissbrett_engine::params::id_of(&placed["id"]).unwrap();
    let doc = s.doc().unwrap();
    assert_eq!(label_size(doc, instance), 18.0);
    assert_eq!(label_size(&preview, shown), label_size(doc, instance));
    let rendered = super::thumbnail_pixmap(doc, instance, 128.0).unwrap();
    assert_eq!(super::thumbnail_pixmap(&preview, shown, 128.0).unwrap().data(), rendered.data());
}

#[test]
fn switching_files_closes_a_shared_library_preview() {
    let dir = std::env::temp_dir().join(format!("reissbrett-asset-preview-switch-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    size_set(&mut kit);
    let (mut s, _) = using(&mut kit, &path);
    ok(&mut s, "file.new", json!({}));
    ok(&mut s, "library.add", json!({"path": path}));
    ok(&mut s, "doc.switch", json!({"index": 0}));
    let mut u = assets(s);
    press(&mut u, "Size options");
    press(&mut u, "Size=Large");
    ok(&mut u.app.session, "doc.switch", json!({"index": 1}));
    assert!(!tree(&mut u).iter().any(|n| n.label() == Some("Insert instance")));
    assert!(links(&u).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn withdrawing_an_imported_set_closes_its_library_preview() {
    let dir = std::env::temp_dir().join(format!("reissbrett-asset-preview-withdraw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    let set = size_set(&mut kit);
    component(&mut kit, "Badge", "");
    let (mut s, lib) = using(&mut kit, &path);
    ok(&mut s, "library.place", json!({"library": lib, "component": set, "x": 0, "y": 0}));
    let mut u = assets(s);
    press(&mut u, "Size options");
    press(&mut u, "Size=Large");
    let before = u.app.session.ds().unwrap().doc.clone();
    ok(&mut kit, "component.hideWhenPublishing", json!({"ids": [set], "on": true}));
    republish(&mut kit);
    u.app.session.libraries.load(&path).unwrap();
    assert!(!tree(&mut u).iter().any(|n| n.label() == Some("Insert instance")));
    assert!(std::sync::Arc::ptr_eq(&before, &u.app.session.ds().unwrap().doc));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A refresh that reads the same publication again keeps the preview and its choice.
#[test]
fn rereading_an_unchanged_library_keeps_the_preview_open() {
    let dir = std::env::temp_dir().join(format!("reissbrett-asset-preview-reread-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    size_set(&mut kit);
    let (s, _) = using(&mut kit, &path);
    let mut u = assets(s);
    press(&mut u, "Size options");
    press(&mut u, "Size=Large");
    let before = u.app.session.libraries.load(&path).unwrap();
    std::fs::write(&path, std::fs::read(&path).unwrap()).unwrap();
    let after = u.app.session.libraries.load(&path).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&before, &after), "the same file is read again");
    u.frame(vec![]);
    assert!(tree(&mut u).iter().any(|n| n.role() == Role::Image && n.label() == Some("Size=Large")), "still showing the chosen variant");
    press(&mut u, "Insert instance");
    let _ = std::fs::remove_dir_all(&dir);
    let doc = u.app.session.doc().unwrap();
    let names: Vec<&str> = links(&u).iter().filter_map(|c| doc.node(*c)).map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["Size=Large"]);
}

/// A refresh that reads a new publication closes the open preview with a word why, and inserts
/// nothing.
#[test]
fn a_refresh_with_new_content_closes_the_preview_and_says_so() {
    let dir = std::env::temp_dir().join(format!("reissbrett-asset-preview-refresh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    let set = size_set(&mut kit);
    let (s, _) = using(&mut kit, &path);
    let mut u = assets(s);
    press(&mut u, "Size options");
    ok(&mut kit, "node.set", json!({"id": set, "props": {"name": "Sizes"}}));
    republish(&mut kit);
    u.app.session.libraries.load(&path).unwrap();
    u.frame(vec![]);
    let _ = std::fs::remove_dir_all(&dir);
    let toast = u.app.ui.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    assert!(toast.contains("Open it again"), "{toast:?}");
    assert!(!tree(&mut u).iter().any(|n| n.label() == Some("Insert instance")), "the preview closed");
    assert!(links(&u).is_empty());
}

/// A library published again while its preview is open places nothing the user didn't see:
/// Insert says so, and the preview opened again shows and places the new version.
#[test]
fn a_library_published_again_under_an_open_preview_places_nothing_unseen() {
    let dir = std::env::temp_dir().join(format!("reissbrett-asset-preview-stale-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("kit.figcraft").to_string_lossy().into_owned();
    let mut kit = Session::new();
    let set = size_set(&mut kit);
    let (s, _) = using(&mut kit, &path);
    let mut u = assets(s);
    press(&mut u, "Size options");
    ok(&mut kit, "node.set", json!({"id": set, "props": {"name": "Sizes"}}));
    republish(&mut kit);
    press(&mut u, "Insert instance");
    assert!(links(&u).is_empty(), "nothing is placed from a version the preview didn't show");
    assert!(u.app.ui.toast.is_some(), "the user is told why");
    press(&mut u, "Sizes");
    press(&mut u, "Insert instance");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(links(&u).len(), 1);
}

/// The preview takes its orientation from the destination, even when the main is in a turned frame.
#[test]
fn a_variant_previews_with_the_destination_orientation() {
    let mut s = Session::new();
    let a = ok(&mut s, "frame.create", json!({"name": "Size=Wide", "width": 80, "height": 10}))["id"].clone();
    let b = ok(&mut s, "frame.create", json!({"name": "Size=Narrow", "y": 50, "width": 10, "height": 10}))["id"].clone();
    let set = ok(&mut s, "component.createSet", json!({"ids": [a, b]}))["id"].clone();
    let holder = ok(&mut s, "object.frameSelection", json!({"ids": [set]}))["id"].clone();
    ok(&mut s, "node.set", json!({"id": holder, "props": {"rotation": 45}}));
    let doc = s.doc().unwrap();
    let wide = doc.nodes().find(|n| n.name == "Size=Wide").unwrap().id;
    s.ds_mut().unwrap().view.cx = 500.0;
    let shape = |d: &reissbrett_doc::Document, id| {
        let p = super::thumbnail_pixmap(d, id, 64.0).unwrap();
        p.width() as f32 / p.height() as f32
    };
    assert!(shape(s.doc().unwrap(), wide) < 2.0, "turned on the page, its bounds are near square");
    let (preview, instance) = super::preview_instance(&s, &super::Source::Local, wide).unwrap();
    assert!(shape(&preview, instance) > 4.0, "upright, it is as wide as it is drawn");

    let frame = ok(&mut s, "frame.create", json!({"x": 500, "width": 200, "height": 200}))["id"].clone();
    ok(&mut s, "node.set", json!({"id": frame, "props": {"rotation": 45}}));
    let center = s.doc().unwrap().world_bounds(reissbrett_engine::params::id_of(&frame).unwrap()).unwrap().center();
    let view = &mut s.ds_mut().unwrap().view;
    (view.cx, view.cy) = (center.x, center.y);
    let (preview, shown) = super::preview_instance(&s, &super::Source::Local, wide).unwrap();
    let placed = ok(&mut s, "instance.place", json!({"component": wide, "x": center.x, "y": center.y}));
    assert_eq!(placed["parent"], frame);
    let instance = reissbrett_engine::params::id_of(&placed["id"]).unwrap();
    assert!(shape(&preview, shown) < 2.0);
    assert_eq!(shape(&preview, shown), shape(s.doc().unwrap(), instance));
}

/// A component named `name` whose description is `description`.
fn component(s: &mut Session, name: &str, description: &str) -> Value {
    let f = ok(s, "frame.create", json!({"width": 40, "height": 40, "name": name}))["id"].clone();
    let c = ok(s, "component.create", json!({"ids": [f]}))["id"].clone();
    ok(s, "node.set", json!({"id": c, "props": {"description": description}}));
    c
}

fn found(u: &Ui, q: &str) -> (Vec<String>, Vec<String>) {
    let doc = u.app.session.doc().unwrap();
    let l = build_listing(&u.app, doc, q, None, (0, 0, q.to_string(), None, 0));
    let names = |f: &[super::Folder]| f.iter().flat_map(|f| f.tiles.iter().map(|t| t.name.clone())).collect();
    (names(&l.local), l.libraries.iter().flat_map(|s| names(&s.tiles)).collect())
}

/// The listing the panel last cached.
fn listing(u: &Ui) -> std::sync::Arc<Listing> {
    u.ctx.data(|d| d.get_temp::<std::sync::Arc<Listing>>(egui::Id::unique("asset_listing"))).expect("a cached listing")
}

/// The library of each component `l` lists, and how many local components it lists.
fn sources(l: &Listing) -> (Vec<String>, usize) {
    let libs = l.libraries.iter().flat_map(|s| s.tiles.iter().flat_map(|f| f.tiles.iter().map(|_| s.id.clone()))).collect();
    (libs, l.local.iter().map(|f| f.tiles.len()).sum())
}

/// The texts the next frame draws.
fn shown(u: &mut Ui) -> Vec<(String, egui::Pos2, egui::Vec2)> {
    texts(&flat(&u.frame_output(vec![]).shapes))
}

/// The middle of the leftmost `label` in `t` (menu rows pad their text with spaces).
fn text_centre(t: &[(String, egui::Pos2, egui::Vec2)], label: &str) -> egui::Pos2 {
    t.iter()
        .filter(|(s, _, _)| s.trim() == label)
        .min_by(|a, b| a.1.x.total_cmp(&b.1.x))
        .map(|(_, p, size)| *p + *size / 2.0)
        .unwrap_or_else(|| panic!("{label} is not shown: {t:?}"))
}

/// Click the text `label` where the next frame draws it.
fn click_text(u: &mut Ui, label: &str) {
    let t = shown(u);
    click(u, text_centre(&t, label));
}

#[test]
fn same_named_files_are_told_apart_by_their_folders() {
    let others = ["C:\\work\\one\\kit.figcraft".to_string(), "/home/a/b/two/kit.figcraft".to_string()];
    assert_eq!(super::distinct_ending("/home/a/c/two/kit.figcraft", &others), "c/two/kit.figcraft");
    assert_eq!(super::distinct_ending("D:\\x\\card.figcraft", &others), "card.figcraft", "the file name alone when it differs");
}

/// Through the panel: two libraries with the same name and file name, in different folders,
/// both publish Badge. Choosing the second (told apart by its folder) and searching lists and
/// inserts its Badge alone; going back to all libraries with the search kept lists both
/// again, and both stay enabled.
#[test]
fn a_chosen_library_alone_lists_and_inserts_its_search_matches() {
    let dir = std::env::temp_dir().join(format!("reissbrett-asset-library-filter-{}", std::process::id()));
    let mut s = Session::new();
    component(&mut s, "Badge", "");
    let mut ids = Vec::new();
    for kit in ["one", "two"] {
        std::fs::create_dir_all(dir.join(kit)).unwrap();
        let path = dir.join(kit).join("kit.figcraft").to_string_lossy().into_owned();
        let mut k = Session::new();
        component(&mut k, "Badge", "");
        ids.push(ok(&mut k, "library.publish", json!({}))["id"].as_str().unwrap().to_string());
        ok(&mut k, "file.saveAs", json!({"path": path}));
        ok(&mut s, "library.add", json!({"path": path}));
        s.libraries.load(&path).unwrap();
    }
    let mut u = Ui::new(s);
    u.app.ui.left_tab = crate::LeftTab::Assets;
    assert_ne!(ids[0], ids[1]);
    let enabled = &u.app.session.doc().unwrap().libraries.enabled;
    assert_eq!(enabled[0].name, enabled[1].name, "the libraries share a name");
    let second_label = format!("{} (two/kit.figcraft)", enabled[1].name);

    // Where the dropdown is (its label may later be shortened to fit).
    let dropdown = text_centre(&shown(&mut u), "All libraries");
    click(&mut u, dropdown);
    click_text(&mut u, &second_label);
    click_text(&mut u, "Search assets");
    u.frame(vec![egui::Event::Text("Badge".into())]);
    let t = shown(&mut u);
    let l = listing(&u);
    assert_eq!((l.key.2.as_str(), &l.key.3), ("badge", &Some(Source::Library(ids[1].clone()))), "searching the second library");
    assert_eq!(sources(&l), (vec![ids[1].clone()], 0), "only the second library's Badge");
    // Result tiles are below the source dropdown; the search field also paints "Badge".
    let mut tiles = t.iter().filter(|(s, p, _)| s == "Badge" && p.x < 320.0 && p.y > dropdown.y);
    let (_, pos, size) = tiles.next().expect("a Badge tile below the dropdown");
    assert!(tiles.next().is_none(), "only one Badge tile shows: {t:?}");
    let before = u.app.session.ds().unwrap().doc.clone();
    click(&mut u, *pos + *size / 2.0 - egui::vec2(0.0, 30.0));
    let ds = u.app.session.ds().unwrap();
    let placed = ds.selection.first().copied().filter(|i| before.node(*i).is_none()).expect("the click inserts a new layer and selects it");
    let Some(reissbrett_doc::NodeKind::Instance { component, .. }) = ds.doc.node(placed).map(|n| &n.kind) else { panic!("not an instance") };
    let from = ds.doc.libraries.components.iter().find(|c| c.root == *component).map(|c| c.library.clone());
    assert_eq!(from, Some(ids[1].clone()), "an instance of the second library's Badge");

    click(&mut u, dropdown);
    click_text(&mut u, "All libraries");
    u.frame(vec![]);
    let l = listing(&u);
    assert_eq!((l.key.2.as_str(), &l.key.3), ("badge", &None), "the search is kept");
    let (libs, local) = sources(&l);
    assert!(ids.iter().all(|i| libs.contains(i)) && local == 1, "both libraries and this file again: {libs:?} {local}");
    assert_eq!(u.app.session.doc().unwrap().libraries.enabled.len(), 2, "both stay enabled");
    // Placing reads the library file again, so it is removed only at the end.
    let _ = std::fs::remove_dir_all(&dir);
}

/// The search finds a description, and the chosen source narrows the matches.
#[test]
fn the_search_reads_descriptions_within_the_chosen_source() {
    let mut s = Session::new();
    component(&mut s, "Button", "Primary call to action");
    component(&mut s, "Card", "");
    let u = Ui::new(s);
    assert_eq!(found(&u, "call to action").0, ["Button"]);
    assert_eq!(found(&u, "card").0, ["Card"]);
    let doc = u.app.session.doc().unwrap();
    let only = Source::Library("none".into());
    let l = build_listing(&u.app, doc, "call", Some(&only), (0, 0, "call".into(), Some(only.clone()), 0));
    assert!(l.local.is_empty(), "this file isn't the chosen source");
}
