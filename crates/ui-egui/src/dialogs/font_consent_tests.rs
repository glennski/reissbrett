//! The question before a download: what Cancel, Escape, an agent's click and Load do. The family
//! downloaded here is one the store's index doesn't have, so nothing is requested.

use reissbrett_engine::Session;
use reissbrett_engine::fonts::{self, consent};
use serde_json::{Value, json};

use super::Ask;
use crate::layers_drag_tests::Ui;
use crate::missing_fonts_tests::click_button;

const FAMILY: &str = "Reissbrett Consent Family";

fn asked(u: &mut Ui) {
    let uid = u.app.session.ds().unwrap().uid;
    let provider = consent::provider("Lato").unwrap();
    u.app.ui.font_consent = Some(Ask { family: FAMILY.into(), provider, uid, previous_focus: None });
    for _ in 0..3 {
        u.frame(vec![]);
    }
}

#[test]
fn only_the_persons_load_consents_and_only_for_that_file() {
    let _store = crate::privacy_prefs_tests::font_store();
    let mut u = Ui::new(Session::new());
    asked(&mut u);
    assert_eq!(
        u.app.inspect()["fontConsent"],
        json!({"family": FAMILY, "source": "Google Fonts", "hosts": consent::provider("Lato").unwrap().hosts})
    );

    click_button(&mut u, "Cancel");
    assert_eq!(u.app.inspect()["fontConsent"], Value::Null);
    assert!(!u.app.session.font_consented("google/fonts") && !fonts::downloads_allowed(), "Cancel allows nothing");

    // Events injected through the control channel press Load without any effect.
    asked(&mut u);
    u.app.control_synthetic = true;
    click_button(&mut u, "Load");
    u.app.control_synthetic = false;
    assert!(u.app.ui.font_consent.is_some(), "the question waits for the person");
    assert!(!u.app.session.font_consented("google/fonts") && !fonts::downloads_allowed());

    click_button(&mut u, "Load");
    assert!(u.app.ui.font_consent.is_none());
    assert!(u.app.session.font_consented("google/fonts") && fonts::downloads_allowed());
    // Allowed now: the source's other families don't ask again.
    assert!(u.app.session.font_download_allowed("google/fonts"));
}

#[test]
fn the_question_goes_with_its_file() {
    let _store = crate::privacy_prefs_tests::font_store();
    let mut u = Ui::new(Session::new());
    asked(&mut u);
    u.app.run("file.new", json!({}));
    u.frame(vec![]);
    assert!(u.app.ui.font_consent.is_none());
    assert!(!fonts::downloads_allowed());
}
