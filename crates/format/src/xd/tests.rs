use std::io::{Cursor, Write};

use reissbrett_doc::geom::Point;
use reissbrett_doc::{Document, Node, NodeKind};
use serde_json::json;
use zip::write::SimpleFileOptions;

use super::fixtures::{archive, at, bomb, deeply_nested, one_board, recursive_clip, sample, solid, truncated};
use super::{LIMITS, Limits, import, import_within};

fn named<'d>(doc: &'d Document, name: &str) -> &'d Node {
    doc.nodes().find(|n| n.name == name).unwrap_or_else(|| panic!("no layer {name}"))
}

fn origin(doc: &Document, name: &str) -> Point {
    doc.world_transform(named(doc, name).id) * Point::ORIGIN
}

#[test]
fn artboards_become_frames_with_their_layers_inside() {
    let layers = json!([
        {"type": "shape", "name": "Card", "transform": at(1020.0, 540.0), "style": {"fill": solid(200, 10, 10)},
         "shape": {"type": "rect", "x": 0, "y": 0, "width": 100, "height": 50, "r": [8, 8, 0, 0]}},
        {"type": "group", "name": "Icons", "transform": at(1100.0, 600.0), "group": {"children": [
            {"type": "shape", "name": "Dot", "transform": at(10.0, 0.0), "style": {"fill": solid(0, 0, 255)},
             "shape": {"type": "circle", "cx": 8, "cy": 8, "r": 8}},
            {"type": "shape", "name": "Chevron", "transform": at(40.0, 0.0),
             "style": {"stroke": {"type": "solid", "color": {"mode": "RGB", "value": {"r": 0, "g": 0, "b": 0}}, "width": 2}},
             "shape": {"type": "path", "path": "M 2 2 L 8 6 L 2 10"}}
        ]}}
    ]);
    let (doc, warnings) = import(&one_board(1000.0, 500.0, layers, json!({})), "Design").unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let home = named(&doc, "Home");
    assert!(home.kind.is_frame_like() && home.clip, "artboards are clipping frames");
    let card = named(&doc, "Card");
    assert_eq!(card.parent, Some(home.id));
    // Placed inside the frame where the document coordinates put it.
    let (frame, c) = (origin(&doc, "Home"), origin(&doc, "Card"));
    assert!((c.x - frame.x - 20.0).abs() < 1e-6 && (c.y - frame.y - 40.0).abs() < 1e-6, "{c:?} in {frame:?}");
    assert!(card.corners.radii[0] > 0.0 && card.corners.radii[2] == 0.0, "per-corner radii kept: {:?}", card.corners.radii);
    assert!(matches!(named(&doc, "Icons").kind, NodeKind::Group));
    assert!(matches!(named(&doc, "Dot").kind, NodeKind::Ellipse { .. }));
    let chevron = named(&doc, "Chevron");
    assert!(matches!(chevron.kind, NodeKind::Vector { .. }) && !chevron.strokes.is_empty() && chevron.fills.is_empty());
    // The group's offset carries to its layers, and the vector's box starts where its path does.
    let (dot, chev) = (origin(&doc, "Dot"), origin(&doc, "Chevron"));
    assert!((chev.x - dot.x - 32.0).abs() < 1e-6 && (chev.y - dot.y - 2.0).abs() < 1e-6, "{chev:?} vs {dot:?}");
}

#[test]
fn gradients_images_clips_shadows_and_ranged_text_come_across() {
    let layers = json!([
        {"type": "shape", "name": "Banner", "transform": at(0.0, 0.0),
         "style": {"fill": {"type": "gradient", "gradient": {"x1": 0, "y1": 0.5, "x2": 1, "y2": 0.5, "units": "objectBoundingBox", "ref": "g1"}},
                   "filters": [{"type": "dropShadow", "params": {"dropShadows": [{"dx": 0, "dy": 3, "r": 6,
                       "color": {"mode": "RGB", "value": {"r": 0, "g": 0, "b": 0}, "alpha": 0.2}}]}}]},
         "shape": {"type": "rect", "x": 0, "y": 0, "width": 200, "height": 40}},
        {"type": "shape", "name": "Photo", "transform": at(0.0, 50.0),
         "style": {"fill": {"type": "pattern", "pattern": {"width": 10, "height": 10, "meta": {"ux": {"scaleBehavior": "fill", "uid": "abc123"}}}}},
         "shape": {"type": "rect", "x": 0, "y": 0, "width": 100, "height": 100}},
        {"type": "group", "name": "Grid", "transform": at(0.0, 200.0), "style": {"clipPath": {"ref": "c1"}}, "group": {"children": [
            {"type": "shape", "name": "Cell", "transform": at(0.0, 0.0), "style": {"fill": solid(1, 2, 3)},
             "shape": {"type": "rect", "x": 0, "y": 0, "width": 300, "height": 300}}
        ]}},
        {"type": "text", "name": "Title", "transform": at(200.0, 100.0),
         "meta": {"ux": {"rangedStyles": [
             {"length": 4, "fontFamily": "Sans", "fontStyle": "Bold", "fontSize": 20, "charSpacing": 0, "fill": {"value": 4294901760_u64}},
             {"length": 6, "fontFamily": "Sans", "fontStyle": "Regular", "fontSize": 20, "charSpacing": 0, "fill": {"value": 4278190080_u64}}
         ]}},
         "style": {"fill": solid(0, 0, 0), "font": {"family": "Sans", "style": "Regular", "size": 20}, "textAttributes": {"paragraphAlign": "center", "letterSpacing": 50}},
         "text": {"frame": {"type": "positioned"}, "paragraphs": [{"lines": [[{"x": -50, "y": 0, "from": 0, "to": 10}]]}], "rawText": "Big plain\n"}},
        {"type": "text", "name": "Link", "transform": at(0.0, 300.0),
         "meta": {"ux": {"rangedStyles": [{"length": 4, "fontFamily": "Sans", "fontSize": 12, "underline": true, "fill": {"value": 4278190080_u64}}]}},
         "style": {"fill": solid(0, 0, 0), "font": {"family": "Sans", "style": "Regular", "size": 12}},
         "text": {"frame": {"type": "area", "width": 100, "height": 20}, "paragraphs": [], "rawText": "Docs"}}
    ]);
    let resources = json!({
        "gradients": {"g1": {"type": "linear", "stops": [
            {"offset": 0, "color": {"mode": "RGB", "value": {"r": 255, "g": 0, "b": 0}}},
            {"offset": 1, "color": {"mode": "RGB", "value": {"r": 0, "g": 0, "b": 255}}}]}},
        "clipPaths": {"c1": {"type": "clipPath", "children": [{"type": "shape", "shape": {"type": "rect", "x": 0, "y": 0, "width": 50, "height": 50}}]}}
    });
    let (doc, _) = import(&one_board(0.0, 0.0, layers, resources), "Design").unwrap();
    let banner = named(&doc, "Banner");
    assert!(matches!(banner.fills[0].kind, reissbrett_doc::color::PaintKind::Gradient(_)));
    assert_eq!(banner.effects.len(), 1);
    // The image isn't in the archive: the layer still has its image fill (shown as missing).
    assert!(matches!(named(&doc, "Photo").fills[0].kind, reissbrett_doc::color::PaintKind::Image(_)));
    let grid = named(&doc, "Grid");
    let first = doc.node(grid.children[0]).unwrap();
    assert!(first.is_mask && first.fills.iter().any(|f| f.visible && f.opacity > 0.0), "the clip path masks the group's layers, opaque");
    assert!(grid.height < 300.0, "the group takes the clip's bounds, not the cell's");
    let title = named(&doc, "Title");
    let NodeKind::Text(t) = &title.kind else { panic!("not text") };
    assert_eq!(t.characters, "Big plain", "the closing line break is dropped");
    assert!(t.runs.len() >= 2, "each styled range keeps its style: {:?}", t.runs);
    assert!(t.style.letter_spacing.resolve(20.0) > 0.0, "character spacing is a share of the size");
    // One range over the whole text keeps what only ranges carry.
    let NodeKind::Text(link) = &named(&doc, "Link").kind else { panic!("not text") };
    let underlined = |st: &reissbrett_doc::TextStyle| st.decoration == reissbrett_doc::TextDecoration::Underline;
    assert!(underlined(&link.style) || link.runs.iter().any(|r| underlined(&r.style)), "{link:?}");
    // Centred point text sits centred on its anchor.
    let o = origin(&doc, "Title");
    assert!((o.x + title.width / 2.0 - 200.0).abs() < 1e-6 && o.y < 100.0, "{o:?} width {}", title.width);
}

#[test]
fn pasteboard_layers_and_unknown_kinds() {
    let manifest = json!({"children": [{"path": "artwork", "children": [{"path": "pasteboard"}, {"path": "../evil", "name": "Bad"}]}]});
    let paste = json!({"children": [
        {"type": "shape", "name": "Loose", "transform": at(-50.0, -60.0), "style": {"fill": solid(9, 9, 9)},
         "shape": {"type": "rect", "x": 0, "y": 0, "width": 10, "height": 10}},
        {"type": "widget", "name": "Odd"}
    ]});
    let bytes = archive(&[("manifest", manifest), ("artwork/pasteboard/graphics/graphicContent.agc", paste)]);
    let (doc, warnings) = import(&bytes, "Loose").unwrap();
    let o = origin(&doc, "Loose");
    assert!((o.x + 50.0).abs() < 1e-6 && (o.y + 60.0).abs() < 1e-6);
    assert!(warnings.iter().any(|w| w.contains("widget")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("folder")), "{warnings:?}");
}

#[test]
fn damaged_and_hostile_files_fail_cleanly() {
    assert!(import(b"not a zip", "x").is_err());
    // A ZIP without the XD project type.
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    z.start_file("manifest", SimpleFileOptions::default()).unwrap();
    z.write_all(b"{}").unwrap();
    assert!(import(&z.finish().unwrap().into_inner(), "x").is_err());
    // No manifest, a broken one, and an artboard whose layers are not JSON.
    assert!(import(&archive(&[]), "x").is_err());
    let manifest = json!({"children": [{"path": "artwork", "children": [{"path": "artboard-b", "name": "B", "uxdesign#bounds": {"x": 0, "y": 0, "width": 1, "height": 1}}]}]});
    let mut bytes = archive(&[("manifest", manifest)]);
    let (_, warnings) = import(&bytes, "x").unwrap();
    assert!(!warnings.is_empty());
    bytes.truncate(bytes.len() / 2);
    assert!(import(&bytes, "x").is_err());
    // Odd values and wrong types everywhere.
    let junk = json!([
        {"type": "shape", "transform": {"a": "x", "tx": f64::MAX}, "shape": {"type": "rect", "width": -5, "height": null, "r": "big"}},
        {"type": "shape", "shape": {"type": "path", "path": "M 1 1 L nonsense"}},
        {"type": "shape", "shape": {"type": "circle"}},
        {"type": "text", "text": {"rawText": 5, "paragraphs": "no"}, "meta": {"ux": {"rangedStyles": [{"length": 1e30}, {"length": -1}]}}},
        {"type": "text", "text": {"rawText": "ab"}, "meta": {"ux": {"rangedStyles": [{"length": 99}, {"length": 99}]}}},
        {"type": "group", "style": {"clipPath": {"ref": "missing"}}, "group": {"children": 3}},
        {"type": "shape", "style": {"fill": {"type": "gradient", "gradient": {"ref": "nope"}}, "filters": [{"type": "x"}, 3]},
         "shape": {"type": "rect", "width": 1, "height": 1}},
        {"type": "shape", "style": {"fill": {"type": "pattern", "pattern": {"meta": {"ux": {"uid": "../../manifest"}}}}},
         "shape": {"type": "rect", "width": 1, "height": 1}},
        null, 7, "text"
    ]);
    let (doc, warnings) = import(&one_board(0.0, 0.0, junk, json!({"clipPaths": 4})), "x").unwrap();
    assert!(warnings.iter().any(|w| w.contains("path data")), "{warnings:?}");
    assert!(doc.nodes().count() > 1);
}

#[test]
fn a_sample_file_comes_across_with_its_image_and_text() {
    let (doc, warnings) = import(&sample(), "Sample").unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let (home, details) = (named(&doc, "Home"), named(&doc, "Details"));
    assert!(home.kind.is_frame_like() && details.kind.is_frame_like());
    assert!(origin(&doc, "Details").x > origin(&doc, "Home").x + home.width, "artboards keep their places");
    for name in ["Card", "Dot", "Rule", "Arrow", "Photos", "Heading"] {
        assert!(named(&doc, name).parent.is_some(), "{name}");
    }
    assert!(doc.nodes().any(|n| n.name == "Sticker"), "pasteboard layers come across");
    assert!(!doc.images.is_empty(), "the image resource is in the document");
    let NodeKind::Text(t) = &named(&doc, "Heading").kind else { panic!("not text") };
    assert_eq!(t.characters, "Hello world");
    assert!(t.runs.len() >= 2, "{:?}", t.runs);
}

#[test]
fn what_is_left_out_is_reported_with_how_often() {
    let widget = |name: &str| json!({"type": "widget", "name": name});
    let layers = json!([widget("A"), widget("B"), widget("C"), {"type": "shape", "shape": {"type": "polyhedron"}}]);
    let (_, warnings) = import(&one_board(0.0, 0.0, layers, json!({})), "x").unwrap();
    assert!(warnings.iter().any(|w| w.contains("widget") && w.contains("(×3)")), "{warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("polyhedron")), "{warnings:?}");
    // An image fill whose file is not in the archive is told, not drawn as if it were there.
    let photo = json!([{"type": "shape", "name": "Photo", "style": {"fill": {"type": "pattern", "pattern": {"meta": {"ux": {"uid": "gone"}}}}},
        "shape": {"type": "rect", "width": 10, "height": 10}}]);
    let (_, warnings) = import(&one_board(0.0, 0.0, photo, json!({})), "x").unwrap();
    assert!(warnings.iter().any(|w| w.to_lowercase().contains("image")), "{warnings:?}");
}

#[test]
fn archives_that_are_corrupt_or_too_big_end_in_an_error() {
    assert!(import(&truncated(), "x").is_err());
    // Thousands of times what the file weighs: refused by its ratio, before it is unpacked.
    let bytes = bomb(24);
    assert!(bytes.len() < 256 << 10, "the fixture is small: {}", bytes.len());
    let err = import(&bytes, "x").unwrap_err().to_string();
    assert!(err.contains("expands"), "{err}");
    // JSON nested past what the parser follows, alone and beside a good artboard.
    let err = import(&deeply_nested(400), "x").unwrap_err().to_string();
    assert!(err.contains("recursion"), "{err}");
    let manifest = json!({"children": [{"path": "artwork", "children": [
        {"path": "bad", "name": "Bad", "uxdesign#bounds": {"x": 0, "y": 0, "width": 1, "height": 1}},
        {"path": "good", "name": "Good", "uxdesign#bounds": {"x": 0, "y": 0, "width": 1, "height": 1}}]}]});
    let nested = String::from_utf8(vec![b'['; 5000]).unwrap();
    let mut z = craft_zip::Writer::new();
    z.add("mimetype", b"application/vnd.adobe.sparkler.project+dcxucf", craft_zip::Compression::Stored).unwrap();
    z.add("manifest", manifest.to_string().as_bytes(), craft_zip::Compression::Deflated).unwrap();
    z.add("artwork/bad/graphics/graphicContent.agc", nested.as_bytes(), craft_zip::Compression::Deflated).unwrap();
    z.add("artwork/good/graphics/graphicContent.agc", super::fixtures::board(json!([])).to_string().as_bytes(), craft_zip::Compression::Deflated)
        .unwrap();
    let (doc, warnings) = import(&z.finish().unwrap(), "x").unwrap();
    assert!(doc.nodes().any(|n| n.name == "Good"));
    assert!(warnings.iter().any(|w| w.contains("damaged")), "{warnings:?}");
}

#[test]
fn the_entry_count_and_total_size_are_capped() {
    let tight = |f: fn(&mut Limits)| {
        let mut l = LIMITS;
        f(&mut l);
        l
    };
    let bytes = sample();
    assert!(import_within(&bytes, "x", LIMITS).is_ok());
    let few = import_within(&bytes, "x", tight(|l| l.entries = 3));
    assert!(few.is_err(), "more entries than allowed");
    let small = import_within(&bytes, "x", tight(|l| l.total = 64));
    assert!(small.is_err(), "more bytes than allowed");
    let json = import_within(&bytes, "x", tight(|l| l.json = 16));
    assert!(json.is_err(), "a JSON member over its cap");
}

#[test]
fn a_clip_path_holding_its_own_group_does_not_recurse() {
    let (doc, warnings) = import(&recursive_clip(), "x").unwrap();
    assert!(warnings.iter().any(|w| w.contains("anything but shapes")), "{warnings:?}");
    assert!(doc.nodes().any(|n| n.is_mask), "the clip path's own shape still clips");
    assert!(doc.nodes().count() < 20, "no copies pile up: {}", doc.nodes().count());
}

#[test]
fn ellipses_and_polygons_come_across() {
    let layers = json!([
        {"type": "shape", "name": "Oval", "transform": at(0.0, 0.0), "style": {"fill": solid(0, 0, 255)},
         "shape": {"type": "ellipse", "cx": 20, "cy": 10, "rx": 20, "ry": 10}},
        {"type": "shape", "name": "Triangle", "transform": at(100.0, 0.0), "style": {"fill": solid(0, 255, 0)},
         "shape": {"type": "polygon", "points": [{"x": 0, "y": 30}, {"x": 15, "y": 0}, {"x": 30, "y": 30}]}},
        {"type": "shape", "name": "Pairs", "transform": at(200.0, 0.0), "style": {"fill": solid(0, 255, 0)},
         "shape": {"type": "polygon", "points": [[0, 0], [10, 0], [10, 10]]}},
        {"type": "shape", "name": "Sliver", "shape": {"type": "polygon", "points": [{"x": 0, "y": 0}, {"x": 1, "y": 1}]}}
    ]);
    let (doc, warnings) = import(&one_board(0.0, 0.0, layers, json!({})), "Design").unwrap();
    let oval = named(&doc, "Oval");
    assert!(matches!(oval.kind, NodeKind::Ellipse { .. }));
    assert!(oval.width > oval.height, "{} by {}", oval.width, oval.height);
    for name in ["Triangle", "Pairs"] {
        assert!(matches!(named(&doc, name).kind, NodeKind::Vector { .. }), "{name}");
    }
    assert!(doc.nodes().all(|n| n.name != "Sliver"));
    assert!(warnings.iter().any(|w| w.contains("fewer than three")), "{warnings:?}");
    assert!(!warnings.iter().any(|w| w.contains("not supported")), "{warnings:?}");
}
