//! Who may download what for which file. These record consent directly: granting also turns the
//! font store's switch on, which other tests of this process read (the app's dialog is tested in
//! `reissbrett-ui-egui`). Nothing here requests anything.

use serde_json::{Value, json};

use super::{CONSENT_VERSION, provider};
use crate::sharing::live::Signed;
use crate::{DocState, Document, EngineError, Session};

const GOOGLE: &str = "google/fonts";

/// Two families of one source that this computer doesn't have.
fn missing_google_families() -> Option<(&'static str, &'static str)> {
    let mut families = ["Bungee Shade", "Rubik Wet Paint", "Rubik Glitch", "Monoton"].into_iter().filter(|f| !reissbrett_text::has_family(f));
    Some((families.next()?, families.next()?))
}

fn refused_for_the_document(s: &mut Session, family: &str) -> bool {
    match s.execute("font.download", &json!({"family": family})) {
        // Past consent the store's switch, off here, stops it in other words: still no request.
        Err(EngineError::Disabled(_, why)) => why.contains("for this document"),
        other => panic!("{other:?}"),
    }
}

fn signed(email: &str) -> Signed {
    Signed {
        server: "wss://files.example/".into(),
        name: "Someone".into(),
        email: email.into(),
        files: None,
        problem: None,
        desktop: false,
        origin: String::new(),
        id: String::new(),
        listed: None,
        offline: false,
        folders: None,
        presence: None,
    }
}

#[test]
fn the_source_and_its_hosts_are_known_without_a_request() {
    let lato = provider(" lato ").unwrap();
    assert_eq!((lato.id.as_str(), lato.name.as_str()), (GOOGLE, "Google Fonts"));
    assert_eq!(lato.hosts.first().map(String::as_str), Some("cdn.jsdelivr.net"), "{lato:?}");
    assert_eq!(provider("Reissbrett Not A Store Font"), None);
}

#[test]
fn one_consent_covers_the_source_in_that_document_only() {
    let Some((first, second)) = missing_google_families() else { return eprintln!("skipped: the candidates are installed here") };
    let mut s = Session::new();
    assert!(refused_for_the_document(&mut s, first), "nothing before consent");
    s.record_font_consent(GOOGLE).unwrap();
    assert!(!refused_for_the_document(&mut s, first));
    assert!(!refused_for_the_document(&mut s, second), "further fonts of the source don't ask again");
    assert!(!s.font_consented("noto"), "another source does");

    s.docs.push(DocState::new(Document::new("Other"), None));
    s.active = 1;
    assert!(refused_for_the_document(&mut s, first), "another document asks");
}

#[test]
fn a_rename_keeps_consent_and_a_copy_asks_again() {
    let mut s = Session::new();
    s.docs[0].path = Some("/files/a.fig".into());
    s.record_font_consent(GOOGLE).unwrap();
    assert!(s.prefs_unsaved, "kept at once");
    std::sync::Arc::make_mut(&mut s.docs[0].doc).name = "Renamed".into();
    assert!(s.font_consented(GOOGLE));

    s.execute("file.duplicate", &json!({})).unwrap();
    assert!(!s.font_consented(GOOGLE), "a copy is another document");
    s.active = 0;
    s.docs[0].path = Some("/files/b.fig".into());
    assert!(!s.font_consented(GOOGLE), "Save as makes another file");
}

#[test]
fn a_never_saved_document_keeps_its_consent_for_the_run_until_its_first_save() {
    let mut s = Session::new();
    s.record_font_consent(GOOGLE).unwrap();
    assert!(s.font_consented(GOOGLE));
    assert!(s.prefs.font_consents.is_empty() && !s.prefs_unsaved, "nothing lasting to tie it to yet");

    let dir = std::env::temp_dir().join(format!("reissbrett-consent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("first.figcraft").display().to_string();
    s.execute("file.save", &json!({"path": path})).unwrap();
    assert!(s.font_consented(GOOGLE));
    assert_eq!(s.prefs.font_consents.iter().map(|c| c.document.clone()).collect::<Vec<_>>(), [format!("file:{path}")]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn consent_is_each_persons_own_and_versioned() {
    let mut s = Session::new();
    s.docs[0].path = Some("/files/a.fig".into());
    s.live.account = Some(signed("a@example.com"));
    s.record_font_consent(GOOGLE).unwrap();
    assert!(!s.prefs.font_consents[0].scope.contains("a@example.com"), "the list holds no address");
    s.live.account = Some(signed("b@example.com"));
    assert!(!s.font_consented(GOOGLE), "another account");
    s.live.account = None;
    assert!(!s.font_consented(GOOGLE), "nobody signed in");
    s.live.account = Some(signed("A@example.com"));
    assert!(s.font_consented(GOOGLE));

    s.prefs.font_consents[0].version = CONSENT_VERSION - 1;
    assert!(!s.font_consented(GOOGLE), "the question changed");
}

#[test]
fn commands_list_and_revoke_and_none_grants() {
    let mut s = Session::new();
    s.docs[0].path = Some("/files/a.fig".into());
    s.record_font_consent(GOOGLE).unwrap();
    s.record_font_consent("noto").unwrap();

    let listed = s.execute("font.consents", &json!({})).unwrap();
    assert_eq!(listed["document"], "file:/files/a.fig");
    assert_eq!(listed["consents"][0]["source"], "Google Fonts");
    assert_eq!(listed["consents"][0]["current"], Value::Bool(true));

    let r = s.execute("font.revokeConsent", &json!({"provider": GOOGLE})).unwrap();
    assert_eq!(r, json!({"revoked": 1, "left": 1}));
    assert!(!s.font_consented(GOOGLE) && s.font_consented("noto"));
    assert!(
        crate::cmd::all_commands()
            .iter()
            .filter(|c| c.id.to_lowercase().contains("consent"))
            .all(|c| matches!(c.id, "font.consents" | "font.revokeConsent"))
    );
}

/// The settings keep consent from one run to the next.
#[test]
fn consent_is_kept_with_the_preferences() {
    let mut s = Session::new();
    s.docs[0].path = Some("/files/a.fig".into());
    s.record_font_consent(GOOGLE).unwrap();
    let kept: crate::Prefs = serde_json::from_value(serde_json::to_value(&s.prefs).unwrap()).unwrap();
    let mut next = Session::new();
    next.prefs = kept;
    next.docs[0].path = Some("/files/a.fig".into());
    assert!(next.font_consented(GOOGLE));
}
