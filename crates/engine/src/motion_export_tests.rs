//! `motion.export`: a clip as versioned JSON, CSS keyframes and animated SVG (RSB-23).

use base64::Engine as _;
use reissbrett_doc::NodeId;
use serde_json::{Value, json};

use crate::Session;
use crate::components::tests::{ex, idv};

fn key(s: &mut Session, clip: u64, node: NodeId, prop: &str, time: u32, value: Value, easing: &str) {
    ex(s, "motion.keyframe.set", json!({"clip": clip, "node": node, "property": prop, "time": time, "value": value, "easing": easing}));
}

fn clip(s: &mut Session, name: &str) -> u64 {
    ex(s, "motion.clip.create", json!({"name": name, "duration": 1000}))["id"].as_u64().unwrap()
}

fn export(s: &mut Session, params: Value) -> (Value, String) {
    let r = ex(s, "motion.export", params);
    let bytes = base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().unwrap()).unwrap();
    (r, String::from_utf8(bytes).unwrap())
}

fn refused(s: &mut Session, params: Value) -> String {
    s.execute("motion.export", &params).unwrap_err().to_string()
}

fn warnings(r: &Value) -> String {
    r["warnings"].to_string()
}

/// A frame with a card and a label, and a clip that animates every property.
fn scene() -> (Session, NodeId, NodeId) {
    let mut s = Session::new();
    let frame = idv(&ex(&mut s, "node.create", json!({"type": "frame", "x": 0, "y": 0, "width": 400, "height": 300, "name": "Screen"})));
    let card = idv(&ex(&mut s, "shape.rectangle", json!({"x": 0, "y": 0, "width": 100, "height": 50, "parent": frame, "name": "Card"})));
    ex(&mut s, "node.set", json!({"id": card, "fill": "#FF0000"}));
    let label = idv(&ex(&mut s, "node.create", json!({"type": "text", "x": 0, "y": 100, "text": "Hello", "parent": frame, "name": "Label"})));
    let c = clip(&mut s, "Intro");
    key(&mut s, c, card, "x", 0, json!(0), "ease-in");
    key(&mut s, c, card, "x", 1000, json!(200), "linear");
    key(&mut s, c, card, "width", 0, json!(100), "cubic-bezier(0.1, 0.2, 0.3, 1)");
    key(&mut s, c, card, "width", 1000, json!(150), "linear");
    key(&mut s, c, card, "rotation", 0, json!(0), "linear");
    key(&mut s, c, card, "rotation", 1000, json!(90), "linear");
    key(&mut s, c, card, "opacity", 0, json!(0.2), "steps(4)");
    key(&mut s, c, card, "opacity", 1000, json!(1), "linear");
    key(&mut s, c, card, "fill", 0, json!("#FF0000"), "linear");
    key(&mut s, c, card, "fill", 1000, json!("#0000FF"), "linear");
    key(&mut s, c, label, "fontSize", 0, json!(16), "ease-out");
    key(&mut s, c, label, "fontSize", 1000, json!(32), "linear");
    (s, card, label)
}

/// The subset of JSON Schema the motion schema uses.
fn check(root: &Value, schema: &Value, v: &Value, at: &str) {
    if let Some(r) = schema["$ref"].as_str() {
        return check(root, root.pointer(r.trim_start_matches('#')).unwrap(), v, at);
    }
    if let Some(c) = schema.get("const") {
        assert_eq!(v, c, "{at}");
    }
    if let Some(e) = schema["enum"].as_array() {
        assert!(e.contains(v), "{at}: {v}");
    }
    if let Some(t) = schema.get("type") {
        let is = |t: &str| match t {
            "object" => v.is_object(),
            "array" => v.is_array(),
            "string" => v.is_string(),
            "number" => v.is_number(),
            "integer" => v.is_u64() || v.is_i64(),
            "boolean" => v.is_boolean(),
            "null" => v.is_null(),
            other => panic!("type {other}"),
        };
        let fits = t.as_str().map_or_else(|| t.as_array().unwrap().iter().any(|t| is(t.as_str().unwrap())), is);
        assert!(fits, "{at}: {v} is not {t}");
    }
    if let Some(o) = v.as_object() {
        for r in schema["required"].as_array().into_iter().flatten() {
            assert!(o.contains_key(r.as_str().unwrap()), "{at}: {r} missing");
        }
        for (k, x) in o {
            let Some(p) = schema["properties"].get(k) else {
                assert_ne!(schema["additionalProperties"], false, "{at}: {k} isn't in the schema");
                continue;
            };
            check(root, p, x, &format!("{at}/{k}"));
        }
    }
    if let Some(a) = v.as_array() {
        for (i, x) in a.iter().enumerate() {
            check(root, &schema["items"], x, &format!("{at}/{i}"));
        }
    }
}

#[test]
fn json_holds_the_tracks_as_the_versioned_schema_says_and_changes_nothing() {
    let (mut s, card, _) = scene();
    let before = s.doc().unwrap().clone();
    let (r, text) = export(&mut s, json!({"format": "json"}));
    assert_eq!((r["layers"].as_u64(), r["warnings"].as_array().map(Vec::len)), (Some(2), Some(0)), "{r}");
    let v: Value = serde_json::from_str(&text).unwrap();
    let schema: Value = serde_json::from_str(include_str!("../../../docs/schemas/motion-1.schema.json")).unwrap();
    check(&schema, &schema, &v, "");
    assert_eq!(v["clip"], json!({"id": 1, "name": "Intro", "duration": 1000, "loop": false}));
    let track = |prop: &str| v["layers"][0]["tracks"].as_array().unwrap().iter().find(|t| t["property"] == prop).unwrap().clone();
    assert_eq!(v["layers"][0]["node"], json!(card));
    assert_eq!(track("x")["keyframes"], json!([{"time": 0, "value": 0.0, "easing": "ease-in"}, {"time": 1000, "value": 200.0}]));
    assert_eq!(track("opacity")["keyframes"][0]["easing"], "steps(4, end)");
    assert_eq!(track("fill")["keyframes"][1]["value"], "#0000FF");
    assert_eq!(track("width")["base"], 100.0);
    assert_eq!(s.doc().unwrap(), &before, "exporting is not an edit");
}

#[test]
fn css_keeps_the_easing_and_names_the_classes_of_the_html_code() {
    let (mut s, ..) = scene();
    let before = s.doc().unwrap().clone();
    let (r, css) = export(&mut s, json!({"format": "css"}));
    assert_eq!(r["layers"].as_u64(), Some(2), "{r}");
    for wanted in [
        "@keyframes intro-card-translate",
        "@keyframes intro-card-width",
        "@keyframes intro-card-rotate",
        "@keyframes intro-card-fill",
        "@keyframes intro-label-font",
        ".card {",
        ".label {",
        "0% { width: 100px; animation-timing-function: cubic-bezier(0.1, 0.2, 0.3, 1); }",
        "0% { opacity: 0.2; animation-timing-function: steps(4, end); }",
        "0% { font-size: 16px; animation-timing-function: ease-out; }",
        "100% { font-size: 32px; }",
        "100% { rotate: -90deg; }",
        "background-color: oklab(",
        "animation-duration: 1000ms;",
        "animation-iteration-count: 1;",
        "transform-origin: 0 0;",
    ] {
        assert!(css.contains(wanted), "{wanted} in\n{css}");
    }
    // X ends where its track says; the turn about the centre carries the corner down, as on the canvas.
    assert!(css.contains("100% { translate: 200px 100px; }"), "{css}");
    assert_eq!(s.doc().unwrap(), &before);
    ex(&mut s, "motion.clip.loop", json!({"clip": "Intro", "loop": true}));
    assert!(export(&mut s, json!({"format": "css"})).1.contains("animation-iteration-count: infinite;"));
}

#[test]
fn svg_animates_position_turn_size_opacity_colour_and_text() {
    let (mut s, ..) = scene();
    let before = s.doc().unwrap().clone();
    let (r, svg) = export(&mut s, json!({"format": "svg"}));
    assert_eq!(r["layers"].as_u64(), Some(2), "{r} {svg}");
    assert_eq!(r["warnings"].as_array().map(Vec::len), Some(0), "{r}");
    for wanted in [
        "type=\"rotate\" additive=\"sum\"",
        "<animate attributeName=\"opacity\"",
        "<animate attributeName=\"d\"",
        "<animate attributeName=\"fill\" values=\"#ff0000;",
        ";#0000ff\"",
        "dur=\"1000ms\" fill=\"freeze\"",
    ] {
        assert!(svg.contains(wanted), "{wanted} in\n{svg}");
    }
    assert!(!svg.contains("NaN"));
    assert_eq!(s.doc().unwrap(), &before);
}

#[test]
fn svg_writes_a_plain_move_with_its_curve_and_repeats_a_loop() {
    let mut s = Session::new();
    let r = idv(&ex(&mut s, "shape.rectangle", json!({"x": 0, "y": 0, "width": 100, "height": 50})));
    let c = clip(&mut s, "Slide");
    key(&mut s, c, r, "x", 0, json!(0), "ease-in");
    key(&mut s, c, r, "x", 1000, json!(100), "linear");
    ex(&mut s, "motion.clip.loop", json!({"clip": c, "loop": true}));
    let (_, svg) = export(&mut s, json!({"format": "svg"}));
    let wanted = "type=\"translate\" values=\"0 0;100 0\" keyTimes=\"0;1\" calcMode=\"spline\" keySplines=\"0.42 0 1 1\" dur=\"1000ms\" repeatCount=\"indefinite\"";
    assert!(svg.contains(wanted), "{svg}");
    assert_eq!(svg.matches("<animate").count(), 1, "nothing else moves: {svg}");
    // The picture holds the whole way.
    assert!(svg.starts_with("<svg width=\"200\" height=\"50\""), "{svg}");
    // steps() jumps: two keys at each time.
    ex(&mut s, "motion.easing.set", json!({"clip": c, "node": r, "property": "x", "time": 0, "easing": "steps(2)"}));
    let (_, svg) = export(&mut s, json!({"format": "svg"}));
    assert!(svg.contains("values=\"0 0;0 0;50 0;50 0;100 0\" keyTimes=\"0;0.5;0.5;1;1\""), "{svg}");
}

#[test]
fn what_is_left_out_is_said_and_nothing_to_animate_is_refused() {
    let mut s = Session::new();
    assert!(refused(&mut s, json!({"format": "json"})).contains("no motion clip"));
    let r = idv(&ex(&mut s, "shape.rectangle", json!({"x": 0, "y": 0, "width": 100, "height": 50, "name": "Box"})));
    let other = idv(&ex(&mut s, "shape.rectangle", json!({"x": 300, "y": 0, "width": 10, "height": 10})));
    let c = clip(&mut s, "One");
    assert!(refused(&mut s, json!({"format": "css"})).contains("no animation to export"));
    assert!(refused(&mut s, json!({"format": "lottie"})).contains("json|css|svg|gif|mp4|webm"));
    key(&mut s, c, r, "fill", 0, json!("#000000"), "linear");
    key(&mut s, c, r, "x", 500, json!(0), "linear");
    // The layer's own value all along: data for JSON, but nothing CSS or SVG would animate.
    ex(&mut s, "motion.keyframe.delete", json!({"clip": c, "node": r, "property": "fill", "time": 0}));
    assert!(refused(&mut s, json!({"format": "css"})).contains("changes nothing"));
    assert!(refused(&mut s, json!({"format": "svg"})).contains("changes nothing"));
    assert!(refused(&mut s, json!({"format": "json", "ids": [other]})).contains("not among the exported ones"));
    // A fill that is gone: the track is inapplicable and named.
    key(&mut s, c, r, "fill", 0, json!("#000000"), "linear");
    key(&mut s, c, r, "x", 1000, json!(50), "linear");
    ex(&mut s, "node.set", json!({"id": r, "fills": []}));
    let (out, _) = export(&mut s, json!({"format": "json"}));
    assert!(warnings(&out).contains("Box: its fill track is left out (the layer has no such property)"), "{out}");
    clip(&mut s, "Two");
    assert!(refused(&mut s, json!({"format": "json"})).contains("several clips"));
    ex(&mut s, "select.set", json!({"ids": [r]}));
    ex(&mut s, "edit.delete", json!({}));
    assert!(refused(&mut s, json!({"format": "json", "clip": "One"})).contains("its layer was deleted"));
}

#[test]
fn auto_layout_places_its_children_whatever_their_x_track_says() {
    let mut s = Session::new();
    let frame = idv(&ex(&mut s, "node.create", json!({"type": "frame", "x": 0, "y": 0, "width": 300, "height": 100, "name": "Row"})));
    let a = idv(&ex(&mut s, "shape.rectangle", json!({"width": 50, "height": 50, "parent": frame, "name": "A"})));
    let b = idv(&ex(&mut s, "shape.rectangle", json!({"x": 100, "width": 50, "height": 50, "parent": frame, "name": "B"})));
    ex(&mut s, "node.set", json!({"id": frame, "layout": "horizontal", "gap": 10}));
    let c = clip(&mut s, "Grow");
    key(&mut s, c, a, "width", 0, json!(50), "linear");
    key(&mut s, c, a, "width", 1000, json!(100), "linear");
    key(&mut s, c, a, "x", 0, json!(0), "linear");
    key(&mut s, c, a, "x", 1000, json!(80), "linear");
    let (out, _) = export(&mut s, json!({"format": "css"}));
    assert!(warnings(&out).contains("A: its x track changes nothing"), "{out}");
    assert!(warnings(&out).contains("other layers move or resize") && warnings(&out).contains('B'), "{out}");
    // The SVG moves the sibling the growing layer pushes along.
    let (out, svg) = export(&mut s, json!({"format": "svg"}));
    assert_eq!(out["layers"].as_u64(), Some(2), "{out}");
    assert!(svg.contains("type=\"translate\" values=\"0 0;50 0\""), "B moves with A's width: {svg}");
    assert!(ex(&mut s, "node.get", json!({"id": b}))["x"].as_f64().unwrap() < 100.0);
}

#[test]
fn a_path_writes_the_file_and_names_the_format() {
    let (mut s, ..) = scene();
    let dir = std::env::temp_dir().join(format!("reissbrett-motion-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("intro.svg");
    let r = ex(&mut s, "motion.export", json!({"path": path.to_string_lossy()}));
    assert_eq!(r["format"], "svg");
    assert!(std::fs::read_to_string(&path).unwrap().starts_with("<svg"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A white 100 x 60 frame with a red 20 x 20 square that moves 80 px right over 500 ms.
fn moving(looping: bool) -> (Session, NodeId, NodeId, u64) {
    let mut s = Session::new();
    let frame = idv(&ex(&mut s, "node.create", json!({"type": "frame", "x": 0, "y": 0, "width": 100, "height": 60, "name": "Screen"})));
    let square = idv(&ex(&mut s, "shape.rectangle", json!({"x": 0, "y": 20, "width": 20, "height": 20, "parent": frame, "name": "Square"})));
    ex(&mut s, "node.set", json!({"id": square, "fill": "#FF0000"}));
    let c = ex(&mut s, "motion.clip.create", json!({"name": "Slide", "duration": 500, "loop": looping}))["id"].as_u64().unwrap();
    key(&mut s, c, square, "x", 0, json!(0), "linear");
    key(&mut s, c, square, "x", 500, json!(80), "linear");
    (s, frame, square, c)
}

fn bytes(r: &Value) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(r["data"].as_str().unwrap()).unwrap()
}

/// The square's left edge at `t` ms, as `motion.evaluate` reads the clip.
fn left(s: &mut Session, clip: u64, t: u32) -> u32 {
    ex(s, "motion.evaluate", json!({"clip": clip, "time": t}))["values"][0]["value"].as_f64().unwrap().round() as u32
}

/// Whether the picture shows the square with its left edge at `x`, on white.
fn square_at(rgba: &[u8], x: u32) -> bool {
    let at = |px: u32| &rgba[((30 * 100 + px) * 4) as usize..][..3];
    let red = |px| matches!(at(px), [r, g, b] if *r > 200 && *g < 70 && *b < 70);
    let white = |px| at(px).iter().all(|c| *c > 230);
    red(x + 2) && red(x + 17) && (x < 4 || white(x - 3)) && (x + 24 > 99 || white(x + 23))
}

fn gif_frames(data: &[u8]) -> Vec<(u32, image::RgbaImage)> {
    use image::AnimationDecoder as _;
    let frames = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(data)).unwrap().into_frames().collect_frames().unwrap();
    frames.into_iter().map(|f| (f.delay().numer_denom_ms().0 / f.delay().numer_denom_ms().1, f.into_buffer())).collect()
}

#[test]
fn a_gif_shows_the_clip_at_its_frame_rate_and_repeats_as_chosen() {
    let (mut s, frame, _, c) = moving(false);
    let before = serde_json::to_value(s.doc().unwrap()).unwrap();
    let r = ex(&mut s, "motion.export", json!({"format": "gif", "fps": 10, "ids": [frame]}));
    assert_eq!((r["frames"].as_u64(), r["width"].as_u64(), r["height"].as_u64(), r["loop"].as_bool()), (Some(5), Some(100), Some(60), Some(false)));
    let data = bytes(&r);
    assert!(!data.windows(11).any(|w| w == b"NETSCAPE2.0"), "a clip that plays once makes a GIF that plays once");
    let frames = gif_frames(&data);
    assert_eq!(frames.iter().map(|f| f.0).collect::<Vec<_>>(), [100; 5]);
    // The start, the frames in between and, in the last frame, the end of the clip.
    for ((_, picture), t) in frames.iter().zip([0, 100, 200, 300, 500]) {
        let x = left(&mut s, c, t);
        assert!(square_at(picture.as_raw(), x), "at {t} ms the square is at {x}");
    }
    assert_eq!(serde_json::to_value(s.doc().unwrap()).unwrap(), before, "exporting leaves the document alone");

    // Repeating, the last frame stops short of the end, which is the start again. 20 fps: 50 ms.
    let r = ex(&mut s, "motion.export", json!({"format": "gif", "fps": 20, "loop": true}));
    let data = bytes(&r);
    assert!(data.windows(11).any(|w| w == b"NETSCAPE2.0"));
    let frames = gif_frames(&data);
    assert_eq!((frames.len(), frames[9].0), (10, 50));
    let x = left(&mut s, c, 450);
    assert!(square_at(frames[9].1.as_raw(), x), "{x}");
}

#[test]
fn mp4_and_webm_carry_the_frames_of_the_clip() {
    let (mut s, _, _, c) = moving(false);
    let r = ex(&mut s, "motion.export", json!({"format": "mp4", "fps": 10}));
    assert_eq!((r["frames"].as_u64(), r["fps"].as_u64(), r["width"].as_u64()), (Some(5), Some(10), Some(100)));
    assert_eq!(r["warnings"], json!([]));
    let clip = reissbrett_format::video::Clip::open(std::sync::Arc::new(bytes(&r))).expect("an H.264 MP4");
    assert!((clip.timing().0 - 0.5).abs() < 0.01, "{:?}", clip.timing());
    let mut player = reissbrett_format::video::Player::new(clip).unwrap();
    for (frame, t) in [(0, 0), (2, 200), (4, 500)] {
        let picture = player.frame_at(f64::from(frame) * 0.1 + 0.05).unwrap();
        let x = left(&mut s, c, t);
        assert!(square_at(&picture.rgba, x), "frame {frame} shows {t} ms");
    }

    let r = ex(&mut s, "motion.export", json!({"format": "webm", "fps": 10, "quality": 40}));
    let data = bytes(&r);
    assert!(data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]), "a WebM starts with the EBML header");
    assert_eq!((r["frames"].as_u64(), r["height"].as_u64()), (Some(5), Some(60)));
}

#[test]
fn what_cannot_be_drawn_is_refused_before_a_file_is_written() {
    let (mut s, frame, square, c) = moving(false);
    for (params, why) in [
        (json!({"format": "gif", "fps": 51}), "`fps`"),
        (json!({"format": "mp4", "fps": 61}), "`fps`"),
        (json!({"format": "gif", "quality": 0}), "quality"),
        (json!({"format": "mp4", "loop": true}), "`loop` is for GIF"),
        (json!({"format": "gif", "scale": 0}), "`scale`"),
        (json!({"format": "svg", "fps": 10}), "`fps` is for gif"),
        (json!({"format": "gif", "ids": [frame, square]}), "one layer"),
    ] {
        let e = refused(&mut s, params.clone());
        assert!(e.contains(why), "{params}: {e}");
    }

    // Stopping it writes no file.
    let dir = std::env::temp_dir().join(format!("reissbrett-motion-stop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stopped.gif");
    let job = crate::cmd::motion::RenderedExport::prepare(&s, &json!({"path": path.to_string_lossy()})).unwrap();
    assert!(job.run(&mut |_, _| false).unwrap_err().to_string().contains("stopped"));
    assert!(!path.exists());
    let mut last = (0, 0);
    let job = crate::cmd::motion::RenderedExport::prepare(&s, &json!({"path": path.to_string_lossy(), "fps": 10})).unwrap();
    job.run(&mut |done, all| {
        last = (done, all);
        true
    })
    .unwrap();
    assert_eq!((last, gif_frames(&std::fs::read(&path).unwrap()).len()), ((10, 10), 5));
    std::fs::remove_dir_all(&dir).unwrap();

    // Too large for H.264's levels, for a picture's side, and in frames.
    ex(&mut s, "node.set", json!({"id": frame, "width": 8000, "height": 8000}));
    let e = refused(&mut s, json!({"format": "mp4", "fps": 60}));
    assert!(e.contains("H.264 has no level"), "{e}");
    ex(&mut s, "node.set", json!({"id": frame, "width": 9000, "height": 60}));
    let e = refused(&mut s, json!({"format": "webm"}));
    assert!(e.contains("a side"), "{e}");
    ex(&mut s, "motion.clip.duration", json!({"clip": c, "duration": 3_600_000}));
    let e = refused(&mut s, json!({"format": "gif"}));
    assert!(e.contains("frames"), "{e}");
}

#[test]
fn the_frame_is_the_only_animated_one_or_has_to_be_named() {
    let (mut s, frame, _, c) = moving(true);
    let other = idv(&ex(&mut s, "node.create", json!({"type": "frame", "x": 200, "y": 0, "width": 50, "height": 50, "name": "Other"})));
    let e = refused(&mut s, json!({"format": "gif", "ids": [other]}));
    assert!(e.contains("no animation"), "{e}");
    let dot = idv(&ex(&mut s, "shape.rectangle", json!({"x": 10, "y": 10, "width": 10, "height": 10, "parent": other, "name": "Dot"})));
    key(&mut s, c, dot, "opacity", 0, json!(1), "linear");
    let e = refused(&mut s, json!({"format": "gif"}));
    assert!(e.contains("`ids` is needed") && e.contains("Screen") && e.contains("Other"), "{e}");
    // A track that holds the layer's own value animates nothing.
    let e = refused(&mut s, json!({"format": "gif", "ids": [other]}));
    assert!(e.contains("changes nothing"), "{e}");
    let r = ex(&mut s, "motion.export", json!({"format": "gif", "ids": [frame], "fps": 10}));
    assert!(warnings(&r).contains("not among the exported ones"), "{r}");
}
