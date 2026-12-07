//! The Keyboard shortcuts panel (#543): no title bar over its tabs; Close sits in its head and
//! closes it. Load's report (RSB-153) says what a file took and left out and goes with its button
//! or Escape, before the panel.

use egui::{Key, Modifiers};
use reissbrett_engine::Session;
use serde_json::json;

use crate::layers_drag_tests::Ui;
use crate::missing_fonts_tests::click_button;
use crate::shortcuts_panel::{ImportReport, columns_for};
use crate::shortcuts_tests::press;

#[test]
fn close_in_the_head_closes_the_panel() {
    let mut u = Ui::new(Session::new());
    u.app.ui.shortcuts_panel = true;
    click_button(&mut u, "Close");
    assert!(!u.app.ui.shortcuts_panel, "Close shuts the panel");
}

#[test]
fn a_narrower_window_never_has_more_columns_of_commands() {
    let counts: Vec<usize> = (280..=932).step_by(4).map(|w| columns_for(w as f32)).collect();
    assert!(counts.windows(2).all(|w| w[0] <= w[1]), "{counts:?}");
    assert!(counts.iter().all(|&c| (1..=3).contains(&c)));
    assert_eq!((counts[0], *counts.last().unwrap()), (1, 3), "one column when small, three in the full dialog");
}

/// A file with a command this version doesn't have: the report names it, the dialog's button
/// closes it, and Escape closes it before the panel behind it.
#[test]
fn the_load_report_lists_what_was_left_out_and_closes_before_the_panel() {
    let mut u = Ui::new(Session::new());
    u.app.ui.shortcuts_panel = true;
    let result = u.app.run("pref.shortcutsImport", json!({"shortcuts": {"no.such": ["F9"]}})).unwrap();
    let report = ImportReport::read(&result);
    assert_eq!((report.applied, report.skipped.len()), (0, 1));
    assert_eq!(report.skipped[0].code, "unknown-command");
    assert!(u.app.session.prefs.shortcuts.is_empty(), "nothing was taken");

    u.app.ui.shortcuts_import = Some(report.clone());
    u.frame(vec![]);
    press(&mut u, Key::Escape, Modifiers::NONE);
    assert!(u.app.ui.shortcuts_import.is_none() && u.app.ui.shortcuts_panel, "Escape closes the report, not the panel");

    u.app.ui.shortcuts_import = Some(report);
    click_button(&mut u, "Got it");
    assert!(u.app.ui.shortcuts_import.is_none(), "Got it closes the report");
}
