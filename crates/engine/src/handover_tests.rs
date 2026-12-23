//! What a coding agent is handed: a grid frame is a CSS grid, a layer that fills takes its size from
//! its parent, positioned children have a reference, repeated siblings fold, and the handover
//! commands give facts, code in the framework asked for and parts where a screen is too big.

use crate::Session;
use crate::components::tests::{ex, idv};
use reissbrett_doc::NodeId;
use serde_json::{Value, json};

fn code(s: &mut Session, id: NodeId, language: &str) -> String {
    ex(s, "inspect.code", json!({"id": id, "language": language}))["code"].as_str().unwrap_or_default().to_string()
}

/// A 3×2 grid of 48 px cells with 8 px gaps.
fn grid(s: &mut Session) -> NodeId {
    let f = idv(&ex(s, "frame.create", json!({"x": 0, "y": 0, "width": 200, "height": 120, "name": "Slots"})));
    ex(s, "node.set", json!({"id": f, "props": {"layout": "grid", "gridColumns": 3, "gridRows": 2, "columnGap": 8, "rowGap": 4}}));
    for _ in 0..6 {
        ex(s, "frame.create", json!({"x": 0, "y": 0, "width": 48, "height": 48, "parent": f, "name": "Slot"}));
    }
    f
}

/// A screen with a title, a grid and a button that goes to a second screen.
fn screens(s: &mut Session) -> (NodeId, NodeId, NodeId) {
    let home = idv(&ex(s, "frame.create", json!({"x": 0, "y": 0, "width": 390, "height": 600, "name": "Home"})));
    ex(s, "layout.add", json!({"ids": [home], "direction": "vertical"}));
    ex(s, "text.create", json!({"text": "Inventory", "x": 0, "y": 0, "parent": home, "props": {"name": "Title"}}));
    let btn = idv(&ex(s, "frame.create", json!({"x": 0, "y": 0, "width": 120, "height": 40, "parent": home, "name": "Open"})));
    let detail = idv(&ex(s, "frame.create", json!({"x": 600, "y": 0, "width": 390, "height": 600, "name": "Detail"})));
    (home, btn, detail)
}

#[test]
fn a_grid_frame_is_a_css_grid_with_its_tracks() {
    let mut s = Session::new();
    let f = grid(&mut s);
    let css = code(&mut s, f, "css");
    assert!(css.contains("display: grid"), "{css}");
    assert!(!css.contains("flex-direction"), "a grid is not a row of flex: {css}");
    assert!(css.contains("grid-template-columns"), "{css}");
    let tw = code(&mut s, f, "tailwind");
    assert!(tw.contains("grid") && tw.contains("grid-cols-"), "{tw}");
}

#[test]
fn repeated_siblings_fold_into_one_list_in_tailwind() {
    let mut s = Session::new();
    let f = grid(&mut s);
    let tw = code(&mut s, f, "tailwind");
    let first = tw.matches("Slot").count();
    assert!(tw.contains("Array.from"), "six identical slots are a list: {tw}");
    assert!(tw.contains("<div key={i} className="), "the key sits on the element, inside its tag: {tw}");
    assert!(first < 6, "the slot is written once, not six times: {tw}");
}

#[test]
fn a_layer_that_fills_does_not_also_state_its_own_width() {
    let mut s = Session::new();
    let p = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 400, "height": 100, "name": "Row"})));
    ex(&mut s, "layout.add", json!({"ids": [p], "direction": "horizontal"}));
    let c = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 100, "height": 100, "parent": p, "name": "Fills"})));
    ex(&mut s, "node.set", json!({"id": c, "props": {"sizingH": "fill"}}));
    let css = code(&mut s, p, "css");
    let rule = css.split('}').find(|r| r.contains("fills")).unwrap_or_default().to_string();
    assert!(!rule.contains("width: 100px"), "a layer that fills is not 100px wide: {css}");
}

#[test]
fn the_overview_names_screens_formats_and_how_to_go_on() {
    let mut s = Session::new();
    let (home, _, _) = screens(&mut s);
    let out = ex(&mut s, "dev.overview", json!({}));
    let all = out.to_string();
    assert!(all.contains("Home") && all.contains("Detail"), "{all}");
    assert!(out["formats"]["code"].as_array().is_some_and(|f| f.iter().any(|x| x["framework"] == "react")), "{all}");
    assert!(out["howTo"].is_string() || out["howTo"].is_array(), "{all}");
    assert!(all.len() < 20_000, "the overview stays small: {}", all.len());
    let _ = home;
}

#[test]
fn a_screen_comes_as_files_in_the_framework_asked_for() {
    let mut s = Session::new();
    let (home, _, _) = screens(&mut s);
    let tw = ex(&mut s, "dev.screen", json!({"id": home, "framework": "react", "styling": "tailwind"}));
    let files = tw["files"].as_array().cloned().unwrap_or_default();
    assert!(!files.is_empty(), "{tw}");
    assert!(files.iter().all(|f| f["path"].is_string() && f["content"].is_string()), "{tw}");
    let css = ex(&mut s, "dev.screen", json!({"id": home, "framework": "react", "styling": "css-modules"}));
    let paths: Vec<String> = css["files"].as_array().into_iter().flatten().filter_map(|f| f["path"].as_str().map(String::from)).collect();
    assert!(paths.iter().any(|p| p.ends_with(".module.css")), "{paths:?}");
    let vue = ex(&mut s, "dev.screen", json!({"id": home, "framework": "vue"}));
    assert!(vue["files"].to_string().contains("<template>"), "{vue}");
}

#[test]
fn a_screen_without_a_framework_is_an_outline_with_the_facts() {
    let mut s = Session::new();
    let (home, _, _) = screens(&mut s);
    let out = ex(&mut s, "dev.screen", json!({"id": home}));
    assert!(out["outline"].as_str().is_some_and(|o| o.contains("Title")), "{out}");
    assert_eq!(out["facts"]["size"]["width"], 390.0, "{out}");
    assert!(out["facts"].get("assets").is_some(), "the assets the screen needs are listed, even when there are none: {out}");
}

#[test]
fn a_screen_too_big_for_the_budget_comes_as_parts_never_cut() {
    let mut s = Session::new();
    let f = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 800, "height": 4000, "name": "Long"})));
    ex(&mut s, "layout.add", json!({"ids": [f], "direction": "vertical"}));
    for i in 0..40 {
        let sec = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 700, "height": 90, "parent": f, "name": format!("Section {i}")})));
        for j in 0..6 {
            ex(&mut s, "text.create", json!({"text": format!("Line {i}.{j} of copy that differs per row"), "x": 0, "y": 0, "parent": sec}));
        }
    }
    let out = ex(&mut s, "dev.screen", json!({"id": f, "framework": "react", "styling": "tailwind", "maxBytes": 3000}));
    let parts = out["parts"].as_array().cloned().unwrap_or_default();
    assert!(parts.len() > 1, "{out}");
    assert!(out["files"].as_array().is_none_or(Vec::is_empty), "no half of the code: {out}");
    let ask = parts[0]["id"].as_u64().map(NodeId).unwrap_or(f);
    let one = ex(&mut s, "dev.screen", json!({"id": ask, "framework": "react", "styling": "tailwind", "maxBytes": 3000}));
    assert!(one["files"].as_array().is_some_and(|f| !f.is_empty()), "a part is a screen of its own: {one}");
}

#[test]
fn what_a_layer_does_when_clicked_is_in_the_facts() {
    let mut s = Session::new();
    let (home, btn, detail) = screens(&mut s);
    ex(&mut s, "proto.interaction.add", json!({"id": btn, "action": {"type": "navigate", "dest": detail}}));
    let out = ex(&mut s, "dev.screen", json!({"id": home}));
    let prototype = out["facts"]["prototype"].to_string();
    assert!(prototype.contains("Detail"), "{prototype}");
    let incoming = ex(&mut s, "dev.screen", json!({"id": detail}))["facts"]["prototype"]["incoming"].to_string();
    assert!(incoming.contains("Home") || incoming.contains("Open"), "{incoming}");
    let spec = ex(&mut s, "dev.spec", json!({"ids": [btn]}));
    assert!(spec.to_string().contains("\"prototype\""), "{spec}");
}

#[test]
fn a_flow_holds_the_screens_and_overlays_it_reaches_and_no_gallery() {
    let mut s = Session::new();
    let (home, btn, _) = screens(&mut s);
    let frame = |s: &mut Session, x: f64, name: &str| idv(&ex(s, "frame.create", json!({"x": x, "y": 0, "width": 390, "height": 600, "name": name})));
    let dialog = frame(&mut s, 1200.0, "Dialog");
    // The two variants of a toggle live in a gallery frame; a click swaps one for the other.
    let gallery = frame(&mut s, 1800.0, "Masters");
    let main = |s: &mut Session, name: &str| {
        let f = idv(&ex(s, "frame.create", json!({"x": 0, "y": 0, "width": 40, "height": 20, "parent": gallery, "name": name})));
        idv(&ex(s, "component.create", json!({"ids": [f]})))
    };
    let (off, on) = (main(&mut s, "State=Off"), main(&mut s, "State=On"));
    ex(&mut s, "component.combineVariants", json!({"ids": [off, on]}));
    ex(&mut s, "proto.interaction.add", json!({"id": off, "action": {"type": "changeTo", "dest": on}}));
    ex(&mut s, "instance.create", json!({"component": off, "parent": home}));
    // A link on a main component's root is played by its instances on the screens.
    let link = main(&mut s, "Link");
    ex(&mut s, "page.add", json!({"name": "Second"}));
    let far = frame(&mut s, 0.0, "Far");
    ex(&mut s, "proto.interaction.add", json!({"id": link, "action": {"type": "navigate", "dest": far}}));
    ex(&mut s, "instance.create", json!({"component": link, "parent": home}));
    ex(&mut s, "proto.interaction.add", json!({"id": btn, "action": {"type": "openOverlay", "dest": dialog}}));
    ex(&mut s, "proto.flow.add", json!({"start": home, "name": "Main"}));

    let flow = ex(&mut s, "dev.overview", json!({}))["flows"][0]["screens"].clone();
    let reached: Vec<(&str, &str)> =
        flow.as_array().into_iter().flatten().map(|v| (v["name"].as_str().unwrap_or_default(), v["role"].as_str().unwrap_or(""))).collect();
    assert_eq!(reached.len(), 3, "{flow}");
    for want in [("Home", ""), ("Dialog", "overlay"), ("Far", "")] {
        assert!(reached.contains(&want), "{want:?}: {flow}");
    }
    let out = ex(&mut s, "dev.screen", json!({"id": home}))["facts"]["prototype"]["outgoing"].clone();
    let to: Vec<&Value> = out.as_array().into_iter().flatten().map(|i| &i["do"][0]["to"]).collect();
    let swap = to.iter().find(|t| t["role"] == "variant").unwrap_or_else(|| panic!("the variant change stays: {out}"));
    assert!(swap["id"] == json!(on) && swap.get("screen").is_none() && swap["component"]["id"].is_number(), "{swap}");
    let shown = ex(&mut s, "dev.screen", json!({"id": gallery}))["facts"]["prototype"].clone();
    assert_eq!(shown["incoming"], json!([]), "nothing sends the viewer to the gallery: {shown}");
    let incoming = ex(&mut s, "dev.screen", json!({"id": far}))["facts"]["prototype"]["incoming"].clone();
    assert_eq!(incoming.as_array().map(Vec::len), Some(1), "from the screen, not from the master: {incoming}");
    assert_eq!(incoming[0]["from"]["name"], "Home", "{incoming}");
}

#[test]
fn tokens_come_in_the_format_asked_for() {
    let mut s = Session::new();
    ex(&mut s, "variable.createCollection", json!({"name": "Brand"}));
    ex(&mut s, "variable.create", json!({"collection": "Brand", "name": "Brand/Accent", "type": "color", "value": "#3DDC97"}));
    let css = ex(&mut s, "dev.tokens", json!({}));
    assert!(css["text"].as_str().is_some_and(|t| t.contains("--")), "{css}");
    let scss = ex(&mut s, "dev.tokens", json!({"format": "scss"}));
    assert!(scss["text"].as_str().is_some_and(|t| t.contains("$brand-accent: #3DDC97") && !t.contains("--brand-accent: #3DDC97")), "{scss}");
    let bad = s.execute("dev.tokens", &json!({"format": "yaml"}));
    assert!(bad.is_err(), "an unknown format is refused, not guessed");
}

#[test]
fn a_component_hands_over_with_its_variants_and_where_it_is_used() {
    let mut s = Session::new();
    let f = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 100, "height": 40, "name": "Chip"})));
    let comp = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
    ex(&mut s, "instance.create", json!({"component": comp, "x": 300, "y": 0}));
    let out = ex(&mut s, "dev.component", json!({"id": comp, "framework": "react", "styling": "css"}));
    assert!(out["files"].as_array().is_some_and(|f| !f.is_empty()), "{out}");
    assert!(out.get("usedBy").is_some(), "{out}");
}

#[test]
fn the_handover_commands_only_read() {
    let mut s = Session::new();
    let (home, _, _) = screens(&mut s);
    let before: Value = ex(&mut s, "inspect.designContext", json!({"ids": [home]}));
    for (cmd, params) in [("dev.overview", json!({})), ("dev.screen", json!({"id": home, "framework": "react"})), ("dev.tokens", json!({}))] {
        assert!(crate::handoff::READ_COMMANDS.contains(&cmd), "{cmd} is a reading command");
        assert!(!crate::find_command(cmd).is_some_and(|c| c.history), "{cmd} leaves no undo step");
        ex(&mut s, cmd, params);
    }
    assert_eq!(ex(&mut s, "inspect.designContext", json!({"ids": [home]})), before, "nothing changed");
}

#[test]
fn design_context_names_the_page_the_layers_are_on() {
    let mut s = Session::new();
    let (home, _, _) = screens(&mut s);
    ex(&mut s, "page.add", json!({"name": "Elsewhere"}));
    let out = ex(&mut s, "inspect.designContext", json!({"ids": [home]}));
    assert_ne!(out["document"]["page"]["name"], "Elsewhere", "{}", out["document"]);
}
