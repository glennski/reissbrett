//! `font.download` without the network: this crate's tests use a store folder of their own, where
//! downloading was never turned on.

use serde_json::{Value, json};

use super::{Download, downloadable, downloads, downloads_allowed, jobs, set, source};
use crate::{EngineError, Session};

#[test]
fn the_store_index_says_which_missing_families_can_be_downloaded() {
    assert_eq!(source("Lato").as_deref(), Some("Google Fonts"));
    assert_eq!(source(" lato ").as_deref(), Some("Google Fonts"), "as the document spells it");
    assert_eq!(source("Reissbrett Not A Store Font"), None);

    let mut s = Session::new();
    for family in ["Reissbrett Not A Store Font", "Lato"] {
        s.execute("text.create", &json!({"text": "Hamburgefonstiv", "props": {"fontFamily": family}})).unwrap();
    }
    let listed = s.execute("text.missingFonts", &json!({})).unwrap();
    let ours = |name: &str| listed["families"].as_array().unwrap().iter().find(|f| f["family"] == name).cloned();
    assert_eq!(ours("Reissbrett Not A Store Font").unwrap()["source"], Value::Null);
    if !reissbrett_text::has_family("Lato") {
        assert_eq!(ours("Lato").unwrap()["source"], "Google Fonts");
    }
}

#[test]
fn nothing_downloads_until_the_user_turns_downloading_on() {
    let mut s = Session::new();
    assert!(!downloads_allowed(), "off by default");
    let Some(family) = ["Lato", "Merriweather", "Bungee Shade"].into_iter().find(|f| !reissbrett_text::has_family(f)) else { return };
    let refused = s.execute("font.download", &json!({"family": family})).unwrap_err();
    assert!(matches!(&refused, EngineError::Disabled(cmd, why) if cmd == "font.download" && why.contains("turned off")), "{refused}");
    assert!(!downloads().iter().any(|(f, _)| f == family), "no download started");
    assert_eq!(s.execute("font.downloads", &json!({})).unwrap()["allowed"], false);

    assert!(matches!(s.execute("font.download", &json!({})), Err(EngineError::BadParams { .. })));
    let unknown = s.execute("font.download", &json!({"family": "Reissbrett Not A Store Font"})).unwrap_err();
    assert!(unknown.to_string().contains("not in the font store's index"), "{unknown}");
}

#[test]
fn a_download_reports_its_progress_then_fits_the_text_once_installed() {
    let family = "Reissbrett Download Progress";
    let mut s = Session::new();
    jobs().insert(family.to_lowercase(), (family.into(), Download::Running { done: 50, total: 200 }));
    let r = s.execute("font.download", &json!({"family": family})).unwrap();
    assert_eq!(r, json!({"family": family, "state": "downloading", "done": 50, "total": 200}), "no second download");
    let listed = s.execute("font.downloads", &json!({})).unwrap();
    assert!(listed["downloads"].as_array().unwrap().contains(&json!({"family": family, "state": "downloading", "done": 50, "total": 200})));

    set(family, Download::Failed("downloading x failed".into()));
    let listed = s.execute("font.downloads", &json!({})).unwrap();
    assert!(listed["downloads"].as_array().unwrap().contains(&json!({"family": family, "state": "failed", "error": "downloading x failed"})));

    // Installed (and scanned by the download's thread): the next call fits the text, once.
    set(family, Download::Installed);
    let r = s.execute("font.download", &json!({"family": family})).unwrap();
    assert_eq!(r, json!({"family": family, "state": "installed", "refitted": []}));
    assert!(!downloads().iter().any(|(f, _)| f == family));
}

#[test]
fn the_font_store_offers_its_families_that_are_not_installed() {
    let found = downloadable(" merri ");
    assert!(found.iter().all(|f| f.to_lowercase().contains("merri") && !reissbrett_text::has_family(f)), "{found:?}");
    if !reissbrett_text::has_family("Merriweather") {
        assert!(found.iter().any(|f| f == "Merriweather"), "{found:?}");
    }
    assert!(downloadable("Reissbrett Not A Store Font").is_empty());
    // Installed families never show, whatever the search.
    let installed = reissbrett_text::family_names();
    assert!(!downloadable("").iter().any(|f| installed.iter().any(|i| i.eq_ignore_ascii_case(f))));

    let mut s = Session::new();
    let listed = s.execute("text.fonts", &json!({"downloadable": true, "query": "merri"})).unwrap();
    assert_eq!(listed, json!(found), "agents get the same list");
}

/// RSB-113: a desktop build embeds only a core of fonts. Every family it left out has to be
/// obtainable, or a file that names it would show a stand-in for good: the font store knows it, a
/// document naming it lists it as missing with where it comes from, and the download asks for the
/// user's consent as it does for any family (it isn't refused as unknown).
#[test]
fn every_family_a_core_build_left_out_can_be_downloaded() {
    let mut families: Vec<&str> = reissbrett_text::EXTERNAL_FONTS.iter().map(|f| f.family).collect();
    families.dedup();
    for family in &families {
        assert!(source(family).is_some(), "{family} was left out of the binary, but the font store has no family of that name");
    }
    let mut s = Session::new();
    for family in families.iter().filter(|f| !reissbrett_text::has_family(f)) {
        s.execute("text.create", &json!({"text": "Hamburgefonstiv", "props": {"fontFamily": family}})).unwrap();
    }
    let listed = s.execute("text.missingFonts", &json!({})).unwrap();
    for entry in listed["families"].as_array().unwrap() {
        assert!(entry["source"].is_string(), "{entry}: missing, and the window has a Download for it");
    }
    if let Some(family) = families.iter().find(|f| !reissbrett_text::has_family(f)) {
        let refused = s.execute("font.download", &json!({"family": family})).unwrap_err();
        assert!(matches!(&refused, EngineError::Disabled(..)), "asks for consent rather than saying it is unknown: {refused}");
    }
}

#[test]
fn the_operators_switch_allows_downloading_without_saving_it_and_a_command_cannot_flip_it() {
    use super::{download_store, env_allows};
    use craft_font_store::Network;

    for yes in ["1", "true", " On ", "YES"] {
        assert!(env_allows(Some(yes)), "{yes:?}");
    }
    for no in [None, Some(""), Some("0"), Some("off"), Some("whatever")] {
        assert!(!env_allows(no), "{no:?}");
    }

    assert_eq!(download_store(false).unwrap().network(), Network::Off, "an agent's store is off until the user turns it on");
    assert_eq!(download_store(true).unwrap().network(), Network::On, "the operator's switch makes the store's host default On");
    assert_eq!(download_store(false).unwrap().network(), Network::Off, "nothing was saved for the user's app");
    assert!(!downloads_allowed(), "no command or test turned the process switch on");
}

/// The store takes a file that is there for installed: a damaged one is deleted before the next
/// download, so that it is fetched again. Good files stay.
#[test]
fn a_damaged_font_file_is_cleared_for_the_next_download_and_good_ones_stay() {
    let dir = std::env::temp_dir().join(format!("reissbrett-damaged-font-{}", std::process::id()));
    let folder = dir.join("ofl/one");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Good.ttf"), b"good").unwrap();
    std::fs::write(folder.join("Bad.ttf"), b"cut off").unwrap();
    let file =
        |name: &str, of: &[u8]| json!({"name": name, "path": name, "size": of.len(), "sha256": craft_font_store::sha256_hex(of), "commit": "c"});
    let manifest = json!({"version": 1, "families": [{"family": "One", "source": "s", "dir": "ofl/one", "license": "OFL",
        "license_file": null, "files": [file("Good.ttf", b"good"), file("Bad.ttf", b"the whole file")]}]});
    std::fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();

    super::drop_damaged(&craft_font_store::FontStore::new(dir.clone(), craft_font_store::Caller::Agent), "s", "One");
    assert!(folder.join("Good.ttf").is_file() && !folder.join("Bad.ttf").exists());
    let _ = std::fs::remove_dir_all(dir);
}
