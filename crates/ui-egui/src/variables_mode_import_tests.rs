//! A mode header of the Local variables window imports a token file into that one mode, reached and
//! chosen with the keyboard alone.

use std::path::PathBuf;

use egui::{Event, Key, Modifiers, vec2};
use reissbrett_doc::VariableValue;
use reissbrett_engine::Session;
use serde_json::json;

use crate::a11y::focused_name;
use crate::layers_drag_tests::Ui;
use crate::{ContentsFuture, DialogFuture};

/// A file picker that returns the token file of the test: its path, or as the browser does
/// (`contents`) its name and bytes and never a path.
struct Picks {
    file: PathBuf,
    contents: bool,
}

impl crate::Services for Picks {
    fn pick_open(&mut self, _title: &str, _exts: &[&str]) -> DialogFuture {
        Box::pin(std::future::ready((!self.contents).then(|| self.file.clone())))
    }
    fn pick_open_contents(&mut self, _title: &str, _exts: &[&str]) -> Option<ContentsFuture> {
        let bytes = self.contents.then(|| std::fs::read(&self.file).unwrap())?;
        Some(Box::pin(std::future::ready(Some(Ok(("dark.json".to_string(), bytes))))))
    }
}

fn press(u: &mut Ui, key: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        u.frame_with(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }], modifiers);
    }
    for _ in 0..3 {
        u.frame(vec![]);
    }
}

#[test]
fn a_mode_header_imports_into_that_mode_from_the_keyboard() {
    import_into_dark(false);
}

#[test]
fn a_mode_header_imports_the_contents_the_browser_hands_over() {
    import_into_dark(true);
}

fn import_into_dark(contents: bool) {
    let dir = std::env::temp_dir().join(format!("reissbrett-mode-import-{}-{contents}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("dark.json");
    std::fs::write(&file, r##"{"Theme": {"bg": {"$type": "color", "$value": "#111111"}}}"##).unwrap();

    let mut s = Session::new();
    s.execute("variable.createCollection", &json!({"name": "Theme", "modes": ["Light", "Dark"]})).unwrap();
    s.execute("variable.create", &json!({"collection": "Theme", "name": "bg", "type": "color", "value": "#ffffff"})).unwrap();
    let mut u = Ui::new(s);
    u.screen = vec2(1440.0, 900.0);
    u.app.services = Box::new(Picks { file, contents });
    u.app.ui.variables = Some(Default::default());
    for _ in 0..5 {
        u.frame(vec![]);
    }
    for _ in 0..200 {
        press(&mut u, Key::Tab, Modifiers::NONE);
        if focused_name(&u.ctx) == "Dark" {
            break;
        }
    }
    assert_eq!(focused_name(&u.ctx), "Dark", "Tab reaches the mode header");
    press(&mut u, Key::F10, Modifiers::SHIFT);
    assert_eq!(focused_name(&u.ctx), "Import into this mode…", "the menu takes the keyboard");
    press(&mut u, Key::Escape, Modifiers::NONE);
    assert_eq!(focused_name(&u.ctx), "Dark", "closing it gives the keyboard back to the header");
    press(&mut u, Key::F10, Modifiers::SHIFT);
    press(&mut u, Key::Enter, Modifiers::NONE);
    for _ in 0..3 {
        u.frame(vec![]);
    }
    let vars = &u.app.session.doc().unwrap().variables;
    let c = vars.collection("Theme").unwrap();
    let value = |mode: &str| vars.variables[0].values.get(&c.find_mode(mode).unwrap().id).cloned();
    let hex = |v: Option<VariableValue>| match v {
        Some(VariableValue::Color(c)) => c.to_hex(),
        other => panic!("not a colour: {other:?}"),
    };
    assert_eq!((hex(value("Light")), hex(value("Dark"))), ("FFFFFF".to_string(), "111111".to_string()));
    let _ = std::fs::remove_dir_all(dir);
}
