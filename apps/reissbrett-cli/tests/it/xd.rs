//! `.xd` files through the command line: what the import left out is said on stderr and in
//! `info --json`, and a corrupt or bomb archive is a failed run with a message, not a crash.

use std::error::Error;
use std::path::PathBuf;
use std::process::{Command, Output};

use reissbrett_format::xd::fixtures;
use serde_json::{Value, json};

type Check = Result<(), Box<dyn Error>>;

/// A folder of this test's own, with `bytes` written as `name`.
fn file(test: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, Box<dyn Error>> {
    let dir = std::env::temp_dir().join(format!("reissbrett-cli-xd-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path)
}

fn cli(args: &[&std::ffi::OsStr]) -> Result<Output, Box<dyn Error>> {
    Ok(Command::new(env!("CARGO_BIN_EXE_reissbrett-cli")).args(args).env("REISSBRETT_NO_SYSTEM_FONTS", "1").output()?)
}

/// A file with two layers of a kind the import does not know.
fn with_unknown_layers() -> Vec<u8> {
    fixtures::one_board(0.0, 0.0, json!([{"type": "widget"}, {"type": "widget"}]), json!({}))
}

#[test]
fn info_and_render_name_what_the_import_left_out() -> Check {
    let xd = file("notes", "design.xd", &with_unknown_layers())?;
    let out = cli(&["info".as_ref(), xd.as_os_str(), "--json".as_ref()])?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let info: Value = serde_json::from_slice(&out.stdout)?;
    let notes = info["notes"].to_string();
    assert!(notes.contains("widget"), "{notes}");
    // Rendering says it on stderr and still writes the picture.
    let png = xd.with_extension("png");
    let out = cli(&["render".as_ref(), xd.as_os_str(), "-o".as_ref(), png.as_os_str()])?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("widget"), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(std::fs::metadata(&png)?.len() > 0);
    Ok(())
}

#[test]
fn run_says_what_the_import_left_out() -> Check {
    let xd = file("run", "design.xd", &with_unknown_layers())?;
    let script = file("run", "steps.json", b"[]")?;
    let out = cli(&["run".as_ref(), script.as_os_str(), "--in".as_ref(), xd.as_os_str()])?;
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("widget"), "{}", String::from_utf8_lossy(&out.stderr));
    Ok(())
}

#[test]
fn corrupt_and_bomb_archives_fail_with_a_message() -> Check {
    for (name, bytes) in [("cut.xd", fixtures::truncated()), ("bomb.xd", fixtures::bomb(24)), ("deep.xd", fixtures::deeply_nested(1000))] {
        let xd = file("hostile", name, &bytes)?;
        let out = cli(&["info".as_ref(), xd.as_os_str()])?;
        assert_eq!(out.status.code(), Some(1), "{name}: a failed run, not a crash: {:?}", out.status);
        assert!(String::from_utf8_lossy(&out.stderr).contains("can't open"), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(())
}
