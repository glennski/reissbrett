//! The cover of a file of the account: the picture of its first page that cards show. How it is
//! drawn (which page, what it holds, how large) and how it is asked for and sent, against a scripted
//! link that holds each background request until the test answers it.

use std::sync::{Arc, Mutex};

use base64::Engine as _;
use reissbrett_format::thumbnail::decode_thumbnail;
use serde_json::{Value, json};

use crate::live::{
    COVER_PX, CoverAnswer, CoverRender, Event, FilesReply, FilesReq, MAX_COVER_BYTES, NetReply, NetRequest, cover_area, cover_png_size, render_cover,
};
use crate::live_tests::{Script, push, session};
use crate::{EngineError, Session};
use reissbrett_doc::NodeId;

fn rect(s: &mut Session, x: f64, y: f64, w: f64, h: f64) -> u64 {
    s.execute("shape.rectangle", &json!({"x": x, "y": y, "width": w, "height": h})).unwrap()["id"].as_u64().unwrap()
}

fn cover_of(s: &Session) -> CoverRender {
    render_cover(s.doc().unwrap())
}

fn png(r: CoverRender) -> Vec<u8> {
    match r {
        CoverRender::Png(p) => p,
        other => panic!("expected a picture: {other:?}"),
    }
}

#[test]
fn a_page_with_content_has_a_cover_within_the_limits_that_keeps_its_proportions() {
    let mut s = Session::new();
    rect(&mut s, 50.0, 50.0, 250.0, 100.0);
    let bytes = png(cover_of(&s));
    let (w, h) = cover_png_size(&bytes).expect("a PNG a cover may be");
    assert!(w > h * 2, "a wide page stays wide: {w}x{h}");
    assert!(f64::from(w.max(h)) <= COVER_PX + 1.0 && bytes.len() <= MAX_COVER_BYTES);
}

#[test]
fn a_very_tall_page_shows_its_top_instead_of_a_sliver() {
    let mut s = Session::new();
    rect(&mut s, 0.0, 0.0, 100.0, 5000.0);
    let (w, h) = cover_png_size(&png(cover_of(&s))).unwrap();
    assert!(h <= w * 4, "{w}x{h}: not thinner than a few pages' width");
}

#[test]
fn the_area_a_cover_shows_never_gets_more_stretched_than_the_limit() {
    for (w, h) in [(100.0, 100.0), (100.0, 10_000.0), (10_000.0, 100.0), (0.0, 0.0), (1e9, 1.0)] {
        let area = cover_area(reissbrett_geom::Rect::new(10.0, 20.0, 10.0 + w, 20.0 + h)).unwrap();
        let ratio = area.width() / area.height();
        assert!((1.0 / 3.01..=3.01).contains(&ratio), "{w}x{h}: {ratio}");
        assert!(area.width() <= w.max(1.0) + 1e-9 && area.height() <= h.max(1.0) + 1e-9, "never more than there is");
        assert_eq!((area.x0, area.y0), (10.0, 20.0), "it starts where the content does");
    }
    assert_eq!(cover_area(reissbrett_geom::Rect::new(0.0, 0.0, f64::NAN, 10.0)), None);
}

/// The first page in the stored order is the cover, whatever page is open: an empty first page
/// gives no cover (the second one isn't looked at), and moving a page to the front changes it.
#[test]
fn the_first_page_in_the_stored_order_is_the_cover_whatever_page_is_open() {
    let mut s = Session::new();
    let first = s.page().unwrap();
    let second = NodeId(s.execute("page.add", &json!({})).unwrap()["id"].as_u64().unwrap());
    rect(&mut s, 0.0, 0.0, 120.0, 80.0);
    assert_eq!(s.page().unwrap(), second, "the new page is the open one, and the one with the layer");
    assert_eq!(cover_of(&s), CoverRender::Empty, "the first page is empty, and that is what the cover says");
    s.execute("page.move", &json!({"id": second, "index": 0})).unwrap();
    let with_content = png(cover_of(&s));
    // Open the other page: the cover is the same.
    s.execute("page.select", &json!({"id": first})).unwrap();
    assert_eq!(png(cover_of(&s)), with_content);
}

#[test]
fn a_page_whose_layers_are_all_hidden_has_no_cover() {
    let mut s = Session::new();
    let id = rect(&mut s, 0.0, 0.0, 50.0, 50.0);
    assert!(matches!(cover_of(&s), CoverRender::Png(_)));
    s.execute("object.toggleVisible", &json!({"ids": [id], "visible": false})).unwrap();
    assert_eq!(cover_of(&s), CoverRender::Empty);
}

/// The canvas's dot grid belongs to the view: between two shapes far apart the cover is one flat
/// colour, the page's.
#[test]
fn a_cover_has_no_dot_grid() {
    let mut s = Session::new();
    rect(&mut s, 0.0, 0.0, 20.0, 100.0);
    rect(&mut s, 100.0, 0.0, 20.0, 100.0);
    let bytes = png(cover_of(&s));
    let pic = decode_thumbnail(&bytes, 1024).expect("a picture");
    let (w, h) = (pic.width as usize, pic.height as usize);
    let at = |x: usize, y: usize| pic.rgba[(y * w + x) * 4..(y * w + x) * 4 + 4].to_vec();
    // A row through the middle of the gap between the shapes (the shapes are as tall as the picture).
    let (from, to) = (w / 4, w * 3 / 4);
    let flat = at(from, h / 2);
    assert!((from..to).all(|x| at(x, h / 2) == flat), "the page is flat between the shapes");
}

// --- asking the server ----------------------------------------------------------------------------

fn signed_in() -> (Session, Arc<Mutex<Script>>) {
    let (mut s, script) = session();
    script.lock().unwrap().background = true;
    s.sign_in_account("wss://reissbrett.test/", "Ada", "ada@example.com");
    (s, script)
}

/// Answer what the link holds with `server`'s say, and let the session take it in.
fn answer(s: &mut Session, script: &Arc<Mutex<Script>>, server: impl Fn(&FilesReq) -> Result<FilesReply, String>) -> usize {
    let out = std::mem::take(&mut script.lock().unwrap().net);
    for (job, req) in &out {
        let NetRequest::AccountFiles(req) = req else { panic!("not about the account: {req:?}") };
        push(script, vec![Event::Net { job: *job, reply: Box::new(NetReply::AccountFiles(server(req))) }]);
    }
    s.live_poll();
    out.len()
}

fn a_cover() -> Vec<u8> {
    let mut s = Session::new();
    rect(&mut s, 0.0, 0.0, 100.0, 60.0);
    png(cover_of(&s))
}

fn run(s: &mut Session, script: &Arc<Mutex<Script>>, cmd: &str, params: Value, server: impl Fn(&FilesReq) -> Result<FilesReply, String>) -> Value {
    assert_eq!(s.start_background(cmd, params).unwrap(), None, "the request is out, nothing waits");
    assert_eq!(answer(s, script, server), 1, "one request was sent");
    s.take_background_done().expect("the command finished").1.unwrap()
}

#[test]
fn a_cover_is_asked_for_in_the_background_and_only_sent_on_when_wanted() {
    let (mut s, script) = signed_in();
    let picture = a_cover();
    let have = picture.clone();
    let server = move |req: &FilesReq| match req {
        FilesReq::Cover { id, since } if id == "f1" => Ok(FilesReply::Cover(match since {
            Some(7) => CoverAnswer::Unchanged { version: 7 },
            _ => CoverAnswer::Picture { version: 7, png: have.clone() },
        })),
        FilesReq::Cover { .. } => Ok(FilesReply::Cover(CoverAnswer::None)),
        other => Err(format!("unexpected {other:?}")),
    };
    let r = run(&mut s, &script, "account.files.cover", json!({"id": "f1"}), &server);
    assert_eq!((r["state"].as_str(), r["version"].as_u64()), (Some("ready"), Some(7)), "{r}");
    assert!(r.get("png").is_none(), "the picture comes only when asked for");
    assert!(r["width"].as_u64().unwrap() > 0 && r["bytes"].as_u64() == Some(picture.len() as u64));
    let r = run(&mut s, &script, "account.files.cover", json!({"id": "f1", "png": true}), &server);
    let sent = base64::engine::general_purpose::STANDARD.decode(r["png"].as_str().unwrap()).unwrap();
    assert_eq!(sent, picture);
    let r = run(&mut s, &script, "account.files.cover", json!({"id": "f1", "since": 7}), &server);
    assert_eq!(r["state"], "unchanged");
    let r = run(&mut s, &script, "account.files.cover", json!({"id": "f2"}), &server);
    assert_eq!(r["state"], "none");
}

/// A cover that can't be had answers with a state, not an error, and leaves the list's own state
/// alone: nothing about the account's files turns into a problem.
#[test]
fn a_cover_that_cannot_be_had_never_fails_the_command_or_the_list() {
    let (mut s, script) = signed_in();
    let refused = |_: &FilesReq| Err("couldn't reach reissbrett.test: connection refused".to_string());
    let r = run(&mut s, &script, "account.files.cover", json!({"id": "f1"}), refused);
    assert_eq!(r["state"], "failed", "{r}");
    assert!(r["why"].as_str().unwrap().contains("couldn't reach"));
    let r = run(
        &mut s,
        &script,
        "account.files.setCover",
        json!({"id": "f1", "png": base64::engine::general_purpose::STANDARD.encode(a_cover())}),
        refused,
    );
    assert_eq!(r["state"], "failed", "{r}");
    let a = s.account().unwrap();
    assert!(a.problem.is_none() && !a.offline, "the list says nothing of it: {a:?}");
    // A server that sends something that isn't a PNG isn't believed.
    let junk = |_: &FilesReq| Ok(FilesReply::Cover(CoverAnswer::Picture { version: 1, png: b"<html>".to_vec() }));
    let r = run(&mut s, &script, "account.files.cover", json!({"id": "f1"}), junk);
    assert_eq!(r["state"], "failed", "{r}");
}

#[test]
fn a_cover_is_sent_as_the_png_given_or_removed_with_an_empty_one() {
    let (mut s, script) = signed_in();
    let picture = a_cover();
    let kept = Arc::new(Mutex::new(Vec::new()));
    let log = kept.clone();
    let server = move |req: &FilesReq| match req {
        FilesReq::SetCover { id, png } => {
            log.lock().unwrap().push((id.clone(), png.len()));
            Ok(FilesReply::CoverSet { version: 3 })
        }
        other => Err(format!("unexpected {other:?}")),
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(&picture);
    let r = run(&mut s, &script, "account.files.setCover", json!({"id": "f1", "png": b64}), &server);
    assert_eq!((r["state"].as_str(), r["version"].as_u64()), (Some("set"), Some(3)), "{r}");
    let r = run(&mut s, &script, "account.files.setCover", json!({"id": "f1", "png": ""}), &server);
    assert_eq!(r["state"], "cleared");
    assert_eq!(*kept.lock().unwrap(), [("f1".to_string(), picture.len()), ("f1".to_string(), 0)]);
}

#[test]
fn a_picture_that_is_not_a_cover_is_refused_before_anything_is_sent() {
    let (mut s, script) = signed_in();
    for bad in [json!("not base64!"), json!(base64::engine::general_purpose::STANDARD.encode(b"GIF89a....")), json!(5)] {
        let e = s.execute("account.files.setCover", &json!({"id": "f1", "png": bad})).unwrap_err();
        assert!(matches!(e, EngineError::BadParams { .. }), "{e}");
    }
    // A picture over the size cap.
    let mut big = a_cover();
    big.resize(MAX_COVER_BYTES + 1, 0);
    let e = s.execute("account.files.setCover", &json!({"id": "f1", "png": base64::engine::general_purpose::STANDARD.encode(big)})).unwrap_err();
    assert!(matches!(e, EngineError::BadParams { .. }), "{e}");
    assert!(script.lock().unwrap().net.is_empty(), "nothing went to the server");
}

/// The two clients (native, browser) read the server's JSON the same way, and what one sends the
/// other's server reads back as the same picture.
#[test]
fn the_wire_form_of_a_cover_round_trips_and_an_odd_answer_is_no_cover() {
    use crate::live::{cover_answer_from_json, cover_request_body, cover_version_from_json};
    let picture = a_cover();
    let sent = cover_request_body(&picture);
    let back = cover_answer_from_json(&json!({"version": 4, "png": sent["png"]})).unwrap();
    assert_eq!(back, CoverAnswer::Picture { version: 4, png: picture });
    assert_eq!(cover_answer_from_json(&json!({"version": 4, "unchanged": true})).unwrap(), CoverAnswer::Unchanged { version: 4 });
    for none in [json!({"version": 0}), json!({"version": 0, "png": null}), json!({"png": ""}), json!([])] {
        assert_eq!(cover_answer_from_json(&none).unwrap(), CoverAnswer::None, "{none}");
    }
    assert!(cover_answer_from_json(&json!({"version": 1, "png": "***"})).is_err());
    assert_eq!(cover_version_from_json(&json!({"version": 9})).unwrap(), 9);
    assert!(cover_version_from_json(&json!({})).is_err());
}

#[test]
fn without_an_account_there_is_no_cover_to_ask_about() {
    let (mut s, _) = session();
    for (cmd, p) in [("account.files.cover", json!({"id": "f1"})), ("account.files.setCover", json!({"id": "f1", "png": ""}))] {
        let e = s.execute(cmd, &p).unwrap_err();
        assert!(matches!(e, EngineError::BadParams { .. }) && e.to_string().contains("isn't signed in"), "{cmd}: {e}");
    }
}
