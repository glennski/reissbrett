//! The Context tab and the cards on the canvas, driven through egui headless: the rail tab lists
//! every entry with the state its icon stands for, an entry opens in the one editor (a pop-up, or
//! inside a large card), typing is one undo step, Show on canvas switches the page and brings the card into view, a bound card follows
//! its layer, and Save a copy says what a copy without context leaves out.

use egui::{Event, Pos2};
use reissbrett_doc::NodeId;
use reissbrett_engine::Session;
use serde_json::{Value, json};

use crate::LeftTab;
use crate::layers_drag_tests::Ui;

fn ex(s: &mut Session, id: &str, p: Value) -> Value {
    s.execute(id, &p).unwrap()
}

/// The accessibility tree's node named `label`: its centre and description, if drawn.
fn node(u: &mut Ui, label: &str) -> Option<(Pos2, String)> {
    let tree = u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
    let n = tree.into_iter().map(|(_, n)| n).find(|n| n.label() == Some(label))?;
    let b = n.bounds()?;
    Some((Pos2::new(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32), n.description().unwrap_or_default().to_string()))
}

fn click(u: &mut Ui, at: Pos2) {
    u.button(at, true);
    u.button(at, false);
    u.frame(vec![]);
}

fn ui_with_entries() -> (Ui, [u64; 3], u64) {
    let mut s = Session::new();
    let f = ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 200, "height": 100, "name": "Hero"}))["id"].as_u64().unwrap();
    let rail = ex(&mut s, "context.add", json!({"title": "Principles", "markdown": "# Calm"}))["id"].as_u64().unwrap();
    let free = ex(&mut s, "context.add", json!({"title": "Tone", "markdown": "friendly", "x": 40, "y": 160}))["id"].as_u64().unwrap();
    let bound = ex(&mut s, "context.add", json!({"title": "Note", "markdown": "on the hero", "target": f}))["id"].as_u64().unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    (u, [rail, free, bound], f)
}

#[test]
fn the_rail_tab_lists_every_entry_and_names_its_state() {
    let (mut u, _, _) = ui_with_entries();
    let (tab, _) = node(&mut u, "Context").expect("a Context tab on the rail");
    click(&mut u, tab);
    assert_eq!(u.app.ui.left_tab, LeftTab::Context);
    let states: Vec<String> = ["Principles", "Tone", "Note"].iter().map(|n| node(&mut u, n).unwrap_or_else(|| panic!("{n} is listed")).1).collect();
    assert!(states[0] != states[1] && states[1] != states[2] && states[0] != states[2], "the three states read differently: {states:?}");
    assert!(states[2].contains("Hero"), "a bound entry names its layer: {}", states[2]);
}

#[test]
fn an_entry_opens_in_the_editor_and_typing_is_one_undo_step() {
    let (mut u, [rail, ..], _) = ui_with_entries();
    crate::context_panel::open_editor(&mut u.app, rail);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert_eq!(u.app.inspect()["context"]["selected"], json!(rail));
    let before = u.app.session.ds().unwrap().history.undo.len();
    u.frame(vec![Event::Text(" and quiet".into())]);
    assert_eq!(u.app.session.ds().unwrap().history.undo.len(), before, "typing waits in the editor, not in the document");
    crate::context_panel::flush(&mut u.app);
    let doc = u.app.session.doc().unwrap();
    assert!(doc.context_entry(rail).unwrap().markdown.contains(" and quiet"));
    assert_eq!(u.app.session.ds().unwrap().history.undo.len(), before + 1, "one burst of typing is one undo step");
    ex(&mut u.app.session, "edit.undo", json!({}));
    assert_eq!(u.app.session.doc().unwrap().context_entry(rail).unwrap().markdown, "# Calm");
}

#[test]
fn show_on_canvas_switches_the_page_and_brings_the_card_into_view() {
    let mut s = Session::new();
    let first = s.page().unwrap();
    let second = ex(&mut s, "page.add", json!({"name": "Other"}))["id"].as_u64().unwrap();
    ex(&mut s, "page.select", json!({"id": second}));
    let id = ex(&mut s, "context.add", json!({"title": "Far", "markdown": "x", "x": 5000, "y": 4000}))["id"].as_u64().unwrap();
    ex(&mut s, "page.select", json!({"id": first.0}));
    let mut u = Ui::new(s);
    assert_eq!(u.app.session.page().unwrap(), first);
    let ctx = u.ctx.clone();
    crate::context_panel::show_on_canvas(&mut u.app, &ctx, id);
    u.frame(vec![]);
    assert_eq!(u.app.session.page().unwrap().0, second, "the page of the card is shown");
    let at = u.app.to_screen(5000.0, 4000.0);
    assert!(u.app.canvas.rect.contains(at), "the card's corner is on the canvas: {at:?} in {:?}", u.app.canvas.rect);
    assert!(u.app.ui.context.flash.is_some_and(|f| f.0 == id), "the card is outlined for a moment");
}

#[test]
fn a_bound_card_follows_its_layer_and_the_entry_stays_when_the_layer_goes() {
    let (mut u, _, f) = ui_with_entries();
    let (before, _) = node(&mut u, "Note").expect("the bound card is on the canvas");
    // To the left: a card right of the layer may already be held at the canvas's edge.
    ex(&mut u.app.session, "node.set", json!({"id": f, "props": {"x": -300}}));
    u.frame(vec![]);
    let (after, _) = node(&mut u, "Note").expect("still there");
    assert!(after.x < before.x - 50.0, "the card moved with its layer: {before:?} to {after:?}");
    ex(&mut u.app.session, "edit.delete", json!({"ids": [f]}));
    u.frame(vec![]);
    assert!(node(&mut u, "Note").is_none(), "the card left the canvas with its layer");
    u.app.ui.left_tab = LeftTab::Context;
    u.frame(vec![]);
    assert!(node(&mut u, "Note").is_some(), "the entry is still in the list");
    assert_eq!(u.app.session.doc().unwrap().context.len(), 3);
}

#[test]
fn the_menu_entry_adds_an_entry_and_opens_it_in_the_tab() {
    let mut u = Ui::new(Session::new());
    crate::menus::invoke(&mut u.app, "context.add");
    u.frame(vec![]);
    let doc = u.app.session.doc().unwrap();
    assert_eq!(doc.context.len(), 1);
    assert_eq!(u.app.ui.left_tab, LeftTab::Context);
    assert_eq!(u.app.inspect()["context"]["selected"], json!(doc.context[0].id));
}

#[test]
fn save_a_copy_asks_first_only_when_the_file_has_context() {
    let mut u = Ui::new(Session::new());
    u.app.save_copy_dialog();
    assert!(u.app.ui.context.copy.is_none(), "a file without context entries goes straight to the file picker");
    ex(&mut u.app.session, "context.add", json!({"title": "Tone"}));
    u.app.save_copy_dialog();
    assert!(u.app.ui.context.copy.is_some(), "with entries the dialog says what a copy leaves out first");
}

#[test]
fn typing_waiting_in_the_editor_lands_before_the_next_command() {
    let (mut u, [rail, ..], _) = ui_with_entries();
    crate::context_panel::open_editor(&mut u.app, rail);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u.frame(vec![Event::Text(" and quiet".into())]);
    assert_eq!(u.app.session.doc().unwrap().context_entry(rail).unwrap().markdown, "# Calm", "still waiting in the editor");
    // Any other command (a save, an undo) goes through the app and sees the typing first.
    u.app.run("view.zoomIn", json!({}));
    assert!(u.app.session.doc().unwrap().context_entry(rail).unwrap().markdown.contains(" and quiet"));
    assert_eq!(u.app.inspect()["context"]["pending"], json!(false));
}

#[test]
fn a_card_at_the_canvas_edge_stays_inside_the_canvas() {
    let mut s = Session::new();
    ex(&mut s, "context.add", json!({"title": "Edge", "markdown": "x", "x": 0, "y": 0}));
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.frame(vec![]);
    let canvas = u.app.canvas.rect;
    // Pan so that the card's corner sits 100 points inside the right edge, so that its width would cross the edge.
    let p = u.app.to_page(egui::pos2(canvas.max.x - 100.0, canvas.min.y + 60.0));
    let id = u.app.session.doc().unwrap().context[0].id;
    ex(&mut u.app.session, "context.move", json!({"id": id, "x": p.x, "y": p.y}));
    u.frame(vec![]);
    u.frame(vec![]);
    assert!(node(&mut u, "Edge").is_some(), "the card is drawn");
    let tree = u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes;
    let n = tree.into_iter().map(|(_, n)| n).find(|n| n.label() == Some("Edge")).unwrap();
    let b = n.bounds().unwrap();
    assert!(b.x1 as f32 <= canvas.max.x + 1.0, "the card ends inside the canvas: {b:?} in {canvas:?}");
}

/// The accessibility tree of the next frame.
fn tree(u: &mut Ui) -> Vec<egui::accesskit::Node> {
    u.frame_output(vec![]).platform_output.accesskit_update.unwrap().nodes.into_iter().map(|(_, n)| n).collect()
}

fn key(k: egui::Key) -> Event {
    Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: Default::default() }
}

#[test]
fn file_save_a_copy_opens_the_dialog_that_says_what_a_copy_leaves_out() {
    let mut u = Ui::new(Session::new());
    ex(&mut u.app.session, "context.add", json!({"title": "Tone"}));
    crate::menus::invoke(&mut u.app, "file.saveCopy");
    assert!(u.app.ui.context.copy.is_some(), "the menu item asks which kind of copy first");
    assert!(u.app.ui.last_error.is_none(), "it did not run the command without a path: {:?}", u.app.ui.last_error);
}

#[test]
fn a_menu_invoke_does_not_report_the_error_of_an_earlier_call() {
    let mut u = Ui::new(Session::new());
    u.app.ui.last_error = Some("invalid parameters for `file.saveCopy`: `path` must be a string".into());
    let (tx, rx) = std::sync::mpsc::channel();
    u.app.control_queue.push(crate::control::ControlRequest {
        roots: None,
        id: json!(1),
        method: "ui.menu.invoke".into(),
        params: json!({"id": "context.add"}),
        reply: tx,
        state: Default::default(),
    });
    u.frame(vec![]);
    let reply = rx.try_recv().expect("the call is answered").result.expect("it ran");
    assert_eq!(reply["lastError"], json!(null), "the old error is not this item's: {reply}");
}

#[test]
fn the_export_dialog_with_context_entries_fits_a_short_window_and_scrolls() {
    let (mut u, ..) = ui_with_entries();
    for i in 0..6 {
        ex(&mut u.app.session, "context.add", json!({"title": format!("More {i}")}));
    }
    u.screen = egui::vec2(1440.0, 520.0);
    u.app.ui.export_preview = true;
    for _ in 0..3 {
        u.frame(vec![]);
    }
    // The window's id is its title's (`egui::Window::new`).
    let r = u.ctx.memory(|m| m.area_rect(egui::Id::unique(Some(crate::i18n::tr("Export"))))).expect("the dialog is open");
    assert!(r.min.y >= 0.0 && r.max.y <= u.screen.y, "the dialog stays inside the window: {r:?}");
}

#[test]
fn the_export_dialog_says_above_the_formats_that_a_fig_export_leaves_context_out() {
    let (mut u, ..) = ui_with_entries();
    u.app.ui.export_preview = true;
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let hint = crate::i18n::trn("A .fig export leaves out {n} context entries of this file. Which ones is listed at the end of this dialog.", 3, &[]);
    let (hint_at, _) = node(&mut u, &hint).expect("the hint is in the dialog");
    let (first_format, _) = node(&mut u, "SVG").expect("a format row");
    assert!(hint_at.y < first_format.y, "the hint comes before the format rows: {hint_at:?} and {first_format:?}");
}

#[test]
fn show_on_canvas_gives_the_card_the_keyboard_and_the_arrows_move_it() {
    let (mut u, [_, free, _], _) = ui_with_entries();
    let at = |u: &Ui| match u.app.session.doc().unwrap().context_site(u.app.session.doc().unwrap().context_entry(free).unwrap()) {
        reissbrett_doc::ContextSite::Canvas { x, .. } => x,
        other => panic!("a free card: {other:?}"),
    };
    let before = at(&u);
    let ctx = u.ctx.clone();
    crate::context_panel::show_on_canvas(&mut u.app, &ctx, free);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert_eq!(u.app.ui.context.card_focus, None, "the keyboard was handed over once the card was drawn");
    u.frame(vec![key(egui::Key::ArrowRight)]);
    u.frame(vec![]);
    assert!(at(&u) > before, "an arrow key moved the card: {before} to {}", at(&u));
}

/// The card's header with the keyboard keeps it: an arrow key moves the card and not egui's focus to
/// the next control.
#[test]
fn the_arrows_move_the_card_and_leave_the_keyboard_on_its_header() {
    let (mut u, [_, free, _], _) = ui_with_entries();
    let head = egui::Id::unique(("context_card_head", free));
    let y = |u: &Ui| match u.app.session.doc().unwrap().context_site(u.app.session.doc().unwrap().context_entry(free).unwrap()) {
        reissbrett_doc::ContextSite::Canvas { y, .. } => y,
        other => panic!("a free card: {other:?}"),
    };
    let before = y(&u);
    let ctx = u.ctx.clone();
    crate::context_panel::show_on_canvas(&mut u.app, &ctx, free);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(head), "Show on canvas gave the header the keyboard");
    for _ in 0..3 {
        u.frame(vec![key(egui::Key::ArrowDown)]);
        u.frame(vec![]);
    }
    assert!(y(&u) > before, "the card moved down: {before} to {}", y(&u));
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(head), "the keyboard stayed on the header");
}

/// F6 on the canvas goes through the cards' headers, so a free card is reachable by keyboard
/// without Show on canvas; after the last one it goes on to the next region, and Shift+F6 goes back.
#[test]
fn f6_on_the_canvas_steps_through_the_card_headers() {
    let (mut u, [_, free, bound], _) = ui_with_entries();
    let heads = [free, bound].map(|id| egui::Id::unique(("context_card_head", id)));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let canvas = crate::a11y::canvas_id(&u.ctx).expect("the canvas is drawn");
    u.ctx.memory_mut(|m| m.request_focus(canvas));
    u.frame(vec![]);
    let f6 = |u: &mut Ui, shift: bool| {
        let modifiers = if shift { egui::Modifiers::SHIFT } else { egui::Modifiers::NONE };
        let k = |pressed| Event::Key { key: egui::Key::F6, physical_key: None, pressed, repeat: false, modifiers };
        u.frame(vec![k(true), k(false)]);
        u.ctx.memory(|m| m.focused())
    };
    assert_eq!(f6(&mut u, false), Some(heads[0]), "the first card");
    assert_eq!(f6(&mut u, false), Some(heads[1]), "the next card");
    let after = f6(&mut u, false);
    assert!(after.is_some() && !heads.contains(&after.unwrap()), "past the last card F6 leaves the canvas: {after:?}");
    // Back: Shift+F6 from the region after the canvas returns to the canvas, then the cards in reverse.
    u.app.ui.nav.region = crate::a11y::Region::Canvas;
    u.ctx.memory_mut(|m| m.request_focus(heads[1]));
    u.frame(vec![]);
    assert_eq!(f6(&mut u, true), Some(heads[0]));
    assert_eq!(f6(&mut u, true), Some(canvas));
}

#[test]
fn each_cards_buttons_name_the_card() {
    let (mut u, ..) = ui_with_entries();
    for name in ["Edit Tone", "More for Tone", "Edit Note", "More for Note"] {
        assert!(node(&mut u, name).is_some(), "a button named {name}");
    }
    assert!(node(&mut u, "Edit").is_none(), "no two cards share one button name");
}

#[test]
fn a_preview_exposes_headings_and_list_items_to_a_screen_reader() {
    use egui::accesskit::Role;
    let mut s = Session::new();
    ex(&mut s, "context.add", json!({"title": "Plan", "markdown": "# Big\n- one\n- two", "x": 40, "y": 120}));
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let nodes = tree(&mut u);
    let heading = nodes.iter().find(|n| n.role() == Role::Heading && n.label() == Some("Big")).expect("a heading named Big");
    assert_eq!(heading.level(), Some(1));
    let mut items: Vec<_> = nodes.iter().filter(|n| n.role() == Role::ListItem).filter_map(|n| n.label()).collect();
    // The tree lists its nodes in no particular order.
    items.sort_unstable();
    assert_eq!(items, ["one", "two"]);
    assert!(nodes.iter().all(|n| n.label() != Some("•")), "the bullet is not read out on its own");
}

#[test]
fn the_formatting_buttons_work_in_both_views_and_show_the_active_format() {
    use egui::accesskit::{Role, Toggled};
    let (mut u, [rail, ..], _) = ui_with_entries();
    crate::context_panel::open_editor(&mut u.app, rail);
    for markdown in [false, true] {
        u.app.ui.context.markdown = markdown;
        for _ in 0..3 {
            u.frame(vec![]);
        }
        let nodes = tree(&mut u);
        let bold = nodes.iter().find(|n| n.label() == Some("Bold")).expect("the Bold button is named Bold");
        assert_eq!(bold.role(), Role::Button);
        assert!(!bold.is_disabled(), "it works in the {} view", if markdown { "Markdown" } else { "formatted" });
        assert_eq!(bold.toggled(), Some(Toggled::False), "and says whether the text at the cursor is bold");
        let field = nodes.iter().find(|n| n.role() == Role::MultilineTextInput).expect("the text is a multi-line text box");
        assert!(field.label().is_some_and(|l| !l.is_empty()), "with a name");
    }
}

#[test]
fn switching_between_formatted_and_markdown_keeps_what_was_typed_and_its_marks() {
    let (mut u, [rail, ..], _) = ui_with_entries();
    crate::context_panel::open_editor(&mut u.app, rail);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    u.frame(vec![Event::Text(" and **quiet**".into())]);
    let typed = u.app.inspect()["context"]["text"].clone();
    assert!(typed.as_str().is_some_and(|t| t.contains(" and **quiet**")), "the marks are in the one source: {typed}");
    for markdown in [true, false, true, false] {
        u.app.ui.context.markdown = markdown;
        for _ in 0..2 {
            u.frame(vec![]);
        }
        let c = u.app.inspect()["context"].clone();
        assert_eq!(c["mode"], json!(if markdown { "markdown" } else { "formatted" }));
        assert_eq!(c["text"], typed, "no view changes the text");
    }
}

/// Dragging the corner grip resizes the card (one command, one undo step); dragging in its text
/// moves and resizes nothing; the focused grip resizes with the arrows.
#[test]
fn a_card_is_resized_by_its_grip_and_not_moved_by_its_text() {
    let mut s = Session::new();
    let id = ex(&mut s, "context.add", json!({"title": "Plan", "markdown": "some words to select here", "x": 0, "y": 0}))["id"].as_u64().unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    let p = u.app.to_page(u.app.canvas.rect.min + egui::vec2(80.0, 80.0));
    ex(&mut u.app.session, "context.move", json!({"id": id, "x": p.x, "y": p.y}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let entry = |u: &Ui| u.app.session.doc().unwrap().context_entry(id).unwrap().clone();
    let drag = |u: &mut Ui, from: Pos2, by: egui::Vec2| {
        u.frame(vec![Event::PointerMoved(from)]);
        u.button(from, true);
        for k in [0.5, 1.0] {
            u.frame(vec![Event::PointerMoved(from + by * k)]);
        }
        u.button(from + by, false);
        for _ in 0..2 {
            u.frame(vec![]);
        }
    };
    let before = entry(&u);
    // Below the header, where the text is.
    let text = u.app.to_screen(p.x, p.y) + egui::vec2(40.0, 90.0);
    drag(&mut u, text, egui::vec2(60.0, 0.0));
    assert_eq!((entry(&u).placement, entry(&u).size), (before.placement.clone(), None), "selecting text moves nothing");
    let undo = u.app.session.ds().unwrap().history.undo.len();
    let (grip, _) = node(&mut u, "Resize Plan").expect("the corner grip");
    drag(&mut u, grip, egui::vec2(60.0, 40.0));
    assert_eq!(entry(&u).size, Some([500.0, 238.0]));
    assert_eq!(entry(&u).placement, before.placement, "resizing does not move it");
    assert_eq!(u.app.session.ds().unwrap().history.undo.len(), undo + 1, "one drag is one undo step");
    u.ctx.memory_mut(|m| m.request_focus(egui::Id::unique(("context_card_corner", id))));
    u.frame(vec![]);
    u.frame(vec![key(egui::Key::ArrowRight)]);
    u.frame(vec![]);
    assert_eq!(entry(&u).size, Some([508.0, 238.0]), "the arrows resize");
}

/// A card with room for it, or not, `[width, height]` large, at the top left of the canvas.
fn ui_with_card(size: [f64; 2]) -> (Ui, u64) {
    let mut s = Session::new();
    let id = ex(&mut s, "context.add", json!({"title": "Plan", "markdown": "start", "x": 0, "y": 0}))["id"].as_u64().unwrap();
    ex(&mut s, "context.resize", json!({"id": id, "width": size[0], "height": size[1]}));
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    let p = u.app.to_page(u.app.canvas.rect.min + egui::vec2(20.0, 20.0));
    ex(&mut u.app.session, "context.move", json!({"id": id, "x": p.x, "y": p.y}));
    for _ in 0..3 {
        u.frame(vec![]);
    }
    (u, id)
}

fn frames(u: &mut Ui) {
    for _ in 0..3 {
        u.frame(vec![]);
    }
}

fn text_of(u: &Ui, id: u64) -> String {
    u.app.session.doc().unwrap().context_entry(id).unwrap().markdown.clone()
}

#[test]
fn a_small_card_edits_in_the_pop_up_and_closing_returns_the_keyboard_to_it() {
    let (mut u, id) = ui_with_card([440.0, 198.0]);
    let tab = u.app.ui.left_tab;
    let (edit, _) = node(&mut u, "Edit Plan").expect("the card's Edit button");
    click(&mut u, edit);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!("popup"));
    assert_eq!(u.app.ui.left_tab, tab, "the sidebar stays as it is");
    u.frame(vec![Event::Text(" more".into())]);
    assert_eq!(text_of(&u, id), "start", "typing waits in the editor");
    let (done, _) = node(&mut u, "Done").expect("Done");
    click(&mut u, done);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!(null));
    assert!(text_of(&u, id).contains(" more"), "closing keeps what was typed");
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(egui::Id::unique(("context_card_head", id))), "back on the card");
}

#[test]
fn a_large_card_is_edited_in_place_and_shrinking_it_goes_on_in_the_pop_up() {
    let (mut u, id) = ui_with_card([600.0, 360.0]);
    let (edit, _) = node(&mut u, "Edit Plan").expect("the card's Edit button");
    click(&mut u, edit);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!("card"));
    assert!(node(&mut u, "Bold").is_some() && node(&mut u, "Done").is_some(), "the toolbar and Done are in the card");
    u.frame(vec![Event::Text(" inline".into())]);
    // The same text, not yet in the document, goes on in the pop-up.
    ex(&mut u.app.session, "context.resize", json!({"id": id, "width": 300, "height": 200}));
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!("popup"));
    assert!(u.app.inspect()["context"]["text"].as_str().is_some_and(|t| t.contains(" inline")));
    u.frame(vec![key(egui::Key::Escape)]);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!(null), "Escape closes");
    assert!(text_of(&u, id).contains(" inline"));
}

#[test]
fn escape_closes_the_editor_in_the_card() {
    let (mut u, id) = ui_with_card([600.0, 360.0]);
    let (edit, _) = node(&mut u, "Edit Plan").expect("the card's Edit button");
    click(&mut u, edit);
    frames(&mut u);
    u.frame(vec![Event::Text(" inline".into())]);
    u.frame(vec![key(egui::Key::Escape)]);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!(null));
    assert!(text_of(&u, id).contains(" inline"));
}

#[test]
fn open_on_canvas_places_the_same_entry_and_long_text_leaves_done_in_reach() {
    let (mut u, [rail, ..], _) = ui_with_entries();
    ex(&mut u.app.session, "context.edit", json!({"id": rail, "markdown": "line\n\n".repeat(200)}));
    u.screen = egui::vec2(900.0, 500.0);
    frames(&mut u);
    crate::context_panel::open_editor(&mut u.app, rail);
    frames(&mut u);
    let (done, _) = node(&mut u, "Done").expect("Done");
    let (bold, _) = node(&mut u, "Bold").expect("the toolbar");
    assert!(done.y < 500.0 && bold.y > 0.0 && bold.y < done.y, "both stay in the window: {bold:?} {done:?}");
    let (open, _) = node(&mut u, "Open on canvas").expect("Open on canvas");
    click(&mut u, open);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!(null));
    let doc = u.app.session.doc().unwrap();
    assert_eq!(doc.context.len(), 3, "no copy");
    assert!(matches!(doc.context_site(doc.context_entry(rail).unwrap()), reissbrett_doc::ContextSite::Canvas { .. }));
}

/// The Context tab open on [`ui_with_entries`].
fn sidebar() -> (Ui, [u64; 3], u64) {
    let (mut u, ids, f) = ui_with_entries();
    u.app.ui.left_tab = LeftTab::Context;
    frames(&mut u);
    (u, ids, f)
}

fn press(u: &mut Ui, label: &str) {
    let (at, _) = node(u, label).unwrap_or_else(|| panic!("{label} is drawn"));
    click(u, at);
    frames(u);
}

#[test]
fn rows_select_without_an_editor_and_edit_opens_the_pop_up_for_that_entry() {
    use egui::accesskit::Role;
    let (mut u, [rail, free, _], _) = sidebar();
    for (row, id) in [("Principles", rail), ("Tone", free)] {
        press(&mut u, row);
        assert_eq!(u.app.inspect()["context"]["selected"], json!(id));
        assert_eq!(u.app.inspect()["context"]["editor"], json!(null));
        assert!(tree(&mut u).iter().all(|n| n.role() != Role::MultilineTextInput), "no text editor in the list");
    }
    press(&mut u, "Edit");
    let c = u.app.inspect()["context"].clone();
    assert_eq!((c["editor"].clone(), c["selected"].clone(), c["text"].clone()), (json!("popup"), json!(free), json!("friendly")));
}

#[test]
fn closing_the_pop_up_gives_the_keyboard_back_to_the_row() {
    let (mut u, [_, free, _], _) = sidebar();
    let row = egui::Id::unique(("context-row", free));
    // The row itself: the card on the canvas is labelled "Tone" too.
    let at = u.ctx.read_response(row).expect("the row").rect.center();
    click(&mut u, at);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["selected"], json!(free));
    press(&mut u, "Edit");
    u.frame(vec![key(egui::Key::Escape)]);
    frames(&mut u);
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(row), "after Escape");
    press(&mut u, "Edit");
    press(&mut u, "Done");
    assert_eq!(u.ctx.memory(|m| m.focused()), Some(row), "after Done");
}

#[test]
fn the_button_under_the_list_places_a_rail_entry_and_then_shows_it() {
    let (mut u, [rail, ..], _) = sidebar();
    press(&mut u, "Principles");
    assert!(node(&mut u, "Show on canvas").is_none());
    press(&mut u, "Place on canvas");
    assert_eq!(u.app.session.doc().unwrap().context_entry(rail).unwrap().placement.kind(), "canvas");
    assert!(node(&mut u, "Place on canvas").is_none());
    press(&mut u, "Show on canvas");
    assert!(u.app.ui.context.flash.is_some_and(|f| f.0 == rail));
}

#[test]
fn a_rows_menu_takes_a_card_off_the_canvas_and_deletes_with_undo() {
    let (mut u, [_, free, _], _) = sidebar();
    press(&mut u, "Manage Tone");
    press(&mut u, "Remove from canvas");
    assert_eq!(u.app.session.doc().unwrap().context_entry(free).unwrap().placement.kind(), "rail");
    press(&mut u, "Manage Tone");
    assert!(node(&mut u, "Remove from canvas").is_none(), "nothing to take off");
    press(&mut u, "Delete");
    assert!(u.app.session.doc().unwrap().context_entry(free).is_none());
    ex(&mut u.app.session, "edit.undo", json!({}));
    assert_eq!(u.app.session.doc().unwrap().context_entry(free).unwrap().markdown, "friendly");
}

#[test]
fn an_empty_list_offers_the_first_document_and_a_search_without_match_does_not() {
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    u.app.ui.left_tab = LeftTab::Context;
    frames(&mut u);
    assert!(node(&mut u, "Create document").is_some());
    u.app.ui.context.query = "nothing".into();
    ex(&mut u.app.session, "context.add", json!({"title": "Tone"}));
    frames(&mut u);
    assert!(node(&mut u, "Create document").is_none() && node(&mut u, "Tone").is_none());
    u.app.ui.context.query.clear();
    ex(&mut u.app.session, "edit.undo", json!({}));
    frames(&mut u);
    press(&mut u, "Create document");
    assert_eq!(u.app.session.doc().unwrap().context.len(), 1);
    assert_eq!(u.app.inspect()["context"]["editor"], json!("popup"), "and it opens in the editor");
}

#[test]
fn a_long_list_keeps_the_actions_and_the_picked_row_in_view() {
    let mut s = Session::new();
    for i in 0..40 {
        ex(&mut s, "context.add", json!({"title": format!("Entry {i:02}")}));
    }
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    u.screen = egui::vec2(1200.0, 600.0);
    u.app.ui.left_tab = LeftTab::Context;
    let last = u.app.session.doc().unwrap().context[39].id;
    crate::context_panel::select(&mut u.app, Some(last));
    frames(&mut u);
    for label in ["Edit", "Place on canvas", "Export as Markdown…"] {
        let (at, _) = node(&mut u, label).unwrap_or_else(|| panic!("{label} is drawn"));
        assert!(at.y < 600.0, "{label} is in view: {at:?}");
    }
}

#[test]
fn tab_goes_from_a_row_to_its_menu_and_enter_opens_it() {
    let (mut u, [_, free, _], _) = sidebar();
    u.ctx.memory_mut(|m| m.request_focus(egui::Id::unique(("context-row", free))));
    u.frame(vec![]);
    u.frame(vec![key(egui::Key::Tab)]);
    u.frame(vec![]);
    u.frame(vec![key(egui::Key::Enter)]);
    frames(&mut u);
    assert!(node(&mut u, "Remove from canvas").is_some(), "the menu of that entry is open");
}

fn drag(u: &mut Ui, from: Pos2, to: Pos2) {
    u.frame(vec![Event::PointerMoved(from)]);
    u.button(from, true);
    for k in [0.3, 0.6, 1.0] {
        u.frame(vec![Event::PointerMoved(from.lerp(to, k))]);
    }
    u.button(to, false);
    frames(u);
}

/// Two frames and a free card, all in view: the card's screen rect starts at `card`.
fn ui_to_link() -> (Ui, u64, [NodeId; 2]) {
    let mut s = Session::new();
    let ids = ["First", "Second"]
        .map(|n| NodeId(ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 120, "height": 80, "name": n}))["id"].as_u64().unwrap()));
    let card = ex(&mut s, "context.add", json!({"title": "Tone", "markdown": "warm", "x": 0, "y": 0}))["id"].as_u64().unwrap();
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    frames(&mut u);
    // The card at the left of the canvas, the frames to its right, one below the other.
    let origin = u.app.canvas.rect.min;
    let at = u.app.to_page(origin + egui::vec2(20.0, 40.0));
    ex(&mut u.app.session, "context.move", json!({"id": card, "x": at.x, "y": at.y}));
    for (i, id) in ids.iter().enumerate() {
        let p = u.app.to_page(origin + egui::vec2(560.0, 60.0 + 200.0 * i as f32));
        ex(&mut u.app.session, "node.set", json!({"ids": [id], "props": {"x": p.x, "y": p.y}}));
    }
    frames(&mut u);
    (u, card, ids)
}

fn centre(u: &Ui, layer: NodeId) -> Pos2 {
    let b = u.app.session.doc().unwrap().world_bounds(layer).unwrap();
    u.app.to_screen((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0)
}

fn targets(u: &Ui, id: u64) -> Vec<NodeId> {
    u.app.session.doc().unwrap().context_entry(id).unwrap().targets().collect()
}

#[test]
fn dragging_a_cards_dot_onto_a_layer_links_it_and_its_end_moves_the_link() {
    let (mut u, card, [first, second]) = ui_to_link();
    let (dot, _) = node(&mut u, "Link Tone").expect("the card's dot");
    // Onto empty canvas: nothing is linked.
    let empty = u.app.canvas.rect.min + egui::vec2(500.0, 600.0);
    drag(&mut u, dot, empty);
    assert_eq!(targets(&u, card), []);
    let undo = u.app.session.ds().unwrap().history.undo.len();
    let to = centre(&u, first);
    drag(&mut u, dot, to);
    assert_eq!(targets(&u, card), [first]);
    assert_eq!(u.app.session.ds().unwrap().history.undo.len(), undo + 1, "one drag is one undo step");
    // The link's far end, on the facing side of the layer, dragged to the other layer.
    let b = u.app.session.doc().unwrap().world_bounds(first).unwrap();
    let end = u.app.to_screen(b.x0, (b.y0 + b.y1) / 2.0);
    let to = centre(&u, second);
    drag(&mut u, end, to);
    assert_eq!(targets(&u, card), [second]);
    // A further drag from the card's dot adds a second link.
    let (dot, _) = node(&mut u, "Link Tone").unwrap();
    let to = centre(&u, first);
    drag(&mut u, dot, to);
    assert_eq!(targets(&u, card), [second, first]);
    assert!(node(&mut u, "Tone").unwrap().1.contains("First") || node(&mut u, "Tone").unwrap().1.contains("Second"), "the card says what it follows");
}

#[test]
fn enter_on_the_dot_links_the_selected_layer() {
    let (mut u, card, [first, _]) = ui_to_link();
    ex(&mut u.app.session, "select.set", json!({"ids": [first]}));
    frames(&mut u);
    u.ctx.memory_mut(|m| m.request_focus(egui::Id::unique(("context_link", card)).with("dot")));
    u.frame(vec![]);
    u.frame(vec![key(egui::Key::Enter)]);
    frames(&mut u);
    assert_eq!(targets(&u, card), [first]);
}

#[test]
fn hiding_context_leaves_nothing_to_hit_and_the_panel_brings_it_back() {
    let (mut u, card, [first, _]) = ui_to_link();
    ex(&mut u.app.session, "context.bind", json!({"id": card, "target": first}));
    u.app.ui.left_tab = LeftTab::Context;
    frames(&mut u);
    let (head, _) = node(&mut u, "Edit Tone").expect("the card");
    press(&mut u, "Hide context");
    for gone in ["Edit Tone", "More for Tone", "Link Tone", "Resize Tone"] {
        assert!(node(&mut u, gone).is_none(), "{gone} is hidden");
    }
    click(&mut u, head);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!(null), "nothing takes the click");
    assert!(node(&mut u, "Tone").is_some(), "the document stays in the list");
    assert_eq!(targets(&u, card), [first], "and keeps its link");
    press(&mut u, "Show context");
    assert!(node(&mut u, "Edit Tone").is_some(), "the card is back");
    // Jumping to a card from the list brings hidden context back.
    press(&mut u, "Hide context");
    let ctx = u.ctx.clone();
    crate::context_panel::show_on_canvas(&mut u.app, &ctx, card);
    frames(&mut u);
    assert!(node(&mut u, "Edit Tone").is_some());
}

#[test]
fn a_document_added_on_the_canvas_is_written_in_its_card() {
    let mut u = Ui::new(Session::new());
    u.ctx.enable_accesskit();
    frames(&mut u);
    let p = u.app.to_page(u.app.canvas.rect.min + egui::vec2(20.0, 20.0));
    crate::context_panel::add_on_canvas(&mut u.app, Some((p.x, p.y)), None);
    frames(&mut u);
    assert_eq!(u.app.inspect()["context"]["editor"], json!("card"));
    u.frame(vec![Event::Text("Start here".into())]);
    crate::context_panel::flush(&mut u.app);
    let doc = u.app.session.doc().unwrap();
    assert_eq!((doc.context.len(), doc.context[0].markdown.as_str(), doc.context[0].card_size()), (1, "Start here", [560.0, 320.0]));
}

/// Cards out of view are not built, however many there are.
#[test]
fn only_the_cards_in_view_are_drawn() {
    let mut s = Session::new();
    for i in 0..400 {
        ex(&mut s, "context.add", json!({"title": format!("Far {i}"), "x": 100_000 + i * 600, "y": 0}));
    }
    ex(&mut s, "context.add", json!({"title": "Near", "x": 0, "y": 0}));
    let mut u = Ui::new(s);
    u.ctx.enable_accesskit();
    frames(&mut u);
    let p = u.app.to_page(u.app.canvas.rect.min + egui::vec2(40.0, 40.0));
    let near = u.app.session.doc().unwrap().context.last().unwrap().id;
    ex(&mut u.app.session, "context.move", json!({"id": near, "x": p.x, "y": p.y}));
    frames(&mut u);
    let cards: Vec<String> = tree(&mut u).iter().filter_map(|n| n.label().filter(|l| l.starts_with("More for ")).map(str::to_string)).collect();
    assert_eq!(cards, ["More for Near"]);
}
