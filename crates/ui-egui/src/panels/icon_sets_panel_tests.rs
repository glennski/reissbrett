//! The design's icon sets in the Icons tab (RSB-67), driven through egui headless: names, the keys,
//! dragging onto the canvas, and importing by picker and drop.

use std::path::PathBuf;
use std::sync::Arc;

use egui::accesskit::{Role, TreeUpdate};
use egui::{Event, Key, Pos2, pos2, vec2};
use reissbrett_doc::NodeKind;
use reissbrett_engine::Session;
use serde_json::{Value, json};

use super::*;
use crate::layers_drag_tests::Ui;
use crate::{ContentsManyFuture, DialogFuture, PathsFuture, Services};

const HOUSE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M2 12 12 2l10 10v10H2z"/></svg>"#;
const DOT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="6"/></svg>"#;

/// The tree after a frame.
fn tree(u: &mut Ui) -> TreeUpdate {
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    u.frame_output(vec![]).platform_output.accesskit_update.unwrap()
}

/// The middle of the widget named `name` (of role `role`, if given).
fn at(u: &mut Ui, role: Option<Role>, name: &str) -> Pos2 {
    let tree = tree(u);
    let found = tree.nodes.iter().find(|(_, n)| role.is_none_or(|r| n.role() == r) && n.label() == Some(name));
    let b = found.and_then(|(_, n)| n.bounds()).unwrap_or_else(|| panic!("no `{name}` in the panel"));
    pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32)
}

fn click(u: &mut Ui, role: Option<Role>, name: &str) {
    let p = at(u, role, name);
    u.button(p, true);
    u.button(p, false);
    u.frame(vec![]);
}

/// The app showing the Icons tab's design source, after `setup` ran commands.
fn design_tab(setup: impl FnOnce(&mut Session)) -> Ui {
    let mut s = Session::new();
    setup(&mut s);
    let mut u = Ui::new(s);
    u.app.ui.left_tab = crate::LeftTab::Icons;
    u.app.ui.open_left_panel();
    u.frame(vec![]);
    click(&mut u, Some(Role::ComboBox), tr("Source"));
    click(&mut u, None, tr("This design and libraries"));
    u
}

fn import_named(s: &mut Session, names: &[String]) {
    let icons: Vec<Value> =
        names.iter().enumerate().map(|(k, n)| json!({"name": n, "svg": HOUSE.replace("v10H2z", &format!("v{}H2z", k + 1))})).collect();
    s.execute("icons.import", &json!({"set": "Brand", "icons": icons})).unwrap();
    s.execute("select.none", &json!({})).unwrap();
}

fn row_name(name: &str) -> String {
    format!("{name}, Brand · {}", tr("This design"))
}

/// The icons of the file as (set, name), and the first one's entry.
fn listed(u: &mut Ui) -> Vec<Value> {
    u.app.session.execute("icons.sets", &json!({})).unwrap()["icons"].as_array().cloned().unwrap()
}

fn icon_names(u: &mut Ui) -> Vec<String> {
    let mut names: Vec<String> = listed(u).iter().map(|i| i["name"].as_str().unwrap().to_string()).collect();
    names.sort();
    names
}

fn key_of(u: &mut Ui, name: &str) -> String {
    row_key(listed(u).iter().find(|i| i["name"] == name).unwrap())
}

fn press(u: &mut Ui, key: Key) {
    let e = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    u.frame(vec![e(true), e(false)]);
    u.frame(vec![]);
}

/// The instances on the page, however deep: one placed over a frame goes into it.
fn instances(u: &Ui) -> Vec<reissbrett_doc::NodeId> {
    let doc = u.app.session.doc().unwrap();
    let mut below = vec![u.app.session.page().unwrap()];
    let mut found = Vec::new();
    while let Some(id) = below.pop() {
        let node = doc.node(id).unwrap();
        if matches!(node.kind, NodeKind::Instance { .. }) {
            found.push(id);
        } else {
            below.extend(node.children.iter().copied());
        }
    }
    found
}

#[test]
fn the_controls_and_rows_have_names() {
    let mut u = design_tab(|s| import_named(s, &["house".into()]));
    click(&mut u, None, tr("Import options"));
    let tree = tree(&mut u);
    let named = |role: Role, name: &str| tree.nodes.iter().any(|(_, n)| n.role() == role && n.label() == Some(name));
    assert!(named(Role::ComboBox, tr("Source")));
    for field in [tr("Search design icons"), tr("Set name"), tr("Tags, separated by commas"), tr("Licence or source")] {
        assert!(named(Role::TextInput, field), "{field}");
    }
    for button in [tr("Import SVG…"), tr("Import folder…"), tr("Manage libraries"), &row_name("house")] {
        assert!(named(Role::Button, button), "{button}");
    }
    assert!(named(Role::CheckBox, tr("Replace icons of the same name")));
}

#[test]
fn typing_in_the_search_box_narrows_the_rows_and_escape_clears_it() {
    let mut u = design_tab(|s| import_named(s, &["house".into(), "star".into()]));
    let rows = |u: &mut Ui| {
        let tree = tree(u);
        ["house", "star"].map(|n| tree.nodes.iter().any(|(_, node)| node.label() == Some(row_name(n).as_str())))
    };
    assert_eq!(rows(&mut u), [true, true]);
    click(&mut u, Some(Role::TextInput), tr("Search design icons"));
    u.frame(vec![Event::Text("sta".into())]);
    u.frame(vec![]);
    assert_eq!(rows(&mut u), [false, true]);
    press(&mut u, Key::Escape);
    assert_eq!(rows(&mut u), [true, true]);
}

#[test]
fn manage_libraries_opens_the_library_window() {
    let mut u = design_tab(|_| {});
    assert!(!u.app.ui.libraries);
    click(&mut u, Some(Role::Button), tr("Manage libraries"));
    assert!(u.app.ui.libraries);
}

#[test]
fn the_rows_are_one_tab_stop_the_arrows_walk_and_enter_places() {
    let names: Vec<String> = (0..60).map(|k| format!("icon-{k:02}")).collect();
    let mut u = design_tab(|s| import_named(s, &names));
    let ids: Vec<egui::Id> = names.iter().map(|n| row_id(&key_of(&mut u, n))).collect();
    let focused = |u: &Ui| u.ctx.memory(|m| m.focused());
    let search = at(&mut u, Some(Role::TextInput), tr("Search design icons"));
    u.button(search, true);
    u.button(search, false);
    let mut tabs = 0;
    while focused(&u) != Some(ids[0]) && tabs < 40 {
        tabs += 1;
        press(&mut u, Key::Tab);
    }
    assert_eq!(focused(&u), Some(ids[0]), "Tab reaches the first row");
    press(&mut u, Key::ArrowDown);
    assert_eq!(focused(&u), Some(ids[1]), "Down moves to the next row");
    press(&mut u, Key::ArrowUp);
    assert_eq!(focused(&u), Some(ids[0]));
    // Past the rows in view: the list scrolls to the row the keys moved to.
    press(&mut u, Key::End);
    u.frame(vec![]);
    assert_eq!(focused(&u), Some(ids[59]), "End moves to the last row");
    press(&mut u, Key::Tab);
    assert!(!ids.contains(&focused(&u).unwrap_or(egui::Id::unique("none"))), "Tab leaves the list: it is one stop");
    let modifiers = egui::Modifiers::SHIFT;
    let back = |pressed| Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers };
    u.frame_with(vec![back(true), back(false)], modifiers);
    u.frame(vec![]);
    assert_eq!(focused(&u), Some(ids[59]), "and Shift+Tab comes back to the same row");
    press(&mut u, Key::Home);
    u.frame(vec![]);
    assert_eq!(focused(&u), Some(ids[0]));
    assert!(instances(&u).is_empty());
    press(&mut u, Key::Enter);
    assert_eq!(instances(&u).len(), 1, "Enter places a linked instance");
}

#[test]
fn dragging_a_row_onto_the_canvas_places_a_linked_instance_and_escape_cancels() {
    let mut u = design_tab(|s| import_named(s, &["house".into()]));
    let row = at(&mut u, Some(Role::Button), &row_name("house"));
    let to = u.app.canvas.rect.center() + vec2(150.0, 120.0);
    u.drag_to(row, to);
    press(&mut u, Key::Escape);
    u.button(to, false);
    assert!(instances(&u).is_empty(), "Escape cancels the drag");

    u.drag_to(row, to);
    u.button(to, false);
    let placed = instances(&u);
    assert_eq!(placed.len(), 1);
    let ds = u.app.session.ds().unwrap();
    assert_eq!(ds.selection, placed);
    let b = ds.doc.world_bounds(placed[0]).unwrap();
    let want = u.app.to_page(to);
    assert!(((b.x0 + b.x1) / 2.0 - want.x).abs() < 30.0 && ((b.y0 + b.y1) / 2.0 - want.y).abs() < 30.0, "at the pointer: {b:?} vs {want:?}");
}

/// A desktop whose pickers answer with these paths.
struct Picks {
    files: Vec<PathBuf>,
    folder: PathBuf,
}

impl Services for Picks {
    fn pick_open_many(&mut self, _title: &str, _exts: &[&str]) -> PathsFuture {
        Box::pin(std::future::ready(Some(self.files.clone())))
    }
    fn pick_folder(&mut self, _title: &str) -> DialogFuture {
        Box::pin(std::future::ready(Some(self.folder.clone())))
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("reissbrett-icon-panel-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("folder")).unwrap();
    std::fs::write(dir.join("house.svg"), HOUSE).unwrap();
    std::fs::write(dir.join("dot.svg"), DOT).unwrap();
    std::fs::write(dir.join("folder").join("square.svg"), HOUSE.replace("v10H2z", "v3H2z")).unwrap();
    dir
}

#[test]
fn several_picked_files_and_a_folder_are_imported_with_the_options() {
    let dir = scratch("pick");
    let mut u = design_tab(|_| {});
    u.app.services = Box::new(Picks { files: vec![dir.join("house.svg"), dir.join("dot.svg")], folder: dir.join("folder") });
    click(&mut u, None, tr("Import options"));
    click(&mut u, Some(Role::TextInput), tr("Tags, separated by commas"));
    u.frame(vec![Event::Text("home, ui".into())]);
    press(&mut u, Key::Enter);
    click(&mut u, Some(Role::Button), tr("Import SVG…"));
    u.frame(vec![]);
    assert_eq!(icon_names(&mut u), ["dot", "house"]);
    assert!(listed(&mut u).iter().all(|i| i["tags"] == json!(["home", "ui"])), "{:?}", listed(&mut u));
    click(&mut u, Some(Role::Button), tr("Import folder…"));
    u.frame(vec![]);
    assert_eq!(icon_names(&mut u), ["dot", "house", "square"]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_and_a_folder_dropped_on_the_panel_go_into_the_set_not_onto_the_canvas() {
    let dir = scratch("drop");
    let mut u = design_tab(|_| {});
    let over = Event::PointerMoved(at(&mut u, Some(Role::TextInput), tr("Search design icons")));
    let files = [dir.join("house.svg"), dir.join("folder")]
        .into_iter()
        .map(|p| Arc::new(crate::devmode_tail_tests::DroppedBytes(p, Vec::new())) as egui::DroppedFileHandle)
        .collect();
    u.frame_raw(egui::RawInput { events: vec![over], dropped_files: files, ..Default::default() });
    u.frame(vec![]);
    assert_eq!(icon_names(&mut u), ["house", "square"]);
    assert!(u.app.ui.pending_opens.is_empty(), "the canvas imports none of it");
    let _ = std::fs::remove_dir_all(dir);
}

/// A browser: the picker hands over names and contents.
struct Page;

impl Services for Page {
    fn pick_open_many_contents(&mut self, _title: &str, _exts: &[&str]) -> Option<ContentsManyFuture> {
        Some(Box::pin(std::future::ready(Some(vec![
            ("house.svg".to_string(), Ok(HOUSE.as_bytes().to_vec())),
            ("packed.svgz".to_string(), Ok(vec![0x1f, 0x8b, 0xff])),
            ("gone.svg".to_string(), Err("Couldn't read gone.svg.".to_string())),
            ("huge.svg".to_string(), Ok(vec![b' '; 300 * 1024])),
        ]))))
    }
}

#[test]
fn contents_from_a_browser_picker_are_imported_and_what_is_left_out_is_listed() {
    let mut u = design_tab(|_| {});
    u.app.services = Box::new(Page);
    click(&mut u, Some(Role::Button), tr("Import SVG…"));
    u.frame(vec![]);
    assert_eq!(icon_names(&mut u), ["house"]);
    let report = u.ctx.data_mut(|d| d.get_temp_mut_or_default::<State>(state_id()).report.clone());
    for name in ["packed", "gone", "huge"] {
        assert!(report.iter().any(|l| l.contains(name)), "{name}: {report:?}");
    }
}
