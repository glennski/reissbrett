//! Motion clips in `.figcraft` files, and what the other formats say about leaving them out.

use std::sync::Arc;

use reissbrett_doc::color::Color;
use reissbrett_doc::geom::Easing;
use reissbrett_doc::{Document, Keyframe, MotionClip, MotionProp, MotionTrack, MotionValue, NodeKind};

use super::*;

fn animated() -> (Document, reissbrett_doc::NodeId) {
    let mut d = Document::new("motion");
    let page = d.first_page().unwrap();
    let card = d.create(page, NodeKind::Frame, "Card", 0.0, 0.0, 100.0, 100.0).unwrap();
    let mut clip = MotionClip::new(3, "Enter", 800);
    clip.looping = true;
    let mut x = MotionTrack::new(card, MotionProp::X);
    x.keyframes.push(Keyframe { time: 0, value: MotionValue::Number(-40.0), easing: Easing::EaseOut });
    x.keyframes.push(Keyframe { time: 800, value: MotionValue::Number(0.0), easing: Easing::Linear });
    let mut fill = MotionTrack::new(card, MotionProp::Fill);
    fill.keyframes.push(Keyframe {
        time: 0,
        value: MotionValue::Color(Color::from_hex("FF0000").unwrap()),
        easing: Easing::Step { steps: 3, jump_start: true },
    });
    fill.keyframes.push(Keyframe { time: 800, value: MotionValue::Color(Color::from_hex("0000FF").unwrap()), easing: Easing::Linear });
    clip.tracks = vec![x, fill];
    d.motion = vec![clip];
    (d, card)
}

#[test]
fn clips_survive_save_and_reopen_and_nothing_drifts() {
    let (d, _) = animated();
    let (back, issues) = load_bytes(&save_bytes(&d, None).unwrap()).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(back.motion, d.motion);
    let (twice, _) = load_bytes(&save_bytes(&back, None).unwrap()).unwrap();
    assert_eq!(twice.motion, d.motion);
}

#[test]
fn a_file_without_motion_writes_no_motion_key_and_opens_with_none() {
    let d = Document::new("plain");
    let text = serde_json::to_string(&to_json(&d).unwrap()).unwrap();
    assert!(!text.contains("\"motion\""), "older readers see no new key: {text}");
    let (back, _) = from_json(&text).unwrap();
    assert!(back.motion.is_empty());
}

#[test]
fn the_motion_block_carries_its_own_version() {
    let (d, _) = animated();
    let v = to_json(&d).unwrap();
    assert_eq!(v["motion"]["version"], reissbrett_doc::MOTION_VERSION);
    assert_eq!(v["motion"]["clips"][0]["id"], 3);
}

#[test]
fn fig_and_penpot_exports_say_the_animation_is_left_out() {
    let (d, _) = animated();
    let (_, fig) = fig::export(&d, None).unwrap();
    assert!(fig.iter().any(|w| w.contains("motion clip")), "{fig:?}");
    let (_, penpot) = penpot::export(&d).unwrap();
    assert!(penpot.iter().any(|w| w.contains("motion clip")), "{penpot:?}");
    let (_, none) = fig::export(&Document::new("plain"), None).unwrap();
    assert!(none.iter().all(|w| !w.contains("motion")));
}

#[test]
fn motion_in_versions_and_branches_is_dropped_by_the_compatibility_copy() {
    let (d, _) = animated();
    let version = Version::new("v1", "first", "", 1, Arc::new(d.clone()));
    let bytes = save_bytes_with_history(&d, None, std::slice::from_ref(&version), &[]).unwrap();
    let loaded = load_bytes_with_versions(&bytes).unwrap();
    assert_eq!(loaded.versions[0].document().unwrap().motion, d.motion);
    let stripped = loaded.versions[0].without_motion().unwrap();
    assert!(stripped.document().unwrap().motion.is_empty());
    assert_eq!(loaded.versions[0].document().unwrap().motion.len(), 1, "the original is untouched");
}
