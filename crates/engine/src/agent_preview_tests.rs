//! The agent change preview ([`crate::agent_preview`]): the canvas keeps the earlier version until
//! the agent's cursor has arrived and its area was drawn, then shows the change. Times are made up
//! (seconds), so every run is the same. The document is always already changed: only what the
//! canvas shows waits.

use reissbrett_doc::NodeId;
use reissbrett_geom::Rect;
use serde_json::{Value, json};

use crate::Session;
use crate::activity::ActorKey;
use crate::agent_preview::{CursorAt, Frame, MARK_HOLD, MARK_IN, MARK_OUT, MAX_LAG, MAX_STEPS, WAIT_MAX, places};

fn id(v: &Value) -> NodeId {
    NodeId(v["id"].as_u64().unwrap())
}

/// A session whose canvas wants the preview, with one file open.
fn session() -> Session {
    let mut s = Session::new();
    s.agent_preview.set_enabled(true);
    s
}

fn agent_rect(s: &mut Session, x: i32) -> NodeId {
    id(&s.execute_as(Some("Claude"), "shape.rectangle", &json!({"x": x, "y": 0, "width": 40, "height": 40})).unwrap())
}

/// The cursor regions the agent has on the page in front.
fn regions(s: &Session) -> Vec<u64> {
    let ds = s.ds().unwrap();
    s.activity.regions(s.activity.now(), ds.uid, ds.page).iter().map(|r| r.seq).collect()
}

/// A cursor of the agent at work on each of its regions.
fn arrived(s: &Session) -> Vec<CursorAt> {
    regions(s).into_iter().map(|r| CursorAt { actor: ActorKey::Agent, region: Some(r) }).collect()
}

/// One canvas frame at `now` on the page in front.
fn tick(s: &mut Session, now: f64, working: &[CursorAt], visible: Option<Rect>) {
    let (uid, page, current) = {
        let ds = s.ds().unwrap();
        (ds.uid, ds.page, ds.doc.clone())
    };
    s.agent_preview.tick(now, &Frame { uid, page, current: &current, visible, working });
}

/// Whether the canvas shows `layer` now.
fn on_canvas(s: &Session, layer: NodeId) -> bool {
    let ds = s.ds().unwrap();
    s.agent_preview.shown(ds.uid).unwrap_or(&ds.doc).contains(layer)
}

#[test]
fn the_change_shows_only_after_the_cursor_arrived_and_the_area_was_drawn() {
    let mut s = session();
    let r = agent_rect(&mut s, 0);
    assert!(s.ds().unwrap().doc.contains(r), "the document has it at once");
    assert!(!on_canvas(&s, r), "the canvas still shows the earlier version");
    let page = s.ds().unwrap().page;
    // The cursor is not there yet: nothing is drawn and the change stays out.
    tick(&mut s, 0.0, &[], None);
    tick(&mut s, 0.5, &[], None);
    assert!(!on_canvas(&s, r) && s.agent_preview.marks(0.5, page).is_empty());
    // It arrives: the area is drawn in, growing, and the change is still out.
    let here = arrived(&s);
    tick(&mut s, 0.6, &here, None);
    let early = s.agent_preview.marks(0.65, page);
    let later = s.agent_preview.marks(0.6 + MARK_IN, page);
    assert_eq!((early.len(), later.len()), (1, 1));
    assert!(early[0].grow < later[0].grow && later[0].grow > 0.99, "it is drawn in");
    assert!(!on_canvas(&s, r));
    // Drawn and held: the change shows, and the area fades after it.
    let shown_at = 0.6 + MARK_IN + MARK_HOLD + 0.01;
    tick(&mut s, shown_at, &here, None);
    assert!(on_canvas(&s, r));
    let fading = s.agent_preview.marks(shown_at + MARK_OUT / 2.0, page);
    assert!(fading.len() == 1 && fading[0].alpha > 0.0 && fading[0].alpha < 1.0);
    tick(&mut s, shown_at + MARK_OUT + 0.01, &here, None);
    assert!(s.agent_preview.marks(shown_at + MARK_OUT + 0.01, page).is_empty() && !s.agent_preview.animating(), "nothing is left behind");
}

#[test]
fn a_cursor_that_never_comes_does_not_hold_the_change_back() {
    let mut s = session();
    let r = agent_rect(&mut s, 0);
    tick(&mut s, 0.0, &[], None);
    assert!(!on_canvas(&s, r));
    // Not another actor's cursor either: its regions are not the agent's.
    let other = [CursorAt { actor: ActorKey::Peer(3), region: regions(&s).first().copied() }];
    tick(&mut s, WAIT_MAX - 0.1, &other, None);
    assert!(!on_canvas(&s, r));
    tick(&mut s, WAIT_MAX + 0.01, &other, None);
    tick(&mut s, WAIT_MAX + MARK_IN + MARK_HOLD + 0.02, &other, None);
    assert!(on_canvas(&s, r), "after the longest wait and the drawing, it shows");
}

#[test]
fn a_change_nobody_can_see_shows_at_once() {
    let mut s = session();
    let r = agent_rect(&mut s, 0);
    // The view is elsewhere on the page: no area to draw, no wait, no camera move.
    tick(&mut s, 0.0, &[], Some(Rect::new(5000.0, 5000.0, 6000.0, 6000.0)));
    assert!(on_canvas(&s, r) && !s.agent_preview.animating());
}

#[test]
fn a_users_own_edit_ends_the_hold_and_wins() {
    let mut s = session();
    let r = agent_rect(&mut s, 0);
    tick(&mut s, 0.0, &[], None);
    assert!(!on_canvas(&s, r));
    let mine = id(&s.execute("shape.rectangle", &json!({"x": 200, "y": 0, "width": 40, "height": 40})).unwrap());
    tick(&mut s, 0.1, &[], None);
    assert!(on_canvas(&s, r) && on_canvas(&s, mine), "both the agent's layer and the user's show, nothing is held");
    // Undo is a change the preview did not make either.
    let r2 = agent_rect(&mut s, 400);
    tick(&mut s, 0.2, &[], None);
    assert!(!on_canvas(&s, r2));
    s.execute("edit.undo", &json!({})).unwrap();
    tick(&mut s, 0.3, &[], None);
    assert!(!s.agent_preview.animating() && !on_canvas(&s, r2), "the canvas shows the current document");
}

#[test]
fn another_page_or_file_in_front_ends_the_hold() {
    let mut s = session();
    let r = agent_rect(&mut s, 0);
    let (uid, current) = {
        let ds = s.ds().unwrap();
        (ds.uid, ds.doc.clone())
    };
    s.agent_preview.tick(0.0, &Frame { uid, page: NodeId(u64::MAX), current: &current, visible: None, working: &[] });
    assert!(on_canvas(&s, r) && !s.agent_preview.animating());
    let r2 = agent_rect(&mut s, 100);
    assert!(!on_canvas(&s, r2), "held again");
    let page = s.ds().unwrap().page;
    s.agent_preview.tick(0.0, &Frame { uid: uid + 1, page, current: &current, visible: None, working: &[] });
    assert!(on_canvas(&s, r2) && !s.agent_preview.animating());
}

#[test]
fn turning_it_off_shows_the_current_document_and_records_nothing() {
    let mut s = session();
    let r = agent_rect(&mut s, 0);
    assert!(!on_canvas(&s, r));
    s.agent_preview.set_enabled(false);
    assert!(on_canvas(&s, r), "off: at once");
    let r2 = agent_rect(&mut s, 100);
    assert!(on_canvas(&s, r2) && !s.agent_preview.animating(), "and later changes are not held back");
    // A session nobody draws (the CLI, MCP without a window) never keeps versions.
    let mut headless = Session::new();
    let r3 = agent_rect(&mut headless, 0);
    assert!(on_canvas(&headless, r3) && headless.agent_preview.pending() == 0);
}

#[test]
fn a_burst_is_bounded_and_shown_in_order_without_getting_stuck() {
    let mut s = session();
    let layers: Vec<NodeId> = (0..40).map(|i| agent_rect(&mut s, i * 60)).collect();
    assert!(s.agent_preview.pending() <= MAX_STEPS, "later changes are merged");
    let count = |s: &Session| {
        let ds = s.ds().unwrap();
        s.agent_preview.shown(ds.uid).unwrap_or(&ds.doc).node_count()
    };
    // Frames 50 ms apart, the agent's cursors always at work: what the canvas shows only grows
    // (earlier versions first), never exceeds the document, and catches up in bounded time.
    let (mut last, mut t) = (0, 0.0);
    while s.agent_preview.animating() {
        let here = arrived(&s);
        tick(&mut s, t, &here, None);
        let n = count(&s);
        assert!(n >= last && n <= s.ds().unwrap().doc.node_count(), "{n} after {last}");
        last = n;
        t += 0.05;
        assert!(t < MAX_LAG * 3.0, "the canvas must catch up");
    }
    assert!(layers.iter().all(|l| on_canvas(&s, *l)), "the end state is the document");
}

#[test]
fn an_old_hold_catches_up_at_once() {
    let mut s = session();
    let r = agent_rect(&mut s, 0);
    tick(&mut s, 0.0, &[], None);
    assert!(!on_canvas(&s, r));
    // The window was not drawn for a long while (a hidden tab): no waiting through the steps.
    let late = s.activity.now() + MAX_LAG + 1.0;
    tick(&mut s, late, &[], None);
    assert!(on_canvas(&s, r) && !s.agent_preview.animating());
}

#[test]
fn a_deleted_layer_is_marked_where_it_was_and_a_moved_one_where_it_was_and_is() {
    let mut s = session();
    let a = id(&s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 40, "height": 40})).unwrap());
    let b = id(&s.execute("shape.rectangle", &json!({"x": 1000, "y": 0, "width": 40, "height": 40})).unwrap());
    let before = s.ds().unwrap().doc.clone();
    s.execute("edit.delete", &json!({"ids": [a]})).unwrap();
    let deleted = places(&before, &s.ds().unwrap().doc);
    assert!(deleted.iter().any(|(_, r)| r.x0 <= 0.0 && r.x1 >= 40.0), "the place it left: {deleted:?}");
    let before = s.ds().unwrap().doc.clone();
    s.execute("node.set", &json!({"id": b, "props": {"x": 3000}})).unwrap();
    let moved = places(&before, &s.ds().unwrap().doc);
    assert!(moved.iter().any(|(_, r)| r.x1 <= 1100.0) && moved.iter().any(|(_, r)| r.x0 >= 2900.0), "old and new place: {moved:?}");
}

#[test]
fn a_command_that_changes_nothing_holds_nothing() {
    let mut s = session();
    agent_rect(&mut s, 0);
    let here = arrived(&s);
    tick(&mut s, 1.0, &here, None);
    tick(&mut s, 2.0, &here, None);
    assert_eq!(s.agent_preview.pending(), 0);
    s.execute_as(Some("Claude"), "view.zoomFit", &json!({})).unwrap();
    let uid = s.ds().unwrap().uid;
    assert!(s.agent_preview.pending() == 0 && s.agent_preview.shown(uid).is_none(), "a look at the file is no change");
}

/// The setting (`pref.agentPreview`) is on unless the user turned it off, also for settings saved
/// before it existed, and is kept with the other preferences.
#[test]
fn the_setting_is_on_unless_the_user_turned_it_off() {
    let old: crate::Prefs = serde_json::from_value(json!({"nudge_small": 3.0})).unwrap();
    assert!(old.agent_preview, "settings without the key keep it on");
    let mut s = Session::new();
    assert_eq!(s.execute("pref.agentPreview", &json!({"on": false})).unwrap(), json!({"on": false}));
    let back: crate::Prefs = serde_json::from_str(&serde_json::to_string(&s.prefs).unwrap()).unwrap();
    assert!(!back.agent_preview, "the choice is kept");
    assert_eq!(s.execute("pref.agentPreview", &json!({})).unwrap(), json!({"on": true}), "no `on`: toggles");
}

/// An agent makes a frame with a card in it and a label in the card, in one command.
fn agent_tree(s: &mut Session) -> (NodeId, NodeId, NodeId) {
    let r = s
        .execute_as(
            Some("Claude"),
            "node.create",
            &json!({"type": "frame", "x": 0, "y": 0, "width": 300, "height": 200, "children": [
                {"type": "frame", "x": 20, "y": 20, "width": 200, "height": 100, "children": [
                    {"type": "rectangle", "x": 10, "y": 10, "width": 60, "height": 30}
                ]}
            ]}),
        )
        .unwrap();
    let card = id(&r["children"][0]);
    let label = id(&r["children"][0]["children"][0]);
    (id(&r), card, label)
}

#[test]
fn nested_new_layers_come_one_level_at_a_time_from_the_outside_in() {
    let mut s = session();
    let (frame, card, label) = agent_tree(&mut s);
    let here = arrived(&s);
    assert_eq!(s.agent_preview.pending(), 3, "one stage for each level");
    let mut t = 0.0;
    let mut order = Vec::new();
    // Every stage is drawn as an area first, and the layer shows once its area was drawn.
    while s.agent_preview.pending() > 0 && t < 20.0 {
        tick(&mut s, t, &here, None);
        for (name, layer) in [("frame", frame), ("card", card), ("label", label)] {
            if on_canvas(&s, layer) && !order.contains(&name) {
                order.push(name);
            }
        }
        t += 0.05;
    }
    assert_eq!(order, ["frame", "card", "label"], "the outermost first, the innermost last");
    assert!(on_canvas(&s, label) && s.ds().unwrap().doc.contains(label));
}

#[test]
fn a_stage_draws_the_area_of_its_own_level_not_of_what_is_inside_it_or_around_it() {
    let mut s = session();
    let (frame, card, _label) = agent_tree(&mut s);
    let page = s.ds().unwrap().page;
    let here = arrived(&s);
    tick(&mut s, 0.0, &here, None);
    tick(&mut s, 0.1, &here, None);
    let marks = s.agent_preview.marks(0.1 + MARK_IN, page);
    let ds = s.ds().unwrap();
    let outer = ds.doc.world_bounds(frame).unwrap();
    assert_eq!(marks.len(), 1);
    assert!((marks[0].rect.width() - outer.width()).abs() < 1.0, "the first area is the outer frame's");
    assert!(ds.doc.world_bounds(card).unwrap().width() < marks[0].rect.width());
}

#[test]
fn a_change_without_nesting_stays_one_stage() {
    let mut s = session();
    agent_rect(&mut s, 0);
    assert_eq!(s.agent_preview.pending(), 1);
}
