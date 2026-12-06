//! Builders for `.xd` archives from JSON written for these tests (test support).
//!
//! There are no real XD files in this repository and none may be fetched, so every archive here is
//! made from made-up content that follows the layout `super` documents. They show that the reader
//! handles that layout and refuses hostile archives; they do not show that files Adobe XD writes
//! open: real-world compatibility is unverified.

use serde_json::{Value, json};

/// What `mimetype` holds in a project archive.
const MIME: &str = "application/vnd.adobe.sparkler.project+dcxucf";

/// An archive of `members` (name, bytes) after a `mimetype` member.
pub fn archive_bytes(members: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut z = craft_zip::Writer::new();
    let stored = craft_zip::Compression::Stored;
    let packed = craft_zip::Compression::Deflated;
    let _ = z.add("mimetype", MIME.as_bytes(), stored);
    for (name, data) in members {
        let _ = z.add(name, data, packed);
    }
    z.finish().unwrap_or_default()
}

/// [`archive_bytes`] of JSON members.
pub fn archive(members: &[(&str, Value)]) -> Vec<u8> {
    let members: Vec<(&str, Vec<u8>)> = members.iter().map(|(n, v)| (*n, v.to_string().into_bytes())).collect();
    archive_bytes(&members)
}

/// One artboard named "Home" at `(x, y)`, 400 × 300, holding `layers` (in document coordinates);
/// `resources` is the `resources` object of the shared resource file (gradients, clip paths).
pub fn one_board(x: f64, y: f64, layers: Value, resources: Value) -> Vec<u8> {
    let manifest = json!({"children": [{"path": "artwork", "children": [
        {"path": "pasteboard"},
        {"path": "artboard-a1", "name": "Home", "uxdesign#bounds": {"x": x, "y": y, "width": 400, "height": 300}}
    ]}]});
    archive(&[
        ("manifest", manifest),
        ("artwork/pasteboard/graphics/graphicContent.agc", json!({"children": []})),
        ("artwork/artboard-a1/graphics/graphicContent.agc", board(layers)),
        ("resources/graphics/graphicContent.agc", json!({"resources": resources})),
    ])
}

/// The layer file of an artboard holding `layers`, on a white fill.
pub fn board(layers: Value) -> Value {
    json!({"children": [{"type": "artboard", "artboard": {"children": layers},
        "style": {"fill": solid(255, 255, 255)}}]})
}

/// `{a: 1, d: 1, tx, ty}`: a move.
pub fn at(tx: f64, ty: f64) -> Value {
    json!({"a": 1, "b": 0, "c": 0, "d": 1, "tx": tx, "ty": ty})
}

/// A solid fill, channels 0 to 255.
pub fn solid(r: u8, g: u8, b: u8) -> Value {
    json!({"type": "solid", "color": {"mode": "RGB", "value": {"r": r, "g": g, "b": b}}})
}

/// A 4 × 4 PNG, for the image resource of [`sample`].
pub fn png() -> Vec<u8> {
    let mut out = Vec::new();
    let pixels = image::RgbaImage::from_fn(4, 4, |x, y| image::Rgba([(x * 60) as u8, (y * 60) as u8, 128, 255]));
    let _ = pixels.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png);
    out
}

/// Two artboards ("Home" and "Details") and loose layers on the pasteboard: a rectangle with
/// rounded corners, an ellipse, a line, a path, a group, an image fill (the image is in the
/// archive as `resources/img1`) and point text with two styled ranges.
pub fn sample() -> Vec<u8> {
    let manifest = json!({"children": [{"path": "artwork", "children": [
        {"path": "pasteboard"},
        {"path": "artboard-home", "name": "Home", "uxdesign#bounds": {"x": 0, "y": 0, "width": 360, "height": 640}},
        {"path": "artboard-details", "name": "Details", "uxdesign#bounds": {"x": 500, "y": 0, "width": 360, "height": 640}}
    ]}]});
    let home = json!([
        {"type": "shape", "name": "Card", "transform": at(20.0, 20.0), "style": {"fill": solid(240, 240, 250), "stroke": {"type": "solid", "color": {"mode": "RGB", "value": {"r": 0, "g": 0, "b": 0}}, "width": 2}},
         "shape": {"type": "rect", "x": 0, "y": 0, "width": 320, "height": 120, "r": 12}},
        {"type": "shape", "name": "Dot", "transform": at(40.0, 40.0), "style": {"fill": solid(220, 30, 30)},
         "shape": {"type": "circle", "cx": 16, "cy": 16, "r": 16}},
        {"type": "shape", "name": "Rule", "transform": at(20.0, 160.0), "style": {"stroke": {"type": "solid", "color": {"mode": "RGB", "value": {"r": 90, "g": 90, "b": 90}}, "width": 1}},
         "shape": {"type": "line", "x1": 0, "y1": 0, "x2": 320, "y2": 0}},
        {"type": "shape", "name": "Arrow", "transform": at(20.0, 180.0), "style": {"fill": solid(10, 120, 60)},
         "shape": {"type": "path", "path": "M0 0 L40 20 L0 40 Z"}},
        {"type": "group", "name": "Photos", "transform": at(20.0, 240.0), "group": {"children": [
            {"type": "shape", "name": "Photo", "transform": at(0.0, 0.0),
             "style": {"fill": {"type": "pattern", "pattern": {"width": 4, "height": 4, "meta": {"ux": {"scaleBehavior": "fill", "uid": "img1"}}}}},
             "shape": {"type": "rect", "x": 0, "y": 0, "width": 160, "height": 120}}
        ]}},
        {"type": "text", "name": "Heading", "transform": at(20.0, 400.0),
         "meta": {"ux": {"rangedStyles": [
             {"length": 5, "fontFamily": "Sans", "fontStyle": "Bold", "fontSize": 24, "charSpacing": 0, "fill": {"value": 4294901760_u64}},
             {"length": 6, "fontFamily": "Sans", "fontStyle": "Regular", "fontSize": 24, "charSpacing": 0, "fill": {"value": 4278190080_u64}}
         ]}},
         "style": {"fill": solid(0, 0, 0), "font": {"family": "Sans", "style": "Regular", "size": 24}, "textAttributes": {"paragraphAlign": "left"}},
         "text": {"frame": {"type": "positioned"}, "paragraphs": [{"lines": [[{"x": 0, "y": 0, "from": 0, "to": 11}]]}], "rawText": "Hello world\n"}}
    ]);
    let details = json!([
        {"type": "shape", "name": "Panel", "transform": at(520.0, 20.0), "style": {"fill": solid(255, 250, 230)},
         "shape": {"type": "rect", "x": 0, "y": 0, "width": 320, "height": 200}}
    ]);
    let pasteboard = json!({"children": [
        {"type": "shape", "name": "Sticker", "transform": at(-120.0, -80.0), "style": {"fill": solid(250, 200, 0)},
         "shape": {"type": "circle", "cx": 20, "cy": 20, "r": 20}}
    ]});
    archive_bytes(&[
        ("manifest", manifest.to_string().into_bytes()),
        ("artwork/pasteboard/graphics/graphicContent.agc", pasteboard.to_string().into_bytes()),
        ("artwork/artboard-home/graphics/graphicContent.agc", board(home).to_string().into_bytes()),
        ("artwork/artboard-details/graphics/graphicContent.agc", board(details).to_string().into_bytes()),
        ("resources/graphics/graphicContent.agc", json!({"resources": {}}).to_string().into_bytes()),
        ("resources/img1", png()),
    ])
}

/// `sample` cut off in the middle: a damaged download.
pub fn truncated() -> Vec<u8> {
    let mut bytes = sample();
    bytes.truncate(bytes.len() / 2);
    bytes
}

/// A well-formed archive whose layer file is `megabytes` MiB of blanks: a few kilobytes that
/// expand a thousandfold.
pub fn bomb(megabytes: usize) -> Vec<u8> {
    let manifest = json!({"children": [{"path": "artwork", "children": [
        {"path": "artboard-a1", "name": "Home", "uxdesign#bounds": {"x": 0, "y": 0, "width": 10, "height": 10}}
    ]}]});
    let mut layers = b"{\"children\": [".to_vec();
    layers.resize(megabytes << 20, b' ');
    layers.extend_from_slice(b"]}");
    archive_bytes(&[("manifest", manifest.to_string().into_bytes()), ("artwork/artboard-a1/graphics/graphicContent.agc", layers)])
}

/// An artboard whose layers are groups inside groups `depth` deep, past what JSON is read at.
pub fn deeply_nested(depth: usize) -> Vec<u8> {
    let mut deep = json!({"type": "shape", "shape": {"type": "rect", "width": 1, "height": 1}});
    for _ in 0..depth {
        deep = json!({"type": "group", "group": {"children": [deep]}});
    }
    one_board(0.0, 0.0, json!([deep]), json!({}))
}

/// A group clipped by a clip path that holds that same group, and a shape.
pub fn recursive_clip() -> Vec<u8> {
    let looped = json!({"type": "group", "name": "Loop", "style": {"clipPath": {"ref": "c"}}, "group": {"children": [
        {"type": "shape", "shape": {"type": "rect", "width": 5, "height": 5}}]}});
    let clips = json!({"clipPaths": {"c": {"children": [looped.clone(), {"type": "shape", "shape": {"type": "rect", "width": 2, "height": 2}}]}}});
    one_board(0.0, 0.0, json!([looped]), clips)
}
