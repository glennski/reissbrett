//! Motion clips: sampling, keyframe editing, orphaned tracks and the file block.

use reissbrett_color::Color;
use reissbrett_geom::Easing;

use crate::*;

fn num(v: f64) -> MotionValue {
    MotionValue::Number(v)
}

fn track(keys: &[(u32, f64, Easing)]) -> MotionTrack {
    let mut t = MotionTrack::new(NodeId(1), MotionProp::X);
    for (time, v, e) in keys {
        t.set_key(*time, num(*v), Some(*e));
    }
    t
}

fn at(t: &MotionTrack, ms: f64) -> f64 {
    t.sample(ms).and_then(|v| v.number()).unwrap_or(f64::NAN)
}

#[test]
fn a_track_holds_its_first_value_before_and_its_last_after() {
    let t = track(&[(100, 10.0, Easing::Linear), (300, 50.0, Easing::Linear)]);
    assert_eq!(at(&t, -5.0), 10.0);
    assert_eq!(at(&t, 0.0), 10.0);
    assert_eq!(at(&t, 100.0), 10.0);
    assert_eq!(at(&t, 300.0), 50.0);
    assert_eq!(at(&t, 99_999.0), 50.0);
    assert!(MotionTrack::new(NodeId(1), MotionProp::X).sample(5.0).is_none(), "no keyframes, no value");
}

#[test]
fn between_keyframes_the_value_is_between_and_follows_the_easing_of_the_segment() {
    let t = track(&[(0, 0.0, Easing::Linear), (100, 100.0, Easing::EaseIn), (200, 0.0, Easing::Linear)]);
    // Linear segment: the middle is the middle.
    assert!((at(&t, 50.0) - 50.0).abs() < 1e-9);
    // The ease-in of the second segment (100 to 200) lags a linear one.
    let lagging = at(&t, 150.0);
    assert!(lagging > 50.0, "ease-in from 100 down to 0 is still high at the middle: {lagging}");
    // A segment is only shaped by the keyframe it starts at.
    let steady = track(&[(0, 0.0, Easing::Linear), (100, 100.0, Easing::EaseIn)]);
    assert!((at(&steady, 50.0) - 50.0).abs() < 1e-9);
    // Ends of a segment are exact whatever the easing.
    let e = track(&[(0, 3.0, Easing::CubicBezier { x1: 0.2, y1: 1.6, x2: 0.4, y2: -0.5 }), (80, 9.0, Easing::Linear)]);
    assert_eq!((at(&e, 0.0), at(&e, 80.0)), (3.0, 9.0));
}

#[test]
fn colours_mix_between_keyframes_and_a_value_of_the_wrong_kind_is_held() {
    let red = Color::from_hex("FF0000").unwrap();
    let blue = Color::from_hex("0000FF").unwrap();
    let mut t = MotionTrack::new(NodeId(1), MotionProp::Fill);
    t.set_key(0, MotionValue::Color(red), None);
    t.set_key(100, MotionValue::Color(blue), None);
    let mid = t.sample(50.0).and_then(|v| v.color()).unwrap();
    assert!(mid != red && mid != blue);
    assert_eq!(t.sample(0.0).and_then(|v| v.color()), Some(red));
    let mixed = MotionValue::Number(1.0).mix(&MotionValue::Color(red), 0.5);
    assert_eq!(mixed, MotionValue::Number(1.0));
    assert!(MotionValue::Color(red).fits(MotionProp::Fill) && !MotionValue::Color(red).fits(MotionProp::X));
    assert!(num(1.0).fits(MotionProp::X) && !num(1.0).fits(MotionProp::Fill) && !num(f64::NAN).fits(MotionProp::X));
}

#[test]
fn keyframes_stay_in_time_order_with_one_per_time() {
    let mut t = MotionTrack::new(NodeId(1), MotionProp::Opacity);
    for time in [300, 100, 200, 100] {
        t.set_key(time, num(f64::from(time) / 1000.0), None);
    }
    let times: Vec<u32> = t.keyframes.iter().map(|k| k.time).collect();
    assert_eq!(times, [100, 200, 300]);
    // Setting the same keyframe again changes nothing; a new value keeps the easing.
    assert!(!t.set_key(200, num(0.2), None));
    t.set_key(200, num(0.5), Some(Easing::EaseOut));
    assert!(t.set_key(200, num(0.6), None));
    assert_eq!(t.key_at(200).map(|k| k.easing), Some(Easing::EaseOut));
    // Moving onto an occupied time replaces that keyframe; moving keeps the order.
    assert!(t.move_key(100, 300));
    assert_eq!(t.keyframes.iter().map(|k| k.time).collect::<Vec<_>>(), [200, 300]);
    assert!(t.move_key(300, 50));
    assert_eq!(t.keyframes.iter().map(|k| k.time).collect::<Vec<_>>(), [50, 200]);
    assert!(!t.move_key(7, 8) && !t.move_key(50, 50));
    assert!(t.remove_key(50) && !t.remove_key(50));
}

#[test]
fn a_clip_evaluates_all_tracks_and_wraps_only_when_it_loops() {
    let mut clip = MotionClip::new(1, "Intro", 1000);
    let mut x = MotionTrack::new(NodeId(1), MotionProp::X);
    x.set_key(0, num(0.0), None);
    x.set_key(1000, num(100.0), None);
    clip.tracks.push(x);
    clip.tracks.push(MotionTrack::new(NodeId(2), MotionProp::Y));
    let at_t = |c: &MotionClip, t: f64| c.evaluate(t).first().and_then(|s| s.value.number()).unwrap_or(f64::NAN);
    assert_eq!(clip.evaluate(500.0).len(), 1, "a track without keyframes gives no value");
    assert_eq!(at_t(&clip, 0.0), 0.0);
    assert_eq!(at_t(&clip, 1000.0), 100.0);
    assert_eq!(at_t(&clip, 2500.0), 100.0, "held at the end");
    assert_eq!(at_t(&clip, -50.0), 0.0);
    clip.looping = true;
    let wrapped = at_t(&clip, 1250.0);
    assert!((wrapped - at_t(&clip, 250.0)).abs() < 1e-9);
    assert!(at_t(&clip, -250.0) > at_t(&clip, 0.0), "before the start wraps from the end");
    assert_eq!(clip.local_time(f64::NAN), 0.0);
}

#[test]
fn property_names_read_back_and_clamp_to_what_the_property_allows() {
    for p in MotionProp::ALL {
        assert_eq!(MotionProp::from_path(p.path()), Some(p));
    }
    assert_eq!(MotionProp::from_path(" W "), Some(MotionProp::Width));
    assert_eq!(MotionProp::from_path("strokeWeight"), None);
    assert_eq!(MotionProp::Opacity.clamp(1.7), 1.0);
    assert!(MotionProp::Width.clamp(-4.0) >= 0.0);
    assert_eq!(MotionProp::X.clamp(-4.0), -4.0);
    assert!(MotionProp::FontSize.clamp(f64::NAN) >= 1.0);
}

fn doc_with_layers() -> (Document, NodeId, NodeId, NodeId) {
    let mut d = Document::new("motion");
    let page = d.first_page().unwrap();
    let frame = d.create(page, NodeKind::Frame, "Card", 0.0, 0.0, 100.0, 100.0).unwrap();
    let rect = d.create(page, NodeKind::Rectangle, "Box", 10.0, 10.0, 20.0, 20.0).unwrap();
    (d, page, frame, rect)
}

#[test]
fn a_track_of_a_deleted_layer_is_orphaned_not_lost_and_a_property_that_does_not_apply_is_reported() {
    let (mut d, page, frame, rect) = doc_with_layers();
    let mut clip = MotionClip::new(1, "Clip", 1000);
    for (node, prop) in [(frame, MotionProp::X), (rect, MotionProp::FontSize), (rect, MotionProp::Fill)] {
        let mut t = MotionTrack::new(node, prop);
        t.set_key(0, if prop.is_color() { MotionValue::Color(Color::WHITE) } else { num(1.0) }, None);
        clip.tracks.push(t);
    }
    clip.tracks.push(MotionTrack { node: rect, property: "wobble".into(), keyframes: Vec::new() });
    clip.tracks.push(MotionTrack::new(page, MotionProp::X));
    d.motion.push(clip);
    let state = |d: &Document, i: usize| d.motion_track_state(&d.motion[0].tracks[i]);
    assert_eq!(state(&d, 0), MotionTrackState::Live);
    assert_eq!(state(&d, 1), MotionTrackState::Inapplicable, "a font size on a rectangle");
    assert_eq!(state(&d, 3), MotionTrackState::Unsupported);
    assert_eq!(state(&d, 4), MotionTrackState::Orphaned, "a page is not animated");
    d.remove(frame).unwrap();
    assert_eq!(state(&d, 0), MotionTrackState::Orphaned);
    assert_eq!(d.motion[0].tracks.len(), 5, "the track is kept so that undoing the delete brings it back");
    assert_eq!(d.motion_orphans(), 2);
    assert_eq!(d.prune_motion_orphans(), 2);
    assert_eq!(d.motion[0].tracks.len(), 3);
    assert_eq!(d.motion_orphans(), 0);
}

#[test]
fn the_motion_block_is_versioned_and_absent_when_there_is_none() {
    let (mut d, _, frame, _) = doc_with_layers();
    assert!(serde_json::to_value(&d).unwrap().get("motion").is_none(), "an older reader sees no new key");
    let mut clip = MotionClip::new(4, "Open", 600);
    clip.looping = true;
    let mut t = MotionTrack::new(frame, MotionProp::Rotation);
    t.set_key(0, num(0.0), None);
    t.set_key(600, num(90.0), Some(Easing::CubicBezier { x1: 0.1, y1: 0.2, x2: 0.3, y2: 0.4 }));
    clip.tracks.push(t);
    d.motion.push(clip);
    let v = serde_json::to_value(&d).unwrap();
    assert_eq!(v["motion"]["version"], MOTION_VERSION);
    assert_eq!(v["motion"]["clips"][0]["loop"], true);
    let back: Document = serde_json::from_value(v).unwrap();
    assert_eq!(back.motion, d.motion);
}

#[test]
fn a_motion_block_from_a_newer_build_opens_with_what_is_understood() {
    let (d, _, frame, _) = doc_with_layers();
    let mut v = serde_json::to_value(&d).unwrap();
    v["motion"] = serde_json::json!({"version": 9, "clips": [
        {"id": 1, "name": "Kept", "duration": 500, "tracks": [
            {"node": frame, "property": "x", "keyframes": [{"time": 0, "value": 1.0}, {"time": 500, "value": 9.0, "easing": {"kind": "easeOut"}}]},
            {"node": frame, "property": "strokeWeight", "keyframes": [{"time": 0, "value": 2.0}]},
            {"node": "broken"},
        ], "future": true},
        {"id": "nope"},
        3,
    ]});
    let back: Document = serde_json::from_value(v).unwrap();
    assert_eq!(back.motion.len(), 1, "a clip that cannot be read is skipped");
    let tracks = &back.motion[0].tracks;
    assert_eq!(tracks.len(), 2, "an unreadable track is skipped, a property of a newer build is kept");
    assert_eq!(tracks[1].property, "strokeWeight");
    assert_eq!(back.motion_track_state(&tracks[1]), MotionTrackState::Unsupported);
    assert_eq!(tracks[0].keyframes[1].easing, Easing::EaseOut);
    assert_eq!(serde_json::to_value(&back).unwrap()["motion"]["clips"][0]["tracks"][1]["property"], "strokeWeight", "saving keeps it");
    // A bare list, as a hand-made file might have it.
    let mut v = serde_json::to_value(&d).unwrap();
    v["motion"] = serde_json::json!([{"id": 2, "name": "Bare", "duration": 100}]);
    let back: Document = serde_json::from_value(v).unwrap();
    assert_eq!(back.motion[0].name, "Bare");
}

#[test]
fn hostile_motion_is_repaired_not_trusted() {
    let (mut d, _, frame, _) = doc_with_layers();
    let key = |time: u32| Keyframe { time, value: num(1.0), easing: Easing::CubicBezier { x1: 9.0, y1: 0.0, x2: -9.0, y2: 0.0 } };
    let mut clip = MotionClip::new(1, "x".repeat(MAX_MOTION_NAME + 5), 10);
    clip.duration = 0;
    clip.tracks.push(MotionTrack { node: frame, property: "x".into(), keyframes: vec![key(50), key(10), key(10), key(30)] });
    clip.tracks.push(MotionTrack { node: frame, property: "x".into(), keyframes: vec![key(1)] });
    d.motion = vec![clip.clone(), MotionClip { name: "same id".into(), ..clip }];
    assert!(!d.validate().is_empty());
    d.repair();
    assert_eq!(d.motion.len(), 1);
    let c = &d.motion[0];
    assert!(c.duration >= 1 && c.name.chars().count() <= MAX_MOTION_NAME);
    assert_eq!(c.tracks.len(), 1, "a track of the same layer and property is dropped");
    assert_eq!(c.tracks[0].keyframes.iter().map(|k| k.time).collect::<Vec<_>>(), [10, 30, 50]);
    assert!(c.tracks[0].keyframes.iter().all(|k| k.easing.is_valid()));
    assert!(d.validate().iter().all(|i| !i.contains("motion")), "{:?}", d.validate());
}

#[test]
fn a_document_without_motion_reports_no_loss_and_one_with_it_says_so() {
    let (mut d, _, _, _) = doc_with_layers();
    assert!(d.motion_loss_note().is_none());
    d.motion.push(MotionClip::new(1, "A", 100));
    let one = d.motion_loss_note().unwrap();
    d.motion.push(MotionClip::new(2, "B", 100));
    let two = d.motion_loss_note().unwrap();
    assert!(one.contains("1 motion clip") && two.contains("2 motion clips"));
    assert!(d.without_motion().motion.is_empty() && d.motion.len() == 2);
}
