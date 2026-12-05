//! The browser's `font.*` commands and listings, run directly (a native build registers the
//! desktop's commands under the same ids). The page's fonts are shared by the test process, so
//! every test uses families of its own.

use base64::Engine as _;
use serde_json::{Value, json};

use super::*;
use crate::EngineError;
use crate::text_behaviour_tests::synthetic_mono_font;

fn upload(s: &mut Session, name: &str, family: &str) -> Result<Value> {
    let data = base64::engine::general_purpose::STANDARD.encode(synthetic_mono_font(family));
    add(s, &json!({"name": name, "data": data}))
}

#[test]
fn an_uploaded_font_is_listed_described_and_removed_through_the_commands() {
    let family = "Rsb114 Command Upload";
    let mut s = Session::new();
    let r = upload(&mut s, "command-upload.ttf", family).unwrap();
    assert_eq!(r["families"], json!([family]));
    assert_eq!(r["files"][0]["state"], "added");
    assert_eq!(r["files"][0]["licence"]["embedding"], "unflagged", "the licence flags are in the result");
    assert_eq!(r["saving"], true);
    assert!(reissbrett_text::has_family(family));

    let listed = installed_cmd(&mut s, &json!({"query": "rsb114 command"})).unwrap();
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["families"][0]["sources"], json!(["upload"]));
    assert_eq!(listed["families"][0]["removable"], true, "an uploaded font is removed, not forgotten");
    assert_eq!(listed["families"][0]["forgettable"], false);
    assert_eq!(installed_cmd(&mut s, &json!({"query": "rsb114 command", "source": "store"})).unwrap()["count"], 0);

    let described = info_cmd(&mut s, &json!({"family": family})).unwrap();
    assert_eq!(described["files"][0]["file"], "command-upload.ttf");
    assert_eq!(described["embedding"]["embedding"], "unflagged");

    let again = upload(&mut s, "command-upload.ttf", family).unwrap();
    assert_eq!(again["files"][0]["state"], "unchanged");
    assert_eq!(again["saving"], false);

    let removed = remove(&mut s, &json!({"family": family})).unwrap();
    assert_eq!((removed["removed"].clone(), removed["undoable"].clone()), (json!([family]), json!(false)));
    assert!(!reissbrett_text::has_family(family));
    assert!(remove(&mut s, &json!({"family": family})).is_err());
}

#[test]
fn an_upload_that_cannot_be_used_says_why_and_changes_nothing() {
    let mut s = Session::new();
    let by_path = add(&mut s, &json!({"path": "/fonts/x.ttf"})).unwrap_err().to_string();
    assert!(by_path.contains("no file paths"), "{by_path}");
    assert!(add(&mut s, &json!({"name": "x.ttf"})).is_err(), "no data");
    let not_base64 = add(&mut s, &json!({"name": "x.ttf", "data": "%%%"})).unwrap_err().to_string();
    assert!(not_base64.contains("`data`"), "{not_base64}");
    let wrong_type = upload(&mut s, "x.pdf", "Rsb114 Wrong Type").unwrap_err().to_string();
    assert!(wrong_type.contains(".ttf, .otf and .woff2"), "{wrong_type}");
    assert!(!reissbrett_text::has_family("Rsb114 Wrong Type"));
}

#[test]
fn downloading_is_refused_while_it_is_off_and_the_agent_cannot_turn_it_on() {
    let Some(family) = ["Bungee Shade", "Rubik Wet Paint", "Rubik Glitch"].into_iter().find(|f| !reissbrett_text::has_family(f)) else {
        return eprintln!("skipped: every candidate font is installed here");
    };
    let mut s = Session::new();
    assert!(!downloads_allowed());
    let refused = download(&mut s, &json!({"family": family})).unwrap_err();
    assert!(matches!(&refused, EngineError::Disabled(cmd, why) if cmd == "font.download" && why.contains("turned off")), "{refused}");
    assert!(!downloads().iter().any(|(f, _)| f == family), "no download started");
    let status = downloads_cmd(&mut s, &json!({})).unwrap();
    assert_eq!(status["allowed"], false);
    // Turning it on is the user's click in a window: no command does it.
    assert!(specs().iter().all(|c| !c.id.contains("allow")));
    assert!(matches!(download(&mut s, &json!({})), Err(EngineError::BadParams { .. })));
}

#[test]
fn the_store_is_searched_in_the_bundled_index_without_a_request() {
    let mut s = Session::new();
    let r = search_cmd(&mut s, &json!({"query": "lato", "limit": 5})).unwrap();
    assert!(r["total"].as_u64().unwrap() >= 1);
    let first = &r["families"][0];
    assert!(first["family"].as_str().unwrap().to_lowercase().contains("lato"));
    assert!(first["bytes"].as_u64().unwrap() > 0 && first["files"].as_u64().unwrap() > 0);
    assert_eq!(source("Lato").as_deref(), Some("Google Fonts"));
    assert_eq!(source("Rsb114 Not A Store Font"), None);
}

#[test]
fn built_in_and_uploaded_fonts_are_told_apart() {
    let mut s = Session::new();
    let built_in = reissbrett_text::family_origins().into_iter().find(|(_, files)| files.built_in).map(|(family, _)| family);
    let Some(family) = built_in else { return eprintln!("skipped: no embedded font in this build") };
    let row = installed(&family).into_iter().find(|f| f.family == family).unwrap();
    assert!(row.origins.contains(&Origin::BuiltIn) && !row.removable(), "{row:?}");
    let refused = remove(&mut s, &json!({"family": family})).unwrap_err().to_string();
    assert!(refused.contains("built in"), "{refused}");
}
