//! Paste to replace with SVG another app copied: no paste event brings the text, so it's read
//! without holding up the window, and the replace waits for it.

use std::cell::RefCell;
use std::rc::Rc;
use std::task::Poll;

use reissbrett_doc::NodeId;
use reissbrett_engine::Session;
use serde_json::json;

use crate::{FigApp, Services, TextFuture};

/// What the clipboard answers once the test hands it over: `Err` for a read that failed.
type Answer = Rc<RefCell<Option<Result<Option<String>, ()>>>>;

struct Slow(Answer);

impl Services for Slow {
    fn clipboard_read_text(&mut self) -> TextFuture {
        let answer = self.0.clone();
        Box::pin(std::future::poll_fn(move |_| answer.borrow_mut().take().map_or(Poll::Pending, Poll::Ready)))
    }
}

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M0 0H24V24Z"/></svg>"##;

/// Our copied ellipse, then two rectangles with the first selected and Paste to replace asked.
fn asked() -> (FigApp, Answer, NodeId, NodeId) {
    let mut s = Session::new();
    let id = |s: &mut Session, cmd: &str, x: i32| {
        reissbrett_engine::params::id_of(&s.execute(cmd, &json!({"x": x, "y": 0, "width": 40, "height": 40})).unwrap()["id"]).unwrap()
    };
    let ours = id(&mut s, "shape.ellipse", 0);
    s.execute("edit.copy", &json!({"ids": [ours]})).unwrap();
    let (chosen, other) = (id(&mut s, "shape.rectangle", 300), id(&mut s, "shape.rectangle", 600));
    s.set_selection(vec![chosen]);
    let answer = Answer::default();
    let mut app = FigApp::new(s, Box::new(Slow(answer.clone())));
    crate::menus::invoke(&mut app, "edit.pasteReplace");
    app.poll_dialog(&egui::Context::default());
    (app, answer, chosen, other)
}

#[test]
fn svg_from_another_app_replaces_the_layer_chosen_once_the_clipboard_answers() {
    let (mut app, answer, chosen, other) = asked();
    assert!(app.session.doc().unwrap().node(chosen).is_some(), "waits for the clipboard, without blocking");
    // Another layer selected while the clipboard is read: the one chosen is still the one replaced.
    app.session.set_selection(vec![other]);
    *answer.borrow_mut() = Some(Ok(Some(SVG.into())));
    app.poll_dialog(&egui::Context::default());
    let doc = app.session.doc().unwrap();
    assert!(doc.node(chosen).is_none(), "the SVG replaced the layer chosen");
    assert!(doc.node(other).is_some(), "and not the one selected since");
    let new = app.session.selection()[0];
    assert!(!doc.node(new).unwrap().children.is_empty(), "with the SVG's drawing");
}

#[test]
fn a_clipboard_that_cant_be_read_replaces_nothing_and_says_so() {
    let (mut app, answer, chosen, _) = asked();
    *answer.borrow_mut() = Some(Err(()));
    app.poll_dialog(&egui::Context::default());
    assert!(app.session.doc().unwrap().node(chosen).is_some(), "not replaced with our older copy");
    assert!(app.ui.toast.is_some(), "the user is told");
}

#[test]
fn a_clipboard_with_no_text_still_replaces_with_our_copied_layers() {
    let (mut app, answer, chosen, _) = asked();
    *answer.borrow_mut() = Some(Ok(None));
    app.poll_dialog(&egui::Context::default());
    assert!(app.session.doc().unwrap().node(chosen).is_none(), "replaced by the copied ellipse");
}

#[test]
fn a_failed_read_leaves_the_file_the_selection_and_the_copy_as_they_were_and_the_window_keeps_running() {
    let (mut app, answer, chosen, _) = asked();
    let page = app.session.page().unwrap();
    let layers = |app: &FigApp| app.session.doc().unwrap().node(page).unwrap().children.clone();
    let (before, selected, copied) = (layers(&app), app.session.selection().to_vec(), app.session.clipboard.layers_generation);
    // Frames go on while the clipboard hasn't answered: nothing waits for it.
    let ctx = egui::Context::default();
    for _ in 0..3 {
        app.poll_dialog(&ctx);
        assert_eq!(layers(&app), before, "still waiting, nothing changed");
    }
    *answer.borrow_mut() = Some(Err(()));
    app.poll_dialog(&ctx);
    assert_eq!(layers(&app), before, "the failed read replaced nothing");
    assert_eq!(app.session.selection(), selected.as_slice(), "the selection is as it was");
    assert_eq!(app.session.clipboard.layers_generation, copied, "and the copied layers are untouched");
    assert!(app.session.doc().unwrap().node(chosen).is_some());
    // The window is free for the next thing: a second ask reads again.
    *answer.borrow_mut() = Some(Ok(Some(SVG.into())));
    crate::menus::invoke(&mut app, "edit.pasteReplace");
    app.poll_dialog(&ctx);
    assert!(app.session.doc().unwrap().node(chosen).is_none(), "a later read that works replaces the chosen layer");
}

#[test]
fn text_that_is_no_svg_pastes_our_copy_and_broken_svg_replaces_nothing() {
    let (mut app, answer, chosen, _) = asked();
    let ctx = egui::Context::default();
    let page = app.session.page().unwrap();
    let layers = |app: &FigApp| app.session.doc().unwrap().node(page).unwrap().children.clone();
    // Starts like an SVG but is cut off: the engine refuses it, nothing is replaced, the user is told.
    let before = layers(&app);
    *answer.borrow_mut() = Some(Ok(Some(SVG[..SVG.len() - 10].into())));
    app.poll_dialog(&ctx);
    assert_eq!(layers(&app), before, "a cut-off SVG replaces nothing");
    assert!(app.ui.toast.is_some(), "and the error is shown");
    let said = app.ui.last_error.clone().unwrap_or_default();
    assert!(!said.contains("edit.pasteReplace") && !said.contains("invalid parameters"), "in words for the user, not the command id: {said}");
    assert!(said.contains("SVG") && said.contains("nothing was replaced"), "{said}");
    // Some other text: the copied layers replace the chosen one, as with no text at all.
    crate::menus::invoke(&mut app, "edit.pasteReplace");
    *answer.borrow_mut() = Some(Ok(Some("just some words".into())));
    app.poll_dialog(&ctx);
    assert!(app.session.doc().unwrap().node(chosen).is_none(), "words are not a reason to leave the copy unpasted");
}
