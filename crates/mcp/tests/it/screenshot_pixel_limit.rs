//! `screenshot` with `ids` must honour `maxSize` for the rendered paint area (shadows, overflow).
use crate::common;
use common::{Client, png_dims};
use serde_json::{Value, json};

fn dimensions(client: &mut Client, args: Value) -> (u32, u32) {
    let result = client.call("screenshot", args);
    assert_eq!(result["isError"], false, "{result}");
    let size = png_dims(result["content"][0]["data"].as_str().unwrap());
    let meta: Value = serde_json::from_str(result["content"][1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(meta["width"], size.0, "{meta}");
    assert_eq!(meta["height"], size.1, "{meta}");
    size
}

#[test]
fn layer_screenshots_fit_the_requested_size() {
    let mut shadow_client = Client::new();
    let shadow = shadow_client.create(json!({
        "type": "rectangle", "x": 0, "y": 0,
        "width": 100, "height": 100,
        "props": {"effects": [{
            "type": "dropShadow", "color": "#00000080",
            "offset": [0, 40], "radius": 60
        }]}
    }));
    let shadow_size = dimensions(&mut shadow_client, json!({"ids": [shadow], "maxSize": 100}));

    let mut frame_client = Client::new();
    let frame = frame_client.create(json!({
        "type": "frame", "x": 0, "y": 0,
        "width": 100, "height": 100, "props": {"clip": false}
    }));
    frame_client.create(json!({
        "type": "rectangle", "parent": frame,
        "x": 900, "y": 900, "width": 100, "height": 100
    }));
    let frame_size = dimensions(&mut frame_client, json!({"ids": [frame], "maxSize": 100}));

    assert!(shadow_size.0 <= 100 && shadow_size.1 <= 100, "shadow screenshot exceeds maxSize: {shadow_size:?}");
    assert!(shadow_size.0 >= 90 && shadow_size.1 >= 90, "shadow screenshot shrank too far: {shadow_size:?}");
    assert!(frame_size.0 <= 100 && frame_size.1 <= 100, "frame screenshot exceeds maxSize: {frame_size:?}");
    assert!(frame_size.0 >= 90 && frame_size.1 >= 90, "frame screenshot shrank too far: {frame_size:?}");
}

#[test]
fn plain_layer_screenshot_sizes_are_unchanged() {
    let mut client = Client::new();
    let rect = client.create(json!({"type": "rectangle", "x": 0, "y": 0, "width": 100, "height": 100}));
    assert_eq!(dimensions(&mut client, json!({"ids": [rect], "maxSize": 100})), (100, 100));
    assert_eq!(dimensions(&mut client, json!({"ids": [rect], "scale": 2})), (200, 200));
}

fn meta(block: &Value) -> Value {
    serde_json::from_str(block["text"].as_str().unwrap()).unwrap()
}

/// Two frames far apart, and the `screenshot` calls for them.
#[test]
fn distant_frames_come_back_one_picture_each_or_as_one_with_its_bounds_said() {
    let mut client = Client::new();
    let a = client.create(json!({"type": "frame", "name": "Sign in", "x": 0, "y": 0, "width": 400, "height": 800}));
    let b = client.create(json!({"type": "frame", "name": "Home", "x": 6000, "y": 0, "width": 400, "height": 800,
        "props": {"effects": [{"type": "dropShadow", "color": "#00000080", "offset": [0, 40], "radius": 60}]}}));

    let one = client.call("screenshot", json!({"ids": [a, b]}));
    assert_eq!(one["content"].as_array().unwrap().len(), 2);
    let info = meta(&one["content"][1]);
    assert!(info["scale"].as_f64().unwrap() < 0.3, "{info}");
    assert_eq!(info["bounds"]["width"], 6400.0, "{info}");
    assert!(info["note"].as_str().unwrap().contains("separate"), "{info}");

    let two = client.call("screenshot", json!({"ids": [a, b, a], "separate": true, "maxSize": 800}));
    assert_eq!(two["isError"], false, "{two}");
    let content = two["content"].as_array().unwrap();
    assert_eq!(content.len(), 5, "two pictures, each with its text, and the repeated id");
    for (i, (id, name)) in [(&a, "Sign in"), (&b, "Home")].into_iter().enumerate() {
        let info = meta(&content[2 * i + 1]);
        assert_eq!((&info["id"], info["name"].as_str()), (id, Some(name)));
        let size = png_dims(content[2 * i]["data"].as_str().unwrap());
        assert_eq!((info["width"].as_u64(), info["height"].as_u64()), (Some(u64::from(size.0)), Some(u64::from(size.1))));
        assert!(size.0 <= 800 && size.1 <= 800 && size.1 > 700, "{size:?}");
    }
    assert_eq!(meta(&content[1])["scale"], 1.0, "each has its own scale");
    assert!(meta(&content[3])["scale"].as_f64().unwrap() < 1.0, "the shadow counts");
    assert_eq!(meta(&content[4])["repeatedIdsPicturedOnce"], json!([a]));

    let single = client.call("screenshot", json!({"ids": [a], "separate": true}));
    assert_eq!(single["content"].as_array().unwrap().len(), 2);
    assert!(meta(&client.call("screenshot", json!({"ids": [a]}))["content"][1]).get("note").is_none());

    // Nothing is left out unsaid: a missing layer or too many of them refuse the whole call.
    for (args, says) in [
        (json!({"ids": [a, 999_999], "separate": true}), "999999"),
        (json!({"ids": [a, 999_999]}), "999999"),
        (json!({"separate": true}), "needs `ids`"),
        (json!({"ids": [a], "separate": true, "path": "x.png"}), "path"),
    ] {
        let r = client.call("screenshot", args);
        assert_eq!(r["isError"], true, "{r}");
        assert!(r["content"][0]["text"].as_str().unwrap().contains(says), "{r}");
    }
    let many: Vec<Value> = (0..9).map(|i| client.create(json!({"type": "rectangle", "x": i * 20, "y": 900, "width": 10, "height": 10}))).collect();
    let r = client.call("screenshot", json!({"ids": many, "separate": true}));
    assert!(r["content"][0]["text"].as_str().unwrap().contains("at most 8"), "{r}");
}
