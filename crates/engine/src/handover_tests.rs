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
    let how = out["howTo"].to_string();
    // The development profile has no compare_design: the picture is what every client can check with.
    assert!(how.contains("Check the result against each screen's picture"), "{how}");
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
fn an_overlay_kept_in_a_gallery_is_listed_itself_not_the_gallery() {
    let mut s = Session::new();
    let (home, btn, _) = screens(&mut s);
    let gallery = idv(&ex(&mut s, "frame.create", json!({"x": 1800, "y": 0, "width": 390, "height": 600, "name": "Masters"})));
    let f = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 200, "height": 80, "parent": gallery, "name": "Composer"})));
    let composer = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
    ex(&mut s, "proto.interaction.add", json!({"id": btn, "action": {"type": "openOverlay", "dest": composer}}));
    ex(&mut s, "proto.flow.add", json!({"start": home, "name": "Main"}));

    let flow = ex(&mut s, "dev.overview", json!({}))["flows"][0]["screens"].clone();
    let names: Vec<&str> = flow.as_array().into_iter().flatten().filter_map(|v| v["name"].as_str()).collect();
    assert_eq!(names, ["Home", "Composer"], "{flow}");
    assert_eq!(flow[1]["component"], true, "{flow}");
    let to = ex(&mut s, "dev.screen", json!({"id": home}))["facts"]["prototype"]["outgoing"][0]["do"][0]["to"].clone();
    assert!(to.get("screen").is_none() && to["component"]["id"] == json!(composer), "{to}");
}

#[test]
fn many_long_flows_keep_the_overview_small_and_say_what_they_left_out() {
    let mut s = Session::new();
    let (home, _, _) = screens(&mut s);
    // Forty screens, each reached from Home and each the start of its own flow back to it.
    for i in 0..40 {
        let f = idv(&ex(&mut s, "frame.create", json!({"x": 1200 + i * 400, "y": 0, "width": 390, "height": 600, "name": format!("Step {i}")})));
        let go = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": i * 14, "width": 40, "height": 12, "parent": home})));
        ex(&mut s, "proto.interaction.add", json!({"id": go, "action": {"type": "navigate", "dest": f}}));
        ex(&mut s, "proto.interaction.add", json!({"id": f, "action": {"type": "navigate", "dest": home}}));
        ex(&mut s, "proto.flow.add", json!({"start": f, "name": format!("Flow {i}")}));
    }
    let flows = ex(&mut s, "dev.overview", json!({}))["flows"].clone();
    let listed = flows[0]["screens"].as_array().map_or(0, Vec::len);
    assert!(flows[0]["screenCount"].as_u64().is_some_and(|n| n > listed as u64), "{flows}");
    ex(&mut s, "page.add", json!({"name": "Empty"}));
    assert_eq!(ex(&mut s, "dev.overview", json!({"page": "Empty"}))["flows"], json!([]), "a page's overview has its own flows");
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

/// The layer called `name` under `root`.
fn layer(s: &Session, root: NodeId, name: &str) -> NodeId {
    let doc = s.doc().unwrap();
    doc.subtree(root).into_iter().find(|i| *i != root && doc.node(*i).is_some_and(|n| n.name == name)).unwrap()
}

/// A component set of two variants, each with one text layer called "Label".
fn variant_set(s: &mut Session, name: &str, prop: &str, values: [&str; 2], y: f64) -> (NodeId, [NodeId; 2]) {
    let ids = [0, 1].map(|i| {
        let f = idv(&ex(
            s,
            "frame.create",
            json!({"x": 2000, "y": y + i as f64 * 100.0, "width": 120, "height": 40, "name": format!("{prop}={}", values[i])}),
        ));
        ex(s, "text.create", json!({"text": "Go", "x": 0, "y": 0, "parent": f, "props": {"name": "Label"}}));
        ex(s, "node.set", json!({"id": f, "props": {"fill": if i == 0 { "#112233" } else { "#445566" }}}));
        idv(&ex(s, "component.create", json!({"ids": [f]})))
    });
    let set = idv(&ex(s, "component.combineVariants", json!({"ids": ids})));
    ex(s, "node.set", json!({"id": set, "props": {"name": name}}));
    (set, ids)
}

fn file<'a>(out: &'a Value, path: &str) -> &'a str {
    out["files"].as_array().into_iter().flatten().find(|f| f["path"] == path).and_then(|f| f["content"].as_str()).unwrap_or_default()
}

fn used(out: &Value, id: NodeId) -> &Value {
    out["facts"]["components"].as_array().into_iter().flatten().find(|c| c["id"] == id.0).unwrap_or(&Value::Null)
}

#[test]
fn two_screens_call_one_shared_component_with_their_own_variant_and_text() {
    let mut s = Session::new();
    let (set, [primary, quiet]) = variant_set(&mut s, "Button", "Kind", ["Primary", "Quiet"], 0.0);
    let screen = |s: &mut Session, name: &str, x: f64, component: NodeId, text: &str| {
        let f = idv(&ex(s, "frame.create", json!({"x": x, "y": 0, "width": 390, "height": 600, "name": name})));
        ex(s, "layout.add", json!({"ids": [f], "direction": "vertical"}));
        let i = idv(&ex(s, "instance.create", json!({"component": component, "parent": f, "x": 0, "y": 0})));
        let label = layer(s, i, "Label");
        ex(s, "node.set", json!({"id": label, "props": {"characters": text}}));
        (f, i)
    };
    let (save, first) = screen(&mut s, "Save", 0.0, primary, "Save file");
    let (cancel, second) = screen(&mut s, "Cancel", 500.0, quiet, "Not now");
    // A plain frame that only shares the component's name stays a frame.
    let lookalike = idv(&ex(&mut s, "frame.create", json!({"x": 1000, "y": 0, "width": 120, "height": 40, "name": "Button"})));

    let react = json!({"framework": "react", "styling": "tailwind"});
    let with = |id: NodeId| {
        let mut p = react.clone();
        p["id"] = json!(id);
        p
    };
    let a = ex(&mut s, "dev.screen", with(save));
    let b = ex(&mut s, "dev.screen", with(cancel));
    let (page_a, page_b) = (file(&a, "Save.tsx"), file(&b, "Cancel.tsx"));
    for (page, text) in [(page_a, "Save file"), (page_b, "Not now")] {
        assert!(page.contains("import { Button } from \"./Button\";"), "{page}");
        assert!(page.contains("<Button ") && page.contains(&format!("label=\"{text}\"")), "{page}");
        assert!(!page.contains("<p "), "the button is called, not built again: {page}");
    }
    assert!(page_b.contains("kind=\"Quiet\""), "{page_b}");
    let definition = file(&a, "Button.tsx");
    assert!(
        definition.contains("export function Button({") && definition.contains("kind = \"Primary\"") && definition.contains("{label}"),
        "{definition}"
    );
    assert!(definition.contains("data-[Kind=Quiet]:") || definition.contains("data-[kind=Quiet]:"), "{definition}");
    assert_eq!(definition, file(&b, "Button.tsx"), "one definition for both screens");
    assert!(a["notes"].to_string().contains("No code is connected to: Button"), "{}", a["notes"]);
    // The facts tell set, variant and instance apart by id.
    for (out, instance, variant, kind) in [(&a, first, primary, "Primary"), (&b, second, quiet, "Quiet")] {
        let c = used(out, set);
        assert_eq!(c["role"], "componentSet", "{c}");
        let one = &c["uses"][0];
        assert_eq!((one["id"].as_u64(), one["role"].as_str()), (Some(instance.0), Some("instance")), "{c}");
        assert_eq!(one["variant"]["id"], variant.0, "{c}");
        assert_eq!(one["properties"]["Kind"], kind, "{c}");
        assert!(one["overrides"].to_string().contains("characters"), "{c}");
        assert!(c["codeConnect"].as_str().is_some_and(|m| m.starts_with("none")), "{c}");
        assert_eq!(out["screen"]["role"], "screen");
    }
    let overview = ex(&mut s, "dev.overview", json!({}));
    let listed = overview["components"].as_array().into_iter().flatten().find(|c| c["id"] == set.0).cloned().unwrap_or_default();
    assert_eq!((listed["role"].as_str(), listed["variantIds"].clone()), (Some("componentSet"), json!([primary, quiet])), "{listed}");
    // The set, a variant and an instance all lead to the same definition; a frame does not.
    let own = ex(&mut s, "dev.component", with(set));
    assert_eq!(file(&own, "Button.tsx"), definition, "{own}");
    let from_instance = ex(&mut s, "dev.component", with(second));
    assert_eq!((from_instance["component"]["id"].as_u64(), from_instance["instance"]["variant"]["id"].as_u64()), (Some(set.0), Some(quiet.0)));
    let refused = s.execute("dev.component", &json!({"id": lookalike})).unwrap_err().to_string();
    assert!(refused.contains("is a frame") && refused.contains("component.create"), "{refused}");
}

#[test]
fn a_nested_variant_and_a_wider_instance_are_props_of_the_one_outer_component() {
    let mut s = Session::new();
    let (_, [formatted, markdown]) = variant_set(&mut s, "Toolbar", "Mode", ["Formatted", "Markdown"], 0.0);
    let f = idv(&ex(&mut s, "frame.create", json!({"x": 3000, "y": 0, "width": 400, "height": 200, "name": "Editor"})));
    ex(&mut s, "layout.add", json!({"ids": [f], "direction": "vertical"}));
    ex(&mut s, "text.create", json!({"text": "Untitled", "x": 0, "y": 0, "parent": f, "props": {"name": "Heading"}}));
    ex(&mut s, "instance.create", json!({"component": formatted, "parent": f, "x": 0, "y": 0}));
    let editor = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
    let mut screens = Vec::new();
    for (name, x) in [("Direct", 0.0), ("Popup", 900.0)] {
        let page = idv(&ex(&mut s, "frame.create", json!({"x": x, "y": 0, "width": 800, "height": 600, "name": name})));
        let i = idv(&ex(&mut s, "instance.create", json!({"component": editor, "parent": page, "x": 10, "y": 10})));
        screens.push((page, i));
    }
    let popup = screens[1].1;
    let bar = layer(&s, popup, "Toolbar");
    ex(&mut s, "instance.setProperties", json!({"ids": [bar], "properties": {"Mode": "Markdown"}}));
    let heading = layer(&s, popup, "Heading");
    ex(&mut s, "node.set", json!({"id": heading, "props": {"characters": "Notes"}}));
    ex(&mut s, "node.set", json!({"id": popup, "props": {"width": 600}}));

    let code = |s: &mut Session, id: NodeId| ex(s, "dev.screen", json!({"id": id, "framework": "react", "styling": "tailwind"}));
    let direct = code(&mut s, screens[0].0);
    let pop = code(&mut s, screens[1].0);
    let other = file(&direct, "Direct.tsx");
    assert!(other.contains("<Editor />") && other.contains("w-[400px]"), "the editor fills its place, so each place says its width: {other}");
    let page = file(&pop, "Popup.tsx");
    assert!(page.contains("toolbar={<Toolbar mode=\"Markdown\" />}") && page.contains("heading=\"Notes\""), "{page}");
    assert!(page.contains("w-[600px]"), "the wider instance keeps its width: {page}");
    let definition = file(&pop, "Editor.tsx");
    assert!(definition.contains("toolbar = <Toolbar />") && definition.contains("{toolbar}"), "{definition}");
    assert!(definition.contains("import { Toolbar } from \"./Toolbar\";"), "{definition}");
    assert_eq!(definition, file(&direct, "Editor.tsx"), "one editor for both screens");
    assert!(!file(&pop, "Toolbar.tsx").is_empty(), "{pop}");
    // Both screens name the same component id, and the nested variant of each.
    for (out, variant) in [(&direct, formatted), (&pop, markdown)] {
        assert_eq!(used(out, editor)["id"], editor.0, "{out}");
        assert!(out["facts"]["components"].to_string().contains(&format!("\"variant\":{{\"id\":{},", variant.0)), "{out}");
    }
}

#[test]
fn a_connected_component_stays_the_projects_own() {
    let mut s = Session::new();
    let (set, [primary, _]) = variant_set(&mut s, "Button", "Kind", ["Primary", "Quiet"], 0.0);
    ex(&mut s, "codeConnect.set", json!({"id": set, "language": "react", "importPath": "@/ui/button", "name": "UiButton"}));
    let page = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 390, "height": 600, "name": "Home"})));
    ex(&mut s, "instance.create", json!({"component": primary, "parent": page, "x": 0, "y": 0}));
    for styling in ["tailwind", "css"] {
        let out = ex(&mut s, "dev.screen", json!({"id": page, "framework": "react", "styling": styling}));
        let code = file(&out, "Home.tsx");
        assert_eq!(code.matches("import { UiButton } from \"@/ui/button\";").count(), 1, "{code}");
        assert!(code.contains("<UiButton "), "{code}");
        assert!(out["files"].as_array().into_iter().flatten().all(|f| f["path"] != "Button.tsx"), "{out}");
        assert_eq!(used(&out, set)["codeConnect"][0]["importPath"], "@/ui/button", "{out}");
    }
}

#[test]
fn a_marked_helper_is_told_apart_from_an_app_screen_and_from_an_unmarked_frame() {
    let mut s = Session::new();
    let (home, _, detail) = screens(&mut s);
    let catalogue = idv(&ex(&mut s, "frame.create", json!({"x": 1200, "y": 0, "width": 390, "height": 600, "name": "Catalogue"})));
    ex(&mut s, "proto.flow.add", json!({"start": catalogue, "name": "Clicks"}));
    ex(&mut s, "dev.setImplementation", json!({"ids": [home], "implementation": "screen"}));
    ex(&mut s, "dev.setImplementation", json!({"ids": [catalogue], "implementation": "helper"}));

    let overview = ex(&mut s, "dev.overview", json!({}));
    let marks: Vec<(u64, &str, &str)> = overview["pages"][0]["screens"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| (v["id"].as_u64().unwrap(), v["implementation"].as_str().unwrap(), v["devStatus"].as_str().unwrap()))
        .collect();
    for want in [(home.0, "screen", "none"), (detail.0, "unmarked", "none"), (catalogue.0, "helper", "none")] {
        assert!(marks.contains(&want), "{marks:?}");
    }
    // The filter drops helpers only, and still says which they are.
    let filtered = ex(&mut s, "dev.overview", json!({"skipHelpers": true}));
    let listed = filtered["pages"][0]["screens"].to_string();
    assert!(listed.contains("Home") && listed.contains("Detail") && !listed.contains("Catalogue"), "{listed}");
    assert_eq!(filtered["pages"][0]["helpers"][0]["id"], catalogue.0, "{filtered}");
    assert_eq!(filtered["flows"][0]["screens"], json!([]), "{filtered}");
    // It can still be asked for, and says what it is.
    let one = ex(&mut s, "dev.screen", json!({"id": catalogue, "framework": "react"}));
    assert_eq!(one["screen"]["implementation"], "helper", "{one}");
    assert!(one["notes"][0].as_str().is_some_and(|n| n.contains("not for implementation")), "{one}");
    let context = ex(&mut s, "inspect.designContext", json!({"ids": [catalogue]}));
    assert_eq!((context["nodes"][0]["implementation"].as_str(), context["nodes"][0]["devStatus"].as_str()), (Some("helper"), Some("none")));
    // Saved with the file, undone like any edit.
    let path = std::env::temp_dir().join(format!("reissbrett-implementation-{}.figcraft", std::process::id()));
    ex(&mut s, "file.save", json!({"path": path}));
    let mut back = Session::new();
    ex(&mut back, "file.open", json!({"path": path}));
    assert_eq!(crate::implementation::of(back.doc().unwrap(), catalogue), "helper");
    let _ = std::fs::remove_file(&path);
    ex(&mut s, "edit.undo", json!({}));
    assert_eq!(crate::implementation::of(s.doc().unwrap(), catalogue), "unmarked");
    assert!(s.execute("dev.setImplementation", &json!({"ids": [home], "implementation": "done"})).is_err());
}

#[test]
fn an_instance_handed_over_keeps_its_text_however_many_the_file_has() {
    let mut s = Session::new();
    let (_, [primary, _]) = variant_set(&mut s, "Button", "Kind", ["Primary", "Quiet"], 0.0);
    let frame = |s: &mut Session, name: &str, x: f64| idv(&ex(s, "frame.create", json!({"x": x, "y": 0, "width": 390, "height": 600, "name": name})));
    let pile = frame(&mut s, "Pile", 0.0);
    ex(&mut s, "instance.create", json!({"component": primary, "parent": pile, "x": 0, "y": 0}));
    // Doubled to 2048 instances, all older than the one handed over.
    for _ in 0..11 {
        let all = s.doc().unwrap().node(pile).unwrap().children.clone();
        ex(&mut s, "edit.duplicate", json!({"ids": all}));
    }
    assert!(s.doc().unwrap().node(pile).unwrap().children.len() > 2_000);
    let last = frame(&mut s, "Last", 500.0);
    let i = idv(&ex(&mut s, "instance.create", json!({"component": primary, "parent": last, "x": 0, "y": 0})));
    let label = layer(&s, i, "Label");
    ex(&mut s, "node.set", json!({"id": label, "props": {"characters": "Send"}}));
    let out = ex(&mut s, "dev.screen", json!({"id": last, "framework": "react", "styling": "tailwind"}));
    assert!(file(&out, "Last.tsx").contains("label=\"Send\""), "{out}");
}

#[test]
fn components_past_the_limit_are_named_as_not_defined() {
    let mut s = Session::new();
    let page = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 390, "height": 6000, "name": "Many"})));
    for k in 0..101 {
        let f = idv(&ex(&mut s, "frame.create", json!({"x": 1000, "y": k * 50, "width": 40, "height": 40, "name": format!("Part {k}")})));
        let c = idv(&ex(&mut s, "component.create", json!({"ids": [f]})));
        ex(&mut s, "instance.create", json!({"component": c, "parent": page, "x": 0, "y": k * 50}));
    }
    let out = ex(&mut s, "dev.screen", json!({"id": page, "framework": "react", "styling": "tailwind"}));
    assert!(out["notes"].to_string().contains("not defined, one answer defines at most 100 components"), "{}", out["notes"]);
}

/// The line of `code` that holds `what`.
fn line<'a>(code: &'a str, what: &str) -> &'a str {
    code.lines().find(|l| l.contains(what)).unwrap_or_default()
}

/// Two variants, `On=Yes` (the default) and `On=No`: a badge only the first has, a note only the
/// second has, and a hint whose text differs.
fn uneven_set(s: &mut Session) -> NodeId {
    let ids = ["Yes", "No"].map(|on| {
        let y = if on == "Yes" { 0.0 } else { 200.0 };
        let f = idv(&ex(s, "frame.create", json!({"x": 0, "y": y, "width": 160, "height": 80, "name": format!("On={on}")})));
        ex(s, "layout.add", json!({"ids": [f], "direction": "vertical"}));
        let hint = if on == "Yes" { "Picked" } else { "Not picked" };
        ex(s, "text.create", json!({"text": hint, "x": 0, "y": 0, "parent": f, "props": {"name": "Hint"}}));
        let extra = if on == "Yes" { ("Badge", "New") } else { ("Note", "Tap to pick") };
        let holder = idv(&ex(s, "frame.create", json!({"x": 0, "y": 0, "width": 40, "height": 20, "parent": f, "name": extra.0})));
        ex(s, "layout.add", json!({"ids": [holder], "direction": "horizontal"}));
        ex(s, "text.create", json!({"text": extra.1, "x": 0, "y": 0, "parent": holder}));
        idv(&ex(s, "component.create", json!({"ids": [f]})))
    });
    let set = idv(&ex(s, "component.combineVariants", json!({"ids": ids})));
    ex(s, "node.set", json!({"id": set, "props": {"name": "Choice"}}));
    set
}

#[test]
fn a_layer_only_some_variants_have_is_shown_in_those_only() {
    let mut s = Session::new();
    let set = uneven_set(&mut s);
    let out = ex(&mut s, "dev.component", json!({"id": set, "framework": "react", "styling": "tailwind"}));
    let tsx = file(&out, "Choice.tsx");
    let hidden = "group-data-[on=No]/choice:hidden";
    // The default's own layers leave in the other variant; the text that differs is two layers.
    let badge = tsx.lines().zip(tsx.lines().skip(1)).find(|(_, next)| next.contains(">New<")).map(|(l, _)| l).unwrap_or_default();
    assert!(badge.contains(hidden), "the badge is hidden in On=No: {tsx}");
    assert!(line(tsx, ">Picked<").contains(hidden), "{tsx}");
    // What the other variant alone has is there, hidden until it is that variant.
    let note = tsx.lines().zip(tsx.lines().skip(1)).find(|(_, next)| next.contains(">Tap to pick<")).map(|(l, _)| l).unwrap_or_default();
    for l in [note, line(tsx, ">Not picked<")] {
        let classes = l.split('"').nth(1).unwrap_or_default();
        assert!(classes.split(' ').any(|c| c == "hidden") && !classes.split(' ').any(|c| c == "flex"), "{l} in {tsx}");
        assert!(classes.split(' ').any(|c| c.starts_with("group-data-[on=No]/choice:") && (c.ends_with(":flex") || c.ends_with(":block"))), "{l}");
    }
    let css = ex(&mut s, "dev.component", json!({"id": set, "framework": "react", "styling": "css"}));
    let sheet = file(&css, "choice.css");
    assert!(sheet.contains(".choice[data-on=\"No\"] .badge {\n  display: none;"), "{sheet}");
    assert!(sheet.contains(".choice[data-on=\"No\"] .note {\n  display: flex;"), "{sheet}");
}

#[test]
fn the_picture_note_says_where_tailwind_looks_for_the_assets() {
    use base64::Engine as _;
    let mut s = Session::new();
    let home = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 200, "height": 200, "name": "Home"})));
    let mut png = Vec::new();
    image::RgbImage::new(16, 8).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(png);
    ex(&mut s, "image.place", json!({"data": data, "parent": home}));
    let notes =
        |s: &mut Session, styling: &str| ex(s, "dev.screen", json!({"id": home, "framework": "react", "styling": styling}))["notes"].to_string();
    let tailwind = notes(&mut s, "tailwind");
    assert!(tailwind.contains("the CSS file that imports Tailwind"), "{tailwind}");
    let css = notes(&mut s, "css");
    assert!(!css.contains("imports Tailwind"), "{css}");
}

#[test]
fn a_layer_placed_in_a_bordered_frame_keeps_its_place() {
    let mut s = Session::new();
    let battery = idv(&ex(&mut s, "frame.create", json!({"x": 0, "y": 0, "width": 25, "height": 12, "name": "Battery"})));
    ex(&mut s, "shape.rectangle", json!({"x": 2, "y": 2, "width": 17, "height": 8, "parent": battery}));
    let before = code(&mut s, battery, "html");
    assert!(before.contains("left: 2px;") && before.contains("top: 2px;"), "{before}");
    ex(&mut s, "node.set", json!({"ids": [battery], "props": {"stroke": "#0F172A", "strokeWeight": 1}}));
    let after = code(&mut s, battery, "html");
    assert!(after.contains("border: 1px solid") && after.contains("left: 1px;") && after.contains("top: 1px;"), "{after}");
}
