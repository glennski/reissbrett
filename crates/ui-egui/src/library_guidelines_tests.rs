//! The publish form offers context documents unchecked and publishes the checked ones.

use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::live_tests::{flat, text_center};

#[test]
fn a_context_document_is_published_only_once_checked() {
    let mut s = Session::new();
    s.execute("context.add", &json!({"title": "Tone of voice", "markdown": "Be brief."})).unwrap();
    s.execute("context.add", &json!({"title": "Private note", "markdown": "call Sam"})).unwrap();
    let mut u = Ui::new(s);
    u.app.ui.left_tab = crate::LeftTab::Assets;
    u.app.ui.libraries = true;
    let click = |u: &mut Ui, label: &str| {
        u.frame(vec![]);
        let at = text_center(&flat(&u.frame_output(vec![]).shapes), label);
        u.button(at, true);
        u.button(at, false);
        u.frame(vec![]);
    };
    // Nothing is chosen for you: Publish does nothing yet.
    click(&mut u, "Publish");
    assert!(u.app.session.doc().unwrap().published.is_none());
    click(&mut u, "Tone of voice");
    click(&mut u, "Publish");
    let published = u.app.session.doc().unwrap().published.clone().expect("published");
    let names: Vec<_> = published.doc.context.iter().map(|e| e.title.clone()).collect();
    assert_eq!(names, [Some("Tone of voice".to_string())]);
}
