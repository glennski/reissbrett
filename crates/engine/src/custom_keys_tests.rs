//! The user's own shortcuts (`pref.shortcut`, #2036): a command takes new keys (one without a
//! default too), the keymap answers with them everywhere, a key another command has is refused
//! unless it's taken from that command, and the preferences keep them.

use serde_json::{Value, json};

use crate::keymap::{self, Context, Mods, Platform, canonical, lookup, primary, reserved};
use crate::{Prefs, Session};

fn set(s: &mut Session, p: Value) -> Value {
    s.execute("pref.shortcut", &p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn refused(s: &mut Session, p: Value) -> String {
    s.execute("pref.shortcut", &p).map(|v| panic!("{p} ran: {v}")).unwrap_err().to_string()
}

/// The command `spec` runs on the canvas on this platform.
fn runs(spec: &str) -> Option<&'static str> {
    let p = Platform::current();
    let (m, key) = keymap::parse(spec).unwrap();
    let held = if p == Platform::Mac { m } else { Mods { cmd: m.cmd || m.ctrl, ctrl: false, ..m } };
    lookup(p, Context::Canvas, key, held).map(|b| b.id)
}

#[test]
fn keys_are_written_one_way_and_the_canvas_keeps_its_own() {
    assert_eq!(canonical("Cmd+Shift+k"), canonical("Shift+Cmd+K"), "modifier order and letter case don't matter");
    assert_eq!(canonical("?"), canonical("Shift+/"), "a shifted symbol is its key with Shift");
    assert_eq!(canonical("Questionmark"), canonical("Shift+/"), "the toolkit's key names read too");
    assert!(canonical("Cmd+Nope").is_none() && canonical("").is_none());
    for kept in ["ArrowLeft", "Shift+ArrowUp", "Space", "Enter", "5", "Escape", "Cmd+Tab"] {
        assert!(reserved(&canonical(kept).unwrap()), "{kept}");
    }
    for free in ["Alt+ArrowLeft", "Cmd+5", "Shift+Cmd+Enter", "F9", "Shift+K"] {
        assert!(!reserved(&canonical(free).unwrap()), "{free}");
    }
}

#[test]
fn a_command_without_a_default_gets_a_key_and_loses_it_again() {
    let mut s = Session::new();
    assert_eq!(primary("file.versionHistory", Platform::current()), None, "no default key");
    let v = set(&mut s, json!({"id": "file.versionHistory", "keys": ["Alt+Shift+F9"]}));
    assert_eq!(v["custom"], true);
    assert_eq!(runs("Alt+Shift+F9"), Some("file.versionHistory"));
    assert!(primary("file.versionHistory", Platform::current()).is_some(), "menus and the palette show it");
    assert!(crate::catalog::shortcut("file.versionHistory").is_some(), "agents' command list shows it");
    assert!(s.prefs.shortcuts.contains_key("file.versionHistory") && s.prefs_unsaved, "kept in the preferences");

    // Taken by another command that has none.
    let e = refused(&mut s, json!({"id": "file.revert", "keys": ["Alt+Shift+F9"]}));
    assert!(e.contains("version history") && e.contains("replace"), "{e}");
    assert_eq!(runs("Alt+Shift+F9"), Some("file.versionHistory"), "a refusal changes nothing");
    set(&mut s, json!({"id": "file.revert", "keys": ["Alt+Shift+F9"], "replace": true}));
    assert_eq!(runs("Alt+Shift+F9"), Some("file.revert"));
    assert_eq!(primary("file.versionHistory", Platform::current()), None, "the key left the command it was taken from");

    let v = set(&mut s, json!({"id": "file.revert", "reset": true}));
    assert_eq!(v["custom"], false);
    assert_eq!(runs("Alt+Shift+F9"), None);
}

#[test]
fn a_default_key_moves_and_comes_back() {
    let mut s = Session::new();
    let old = keymap::bindings("view.rulers", Platform::current()).next().unwrap();
    assert_eq!(runs(old), Some("view.rulers"));
    // Another command's default key is refused unless taken.
    let e = refused(&mut s, json!({"id": "view.rulers", "keys": ["Cmd+K"]}));
    assert!(e.contains("Cmd+K"), "{e}");
    set(&mut s, json!({"id": "view.rulers", "keys": ["Alt+Shift+F10"]}));
    assert_eq!(runs("Alt+Shift+F10"), Some("view.rulers"));
    assert_eq!(runs(old), None, "the old key is free");

    // Its own defaults again: nothing left to keep.
    set(&mut s, json!({"id": "view.rulers", "keys": [old]}));
    assert!(!s.prefs.shortcuts.contains_key("view.rulers"));

    set(&mut s, json!({"id": "view.rulers", "keys": []}));
    assert_eq!(runs(old), None, "no shortcut at all");
    set(&mut s, json!({"id": "view.outlines", "keys": [old], "replace": true}));
    let v = s.execute("pref.shortcutsReset", &json!({})).unwrap();
    assert_eq!(v["reset"], 2);
    assert!(s.prefs.shortcuts.is_empty());
    assert_eq!(runs(old), Some("view.rulers"), "every default is back");
}

#[test]
fn bad_requests_are_refused() {
    let mut s = Session::new();
    for (p, says) in [
        (json!({"id": "no.such", "keys": ["F9"]}), "not a command"),
        (json!({"id": "edit.copyLink", "keys": ["Cmd+Nope"]}), "not a key"),
        (json!({"id": "edit.copyLink", "keys": ["ArrowLeft"]}), "stays with the canvas"),
        (json!({"id": "edit.copyLink", "keys": "F9"}), "must be a list"),
        (json!({"id": "edit.copyLink", "keys": ["F1", "F2", "F3", "F4", "F5"]}), "at most"),
    ] {
        let e = refused(&mut s, p.clone());
        assert!(e.contains(says), "{p}: {e}");
    }
    assert!(s.prefs.shortcuts.is_empty() && !s.prefs_unsaved);
    assert_eq!(set(&mut s, json!({"id": "edit.copyLink"}))["custom"], false, "without keys or reset: just read");
}

#[test]
fn the_preferences_keep_them_and_a_damaged_entry_costs_nothing_else() {
    let mut s = Session::new();
    set(&mut s, json!({"id": "edit.copyLink", "keys": ["Alt+Shift+F9"]}));
    let saved = serde_json::to_value(&s.prefs).unwrap();
    keymap::set_custom(&Default::default());
    assert_eq!(runs("Alt+Shift+F9"), None);
    let loaded: Prefs = serde_json::from_value(saved).unwrap();
    keymap::set_custom(&loaded.shortcuts);
    assert_eq!(runs("Alt+Shift+F9"), Some("edit.copyLink"), "a restart uses them again");

    let damaged: Prefs =
        serde_json::from_value(json!({"nudge_small": 2, "shortcuts": {"view.rulers": 5, "edit.copyLink": ["Alt+Shift+F9"]}})).unwrap();
    assert_eq!(damaged.nudge_small, 2.0, "the other preferences load");
    assert_eq!(damaged.shortcuts.keys().collect::<Vec<_>>(), ["edit.copyLink"]);
    let junk: Prefs = serde_json::from_value(json!({"shortcuts": "junk"})).unwrap();
    assert!(junk.shortcuts.is_empty());
    // Entries a later version may know stay in the preferences without changing anything here.
    let later = [("no.such".to_string(), vec!["F9".to_string()]), ("view.rulers".into(), vec!["Hyper+Q".into()])].into_iter().collect();
    keymap::set_custom(&later);
    assert!(keymap::custom().is_empty());
}

#[test]
fn a_saved_file_loads_back_and_what_it_cannot_take_is_reported() {
    let mut s = Session::new();
    set(&mut s, json!({"id": "view.rulers", "keys": ["Alt+Shift+F10"], "replace": true}));
    set(&mut s, json!({"id": "edit.copyLink", "keys": ["Alt+Shift+F9"]}));
    let saved = s.execute("pref.shortcutsExport", &json!({})).unwrap();
    assert_eq!(saved["count"], 2);
    let text = saved["text"].as_str().unwrap().to_string();

    // On another setup: the file's keys come in, and a command it doesn't mention keeps its own.
    s.execute("pref.shortcutsReset", &json!({})).unwrap();
    set(&mut s, json!({"id": "view.outlines", "keys": ["Alt+Shift+F8"], "replace": true}));
    let r = s.execute("pref.shortcutsImport", &json!({"shortcuts": text})).unwrap();
    assert_eq!((r["applied"].as_u64(), r["total"].as_u64()), (Some(2), Some(2)));
    assert!(r["skipped"].as_array().unwrap().is_empty());
    assert_eq!(runs("Alt+Shift+F10"), Some("view.rulers"));
    assert_eq!(runs("Alt+Shift+F9"), Some("edit.copyLink"));
    assert_eq!(runs("Alt+Shift+F8"), Some("view.outlines"), "not in the file: unchanged");
    assert!(s.prefs_unsaved);

    // A key another command keeps, an unknown command, a bad key and a reserved key are left out
    // and reported; the rest goes in.
    let file = json!({"format": "reissbrett-shortcuts", "shortcuts": {
        "edit.copyLink": ["Alt+Shift+F8"],
        "no.such": ["F9"],
        "view.pixelGrid": ["Cmd+Nope"],
        "file.revert": ["ArrowLeft"],
        "file.versionHistory": ["Alt+Shift+F7"],
    }});
    let r = s.execute("pref.shortcutsImport", &json!({"shortcuts": file})).unwrap();
    assert_eq!(r["applied"], 1);
    let why: std::collections::BTreeMap<&str, &str> =
        r["skipped"].as_array().unwrap().iter().map(|e| (e["id"].as_str().unwrap(), e["code"].as_str().unwrap())).collect();
    assert_eq!(why["edit.copyLink"], "key-taken");
    assert_eq!(why["no.such"], "unknown-command");
    assert_eq!(why["view.pixelGrid"], "invalid-key");
    assert_eq!(why["file.revert"], "reserved-key");
    assert_eq!(runs("Alt+Shift+F9"), Some("edit.copyLink"), "a refused entry changes nothing");
    assert_eq!(runs("Alt+Shift+F8"), Some("view.outlines"));
    assert_eq!(runs("Alt+Shift+F7"), Some("file.versionHistory"));
}

#[test]
fn a_file_that_swaps_two_commands_keys_loads() {
    let mut s = Session::new();
    set(&mut s, json!({"id": "view.outlines", "keys": ["Alt+Shift+F10"], "replace": true}));
    set(&mut s, json!({"id": "view.rulers", "keys": ["Alt+Shift+F9"], "replace": true}));
    // The first entry wants the key the second gives up: it goes in once the second has.
    let file = json!({"view.outlines": ["Alt+Shift+F9"], "view.rulers": ["Alt+Shift+F8"]});
    let r = s.execute("pref.shortcutsImport", &json!({"shortcuts": file})).unwrap();
    assert_eq!(r["applied"], 2, "{r}");
    assert_eq!(runs("Alt+Shift+F9"), Some("view.outlines"));
    assert_eq!(runs("Alt+Shift+F8"), Some("view.rulers"));
}

#[test]
fn a_file_that_is_not_a_shortcuts_file_changes_nothing() {
    let mut s = Session::new();
    for p in [json!({}), json!({"shortcuts": "not json"}), json!({"shortcuts": []}), json!({"data": "!!"}), json!({"shortcuts": {"format": "x"}})] {
        assert!(s.execute("pref.shortcutsImport", &p).is_err(), "{p}");
    }
    assert!(s.prefs.shortcuts.is_empty() && !s.prefs_unsaved);
}
