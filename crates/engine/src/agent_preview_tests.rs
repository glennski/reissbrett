//! The agent build-up ([`crate::agent_preview`]): the layers an agent made show one after the other,
//! from the outside in, one top-level layer (one screen) at a time. Times are made up (seconds), so
//! every run is the same. The document is always already changed: only what the canvas shows waits.

use reissbrett_doc::NodeId;
use serde_json::{Value, json};

use crate::Session;
use crate::agent_preview::{BASE_PER, DRAW, FADE, Frame, SCREEN_CAP};

fn id(v: &Value) -> NodeId {
    NodeId(v["id"].as_u64().unwrap())
}

/// A session whose canvas wants the preview, with one file open.
fn session() -> Session {
    let mut s = Session::new();
    s.agent_preview.set_enabled(true);
    s
}

fn agent(s: &mut Session, cmd: &str, p: Value) -> Value {
    s.execute_as(Some("Claude"), cmd, &p).unwrap()
}

/// A screen: a frame with `cards` frames in it, each with a rectangle. Returns the layers, the
/// outside ones first: `[screen, card, card, …, rectangle, rectangle, …]`.
fn screen(s: &mut Session, x: i32, cards: usize) -> Vec<NodeId> {
    let kids: Vec<Value> = (0..cards)
        .map(|i| {
            json!({"type": "frame", "x": 10, "y": 10 + 60 * i, "width": 200, "height": 50,
                   "children": [{"type": "rectangle", "x": 5, "y": 5, "width": 40, "height": 40}]})
        })
        .collect();
    let v = agent(s, "node.create", json!({"type": "frame", "x": x, "y": 0, "width": 240, "height": 400, "children": kids}));
    let root = id(&v);
    let doc = s.ds().unwrap().doc.clone();
    let cards: Vec<NodeId> = doc.node(root).unwrap().children.clone();
    let rects: Vec<NodeId> = cards.iter().map(|c| doc.node(*c).unwrap().children[0]).collect();
    std::iter::once(root).chain(cards).chain(rects).collect()
}

/// One canvas frame at `now`.
fn tick(s: &mut Session, now: f64) {
    let (uid, page, current) = {
        let ds = s.ds().unwrap();
        (ds.uid, ds.page, ds.doc.clone())
    };
    s.agent_preview.tick(now, &Frame { uid, page, current: &current });
}

/// Whether the canvas shows `layer` now (at full opacity: a layer not drawn yet is in the document
/// the canvas shows, but invisible).
fn on_canvas(s: &Session, layer: NodeId) -> bool {
    let ds = s.ds().unwrap();
    s.agent_preview.shown(ds.uid).unwrap_or(&ds.doc).node(layer).is_some_and(|n| n.opacity > 0.0)
}

fn opacity_of(s: &Session, layer: NodeId) -> f32 {
    let ds = s.ds().unwrap();
    s.agent_preview.shown(ds.uid).unwrap_or(&ds.doc).node(layer).unwrap().opacity
}

#[test]
fn a_screen_builds_from_the_outside_in_one_layer_after_the_other() {
    let mut s = session();
    let layers = screen(&mut s, 0, 3);
    let (root, cards, rects) = (layers[0], &layers[1..4], &layers[4..]);
    assert!(s.ds().unwrap().doc.contains(root), "the document has all of it at once");
    assert!(layers.iter().all(|l| !on_canvas(&s, *l)), "the canvas shows none of it yet");
    let page = s.ds().unwrap().page;
    tick(&mut s, 0.0);
    assert!(!s.agent_preview.marks(0.0, page).is_empty(), "the first area is being drawn in");
    // Just after the first one is drawn, the screen shows and nothing in it does.
    tick(&mut s, DRAW + 0.01);
    assert!(on_canvas(&s, root));
    assert!(cards.iter().chain(rects).all(|l| !on_canvas(&s, *l)));
    // Layers show in order of depth: no rectangle before every card.
    let mut t = DRAW + 0.01;
    let mut first_rect = None;
    let mut last_card = None;
    while t < 30.0 && layers.iter().any(|l| !on_canvas(&s, *l)) {
        t += 0.02;
        tick(&mut s, t);
        if last_card.is_none() && cards.iter().all(|c| on_canvas(&s, *c)) {
            last_card = Some(t);
        }
        if first_rect.is_none() && rects.iter().any(|r| on_canvas(&s, *r)) {
            first_rect = Some(t);
        }
    }
    assert!(layers.iter().all(|l| on_canvas(&s, *l)), "all of it shows in the end");
    assert!(last_card.unwrap() <= first_rect.unwrap(), "the outer layers are shown before the inner ones");
    assert!(t < 3.0, "a small screen is quick: {t}");
    // Shown: the canvas follows the document again, and the areas fade away.
    tick(&mut s, t + FADE + 0.1);
    assert!(s.agent_preview.shown(s.ds().unwrap().uid).is_none() && !s.agent_preview.animating());
}

#[test]
fn several_areas_draw_at_once_and_each_grows() {
    let mut s = session();
    screen(&mut s, 0, 6);
    let page = s.ds().unwrap().page;
    tick(&mut s, 0.0);
    let t = BASE_PER * 3.0 + 0.1;
    let early = s.agent_preview.marks(t, page);
    let later = s.agent_preview.marks(t + 0.05, page);
    assert!(early.iter().filter(|m| m.alpha >= 1.0).count() >= 2, "more than one is being drawn at once");
    // The newest area is still growing, and a moment later it has grown.
    let growing = early.iter().find(|m| m.grow < 1.0).expect("one is still being drawn in");
    let same = later.iter().find(|m| m.rect == growing.rect).expect("and is still there");
    assert!(same.grow > growing.grow, "it grows");
}

#[test]
fn what_was_there_before_only_flashes_where_it_changed() {
    let mut s = session();
    let r = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 40, "height": 40})).unwrap());
    let page = s.ds().unwrap().page;
    tick(&mut s, 0.0);
    agent(&mut s, "node.set", json!({"ids": [r], "props": {"opacity": 0.5}}));
    assert!(s.agent_preview.shown(s.ds().unwrap().uid).is_none(), "nothing is held back");
    assert!((opacity_of(&s, r) - 0.5).abs() < 1e-6, "the change is on the canvas at once");
    let now = s.activity.now();
    assert!(!s.agent_preview.marks(now, page).is_empty(), "its place flashes");
    assert!(s.agent_preview.marks(now + FADE + 0.1, page).is_empty(), "and fades");
}

#[test]
fn every_screen_is_its_own_build_one_after_the_other() {
    let mut s = session();
    let a = screen(&mut s, 0, 2);
    let b = screen(&mut s, 400, 2);
    tick(&mut s, 0.0);
    // Run until the first screen is all there: the second has not begun.
    let mut t = 0.0;
    while t < 20.0 && a.iter().any(|l| !on_canvas(&s, *l)) {
        t += 0.02;
        tick(&mut s, t);
    }
    assert!(a.iter().all(|l| on_canvas(&s, *l)));
    assert!(!on_canvas(&s, b[0]), "the next screen waits for its turn");
    while t < 40.0 && b.iter().any(|l| !on_canvas(&s, *l)) {
        t += 0.02;
        tick(&mut s, t);
    }
    assert!(b.iter().all(|l| on_canvas(&s, *l)), "and then builds");
}

#[test]
fn a_later_change_to_the_same_screen_joins_its_build() {
    let mut s = session();
    let layers = screen(&mut s, 0, 1);
    tick(&mut s, 0.0);
    let extra = id(&agent(&mut s, "shape.rectangle", json!({"x": 20, "y": 300, "width": 30, "height": 30, "parent": layers[0]})));
    assert!(!on_canvas(&s, extra));
    let mut t = 0.0;
    while t < 20.0 && s.agent_preview.pending() > 0 {
        t += 0.02;
        tick(&mut s, t);
    }
    assert!(on_canvas(&s, extra) && layers.iter().all(|l| on_canvas(&s, *l)));
}

#[test]
fn a_big_screen_is_faster_so_it_does_not_take_longer_than_the_cap() {
    let mut s = session();
    // A screen of 2000 layers.
    let kids: Vec<Value> = (0..2000).map(|i| json!({"type": "rectangle", "x": (i % 50) * 10, "y": (i / 50) * 10, "width": 8, "height": 8})).collect();
    let v = agent(&mut s, "node.create", json!({"type": "frame", "x": 0, "y": 0, "width": 600, "height": 600, "children": kids}));
    let root = id(&v);
    tick(&mut s, 0.0);
    let n = s.ds().unwrap().doc.node(root).unwrap().children.len();
    assert_eq!(n, 2000);
    let mut t = 0.0;
    while s.agent_preview.pending() > 0 && t < SCREEN_CAP * 2.0 {
        t += 0.5;
        tick(&mut s, t);
    }
    assert_eq!(s.agent_preview.pending(), 0, "it is all there");
    assert!(t <= SCREEN_CAP + DRAW + 1.0, "within the cap: {t}");
    assert!(t > 2000.0 * 0.01 * 0.5, "yet not at once: {t}");
}

#[test]
fn the_users_own_edit_shows_everything_at_once() {
    let mut s = session();
    let layers = screen(&mut s, 0, 2);
    tick(&mut s, 0.0);
    assert!(!on_canvas(&s, layers[3]));
    s.execute("shape.rectangle", &json!({"x": 900, "y": 0, "width": 10, "height": 10})).unwrap();
    tick(&mut s, 0.1);
    assert!(layers.iter().all(|l| on_canvas(&s, *l)), "the canvas shows the document again");
    assert!(s.agent_preview.shown(s.ds().unwrap().uid).is_none());
}

#[test]
fn a_session_without_a_canvas_keeps_nothing_and_the_setting_turns_it_off() {
    let mut s = Session::new();
    let layers = screen(&mut s, 0, 1);
    assert!(layers.iter().all(|l| on_canvas(&s, *l)), "no canvas wants it: nothing is held back");
    let mut s = session();
    s.agent_preview.set_enabled(false);
    let layers = screen(&mut s, 0, 1);
    assert!(layers.iter().all(|l| on_canvas(&s, *l)));
    assert!(!s.agent_preview.animating());
}

#[test]
fn drawing_names_the_layers_being_drawn_for_the_cursors() {
    let mut s = session();
    let layers = screen(&mut s, 0, 2);
    tick(&mut s, 0.0);
    let now = 0.01;
    let drawing = s.agent_preview.drawing(now);
    assert_eq!(drawing.iter().map(|d| d.layer).collect::<Vec<_>>(), vec![layers[0]], "the screen first");
    let later = s.agent_preview.drawing(BASE_PER + 0.01);
    assert!(later.len() >= 2 && later.iter().all(|d| d.rect.width() > 0.0));
    assert!(s.agent_preview.building(crate::activity::ActorKey::Agent));
}

#[test]
fn a_shorter_cap_in_the_setting_builds_a_big_screen_faster() {
    let mut s = session();
    s.agent_preview.set_cap(20.0);
    let kids: Vec<Value> = (0..2000).map(|i| json!({"type": "rectangle", "x": (i % 50) * 10, "y": (i / 50) * 10, "width": 8, "height": 8})).collect();
    agent(&mut s, "node.create", json!({"type": "frame", "x": 0, "y": 0, "width": 600, "height": 600, "children": kids}));
    tick(&mut s, 0.0);
    let mut t = 0.0;
    while s.agent_preview.pending() > 0 && t < 100.0 {
        t += 0.5;
        tick(&mut s, t);
    }
    assert_eq!(s.agent_preview.pending(), 0);
    assert!(t < 30.0, "the build keeps to the cap it was given: {t}");
}

#[test]
fn the_cap_is_a_setting_with_limits() {
    let mut s = Session::new();
    assert_eq!(s.execute("pref.agentPreviewSeconds", &json!({})).unwrap()["seconds"], 90);
    assert_eq!(s.execute("pref.agentPreviewSeconds", &json!({"seconds": 120})).unwrap()["seconds"], 120);
    assert_eq!(s.execute("pref.agentPreviewSeconds", &json!({"seconds": 1})).unwrap()["seconds"], 5);
    assert_eq!(s.execute("pref.agentPreviewSeconds", &json!({"seconds": 99999})).unwrap()["seconds"], 600);
}

#[test]
fn texts_are_cut_into_about_syllables() {
    let cut = |s: &str| -> Vec<String> {
        let c: Vec<char> = s.chars().collect();
        let mut from = 0;
        crate::agent_preview::tokens(s)
            .into_iter()
            .map(|e| {
                let t: String = c[from..e].iter().collect();
                from = e;
                t
            })
            .collect()
    };
    assert_eq!(cut("Karte Titel"), ["Kar", "te ", "Ti", "tel"]);
    assert_eq!(cut("A 12, ok"), ["A ", "12, ", "ok"]);
    assert!(crate::agent_preview::tokens("").is_empty());
    // Every token moves on and the last one reaches the end.
    let text = "Eine längere Beschreibung: schön, nicht wahr?! (ja)";
    let ends = crate::agent_preview::tokens(text);
    assert!(ends.windows(2).all(|w| w[0] < w[1]) && ends.last() == Some(&text.chars().count()));
}

#[test]
fn a_new_text_types_on_token_by_token_after_its_box() {
    let mut s = session();
    let text = "A short description of the card";
    let v = agent(&mut s, "node.create", json!({"type": "text", "x": 0, "y": 0, "characters": text}));
    let t = id(&v);
    let chars = |s: &Session| -> String {
        let ds = s.ds().unwrap();
        s.agent_preview.shown(ds.uid).unwrap_or(&ds.doc).node(t).unwrap().kind.text().unwrap().characters.clone()
    };
    tick(&mut s, 0.0);
    tick(&mut s, DRAW + 0.01);
    let first = chars(&s);
    assert!(!first.is_empty() && first.len() < text.len() && text.starts_with(&first), "it shows its first token: {first:?}");
    tick(&mut s, DRAW + 0.4);
    let later = chars(&s);
    assert!(later.len() > first.len() && text.starts_with(&later), "then more: {later:?}");
    tick(&mut s, DRAW + 5.0);
    assert_eq!(chars(&s), text, "and all of it in the end");
    assert!(s.agent_preview.shown(s.ds().unwrap().uid).is_none(), "the canvas follows the document again");
}
