//! Covers of an account's files over the JSON API (`GET` and `POST /api/v1/files/{id}/cover`): only
//! the owner reads or sets one, what is kept is a bounded PNG that decodes, and it goes with its file.

use base64::Engine as _;
use reissbrett_engine::live::{CoverRender, MAX_COVER_BYTES, render_cover};
use serde_json::json;

use crate::account_files_tests::{Auth, Fixture, api};

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A real cover: the first page of a file with a rectangle on it.
fn picture() -> Vec<u8> {
    let mut s = reissbrett_engine::Session::new();
    s.execute("shape.rectangle", &json!({"x": 0, "y": 0, "width": 120, "height": 80})).unwrap();
    match render_cover(s.doc().unwrap()) {
        CoverRender::Png(p) => p,
        other => panic!("no picture: {other:?}"),
    }
}

/// The covers the server keeps on disk.
fn kept(fx: &Fixture) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(&fx.cfg.data)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("cover."))
        .collect();
    names.sort();
    names
}

fn set(fx: &Fixture, auth: &Auth, file: &str, png: &str) -> (u16, serde_json::Value) {
    let r = api(fx.addr(), "POST", &format!("/files/{file}/cover"), auth, Some(json!({"png": png})));
    (r.status, r.json())
}

fn get(fx: &Fixture, auth: &Auth, path: &str) -> (u16, serde_json::Value) {
    let r = api(fx.addr(), "GET", path, auth, None);
    (r.status, r.json())
}

#[test]
fn the_owner_keeps_a_cover_and_reads_it_back() {
    let fx = Fixture::new(|_| {});
    let ada = fx.ada();
    let file = fx.file(&ada, "Mood board");
    let path = format!("/files/{file}/cover");
    assert_eq!(get(&fx, &ada, &path).1["version"], 0, "a file starts without a cover");
    let png = picture();
    let (status, kept_as) = set(&fx, &ada, &file, &b64(&png));
    assert_eq!(status, 200, "{kept_as}");
    let version = kept_as["version"].as_u64().unwrap();
    assert!(version > 0);
    let (_, read) = get(&fx, &ada, &path);
    assert_eq!((read["version"].as_u64(), read["png"].as_str().map(str::to_string)), (Some(version), Some(b64(&png))));
    // Asked with the version it has, the answer is that nothing changed, and carries no picture.
    let (_, same) = get(&fx, &ada, &format!("{path}?since={version}"));
    assert_eq!(same, json!({"version": version, "unchanged": true}));
    let (_, other) = get(&fx, &ada, &format!("{path}?since=1"));
    assert!(other["png"].is_string(), "another version gets the picture");
    // An empty picture takes the cover away.
    assert_eq!(set(&fx, &ada, &file, "").0, 200);
    assert_eq!(get(&fx, &ada, &path).1["version"], 0);
    assert!(kept(&fx).is_empty());
}

#[test]
fn nobody_else_reads_or_sets_a_cover_and_a_stranger_cannot_tell_the_file_exists() {
    let fx = Fixture::new(|_| {});
    let (ada, bo) = (fx.ada(), fx.token("bo"));
    let file = fx.file(&ada, "Private");
    assert_eq!(set(&fx, &ada, &file, &b64(&picture())).0, 200);
    let path = format!("/files/{file}/cover");
    let (status, theirs) = get(&fx, &bo, &path);
    assert_eq!((status, theirs["error"].as_str()), (404, Some("not_found")));
    let (status, _) = set(&fx, &bo, &file, &b64(&picture()));
    assert_eq!(status, 404);
    assert_eq!(set(&fx, &bo, &file, "").0, 404, "nor can they remove it");
    let (status, missing) = get(&fx, &bo, "/files/nothing-here/cover");
    assert_eq!((status, missing["error"].as_str()), (404, Some("not_found")), "the same answer as for a file that isn't there");
    assert!(get(&fx, &ada, &path).1["png"].is_string(), "the owner's cover is as it was");
    let r = api(fx.addr(), "GET", &path, &Auth::None, None);
    assert_eq!(r.status, 401);
}

#[test]
fn only_a_bounded_png_that_decodes_is_kept() {
    let fx = Fixture::new(|_| {});
    let ada = fx.ada();
    let file = fx.file(&ada, "Covers");
    let good = picture();
    // Not base64, not a PNG, a PNG header with nothing behind it, and nothing at all.
    let header_only = good[..33].to_vec();
    let mut oversized = good.clone();
    oversized.resize(MAX_COVER_BYTES + 1, 0);
    for (what, png) in [
        ("not base64", "***".to_string()),
        ("not a PNG", b64(b"GIF89a.......")),
        ("a header only", b64(&header_only)),
        ("a byte too many", b64(&oversized)),
    ] {
        let (status, body) = set(&fx, &ada, &file, &png);
        assert_eq!(status, 400, "{what}: {body}");
    }
    // Far over the cap is told before the picture is looked at.
    let mut huge = good;
    huge.resize(MAX_COVER_BYTES * 2, 0);
    assert_eq!(set(&fx, &ada, &file, &b64(&huge)).0, 413);
    let r = api(fx.addr(), "POST", &format!("/files/{file}/cover"), &ada, Some(json!({"other": 1})));
    assert_eq!(r.status, 400);
    assert!(kept(&fx).is_empty(), "nothing of it was kept");
    assert_eq!(get(&fx, &ada, &format!("/files/{file}/cover")).1["version"], 0);
}

#[test]
fn a_cover_goes_with_its_file_and_an_id_that_is_a_path_is_no_file() {
    let fx = Fixture::new(|_| {});
    let ada = fx.ada();
    let (one, two) = (fx.file(&ada, "One"), fx.file(&ada, "Two"));
    for f in [&one, &two] {
        assert_eq!(set(&fx, &ada, f, &b64(&picture())).0, 200);
    }
    assert_eq!(kept(&fx).len(), 2);
    assert_eq!(api(fx.addr(), "DELETE", &format!("/files/{one}"), &ada, None).status, 204);
    let left = kept(&fx);
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(left[0].contains(&two));
    for bad in ["..%2F..%2Fx", "a%2Fb", ".."] {
        let (status, _) = get(&fx, &ada, &format!("/files/{bad}/cover"));
        assert_eq!(status, 404, "{bad}");
    }
}
