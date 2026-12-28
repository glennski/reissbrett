//! Folders of the files on this computer (`folders.*`, RSB-36): app-managed, kept in the
//! preferences. They arrange paths (or whatever key the app lists a file by) and never move,
//! rename or remove anything on disk. The folders of a server account's files are
//! `account.folders.*`; both are the tree of [`reissbrett_collab::folders`].

use std::sync::atomic::{AtomicU64, Ordering};

use reissbrett_collab::folders::{Folder, FolderError, Folders};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::cmd::CommandSpec;
use crate::params::{req_string, string};
use crate::{EngineError, Result, Session, bad, spec};

/// Most pictures a folder shows of what it holds.
pub(crate) const PREVIEWS: usize = 4;

/// Reads the kept folders. A damaged entry reads as no folders, so it never costs the other
/// preferences.
pub(crate) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Folders, D::Error> {
    let mut tree: Folders = serde_json::from_value(Value::deserialize(d)?).unwrap_or_default();
    tree.repair();
    Ok(tree)
}

/// A folder as the commands answer it: how many files and folders are directly in it, and up to
/// [`PREVIEWS`] of its files (`order` sorts them, the first shown first).
pub(crate) fn view(tree: &Folders, folder: &Folder, order: &dyn Fn(&mut Vec<&str>)) -> Value {
    let mut items: Vec<&str> = tree.items(&folder.id).collect();
    order(&mut items);
    json!({
        "id": folder.id,
        "name": folder.name,
        "parent": folder.parent,
        "files": items.len(),
        "folders": tree.children(Some(&folder.id)).count(),
        "previews": items.into_iter().take(PREVIEWS).collect::<Vec<_>>(),
    })
}

/// `parent` or `folder` of a command: a folder's id, or `null` for the top level; `None` when the
/// parameter isn't there.
pub(crate) fn target(cmd: &str, p: &Value, key: &str) -> Result<Option<Option<String>>> {
    match p.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(Some(Some(s.trim().to_string()))),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a folder id, or null for the top level"))),
    }
}

/// Whether `folders.delete` / `account.folders.delete` may move what the folder holds.
pub(crate) fn move_contents(cmd: &str, p: &Value) -> Result<bool> {
    match string(p, "contents").as_deref() {
        None => Ok(false),
        Some("move") => Ok(true),
        Some(_) => Err(bad(cmd, "`contents` can only be \"move\"")),
    }
}

fn refused(cmd: &str, e: &FolderError) -> EngineError {
    bad(cmd, e.to_string())
}

fn now() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// An id no folder of `tree` has.
fn new_id(tree: &Folders) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    loop {
        let id = format!("local-{nanos:x}-{:x}", NEXT.fetch_add(1, Ordering::Relaxed));
        if tree.get(&id).is_none() {
            return id;
        }
    }
}

/// Change the kept tree; the preferences are saved at once.
fn change<R>(s: &mut Session, cmd: &str, f: impl FnOnce(&mut Folders) -> std::result::Result<R, FolderError>) -> Result<R> {
    let done = f(&mut s.prefs.local_folders).map_err(|e| refused(cmd, &e))?;
    s.prefs_unsaved = true;
    Ok(done)
}

fn folder_json(f: &Folder) -> Value {
    json!({"id": f.id, "name": f.name, "parent": f.parent})
}

fn list(s: &mut Session, _p: &Value) -> Result<Value> {
    let tree = &s.prefs.local_folders;
    // The recent files first, newest first; then the rest by name.
    let recent = &s.prefs.recent_files;
    let order = |items: &mut Vec<&str>| items.sort_by_key(|i| (recent.iter().position(|r| r == i).unwrap_or(usize::MAX), i.to_string()));
    Ok(json!({
        "folders": tree.folders.iter().map(|f| view(tree, f, &order)).collect::<Vec<_>>(),
        "items": tree.placed,
    }))
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "folders.create";
    let name = req_string(CMD, p, "name")?;
    let parent = target(CMD, p, "parent")?.flatten();
    let id = new_id(&s.prefs.local_folders);
    let made = change(s, CMD, |t| t.create(&id, &name, parent.as_deref(), now()))?;
    Ok(folder_json(&made))
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "folders.rename";
    let (id, name) = (req_string(CMD, p, "id")?, req_string(CMD, p, "name")?);
    let f = change(s, CMD, |t| t.update(&id, Some(&name), None, now()))?;
    Ok(folder_json(&f))
}

fn move_folder(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "folders.move";
    let id = req_string(CMD, p, "id")?;
    let parent = target(CMD, p, "parent")?.ok_or_else(|| bad(CMD, "give `parent`: a folder id, or null for the top level"))?;
    let f = change(s, CMD, |t| t.update(&id, None, Some(parent.as_deref()), now()))?;
    Ok(folder_json(&f))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "folders.delete";
    let id = req_string(CMD, p, "id")?;
    let with = move_contents(CMD, p)?;
    let (folders, files) = change(s, CMD, |t| t.remove(&id, with))?;
    Ok(json!({"id": id, "removed": true, "movedFolders": folders, "movedFiles": files}))
}

fn assign(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "folders.assign";
    let path = req_string(CMD, p, "path")?;
    let folder = target(CMD, p, "folder")?.ok_or_else(|| bad(CMD, "give `folder`: a folder id, or null for the top level"))?;
    change(s, CMD, |t| t.place(&path, folder.as_deref()))?;
    Ok(json!({"path": path, "folder": folder}))
}

/// The commands for the folders of this computer's files.
pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "folders.list",
            "Folders of the files on this computer",
            "{} → {folders: [{id, name, parent (a folder id, null: the top level), files, folders (how many are directly in it), previews (up to 4 of its files' paths, recently used first)}], items: {path: folder id}}: the app's own folders; a file that isn't in `items` is at the top level. Nothing on disk is moved",
            false,
            list
        ),
        spec!("folders.create", "New folder", "{name, parent? (a folder id; default the top level)} → {id, name, parent}", false, create),
        spec!("folders.rename", "Rename folder", "{id, name} → {id, name, parent}", false, rename),
        spec!(
            "folders.move",
            "Move folder",
            "{id, parent (a folder id, or null for the top level)} → {id, name, parent}: a folder can't go into itself or a folder inside it",
            false,
            move_folder
        ),
        spec!(
            "folders.delete",
            "Delete folder",
            "{id, contents? (\"move\": what it holds goes to the folder above; needed when it isn't empty)} → {id, removed: true, movedFolders, movedFiles}: no file is deleted",
            false,
            delete
        ),
        spec!(
            "folders.assign",
            "Move file to folder",
            "{path (the file's path, as recent files list it), folder (a folder id, or null for the top level)} → {path, folder}: the file itself stays where it is on disk",
            false,
            assign
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_folders_arrange_paths_and_are_kept_with_the_preferences() {
        let mut s = Session::new();
        let apps = s.execute("folders.create", &json!({"name": "Apps"})).unwrap()["id"].clone();
        let mobile = s.execute("folders.create", &json!({"name": "Mobile", "parent": apps})).unwrap()["id"].clone();
        s.execute("folders.assign", &json!({"path": "/tmp/a.figcraft", "folder": mobile})).unwrap();
        assert!(s.prefs_unsaved);
        let e = s.execute("folders.move", &json!({"id": apps, "parent": mobile})).unwrap_err();
        assert!(e.to_string().contains("into itself"), "{e}");
        let e = s.execute("folders.delete", &json!({"id": mobile})).unwrap_err();
        assert!(e.to_string().contains("isn't empty"), "{e}");

        // Over a restart.
        let kept = serde_json::to_value(&s.prefs).unwrap();
        let mut again = Session::new();
        again.prefs = serde_json::from_value(kept).unwrap();
        let listed = again.execute("folders.list", &json!({})).unwrap();
        assert_eq!(listed["items"]["/tmp/a.figcraft"], mobile);
        assert_eq!(listed["folders"][1]["previews"], json!(["/tmp/a.figcraft"]));
        again.execute("folders.delete", &json!({"id": mobile, "contents": "move"})).unwrap();
        assert_eq!(again.execute("folders.list", &json!({})).unwrap()["items"]["/tmp/a.figcraft"], apps);

        // A damaged entry costs the folders only.
        let damaged: crate::Prefs = serde_json::from_value(json!({"theme": "dark", "local_folders": 7})).unwrap();
        assert_eq!((damaged.theme.as_str(), damaged.local_folders), ("dark", Folders::default()));
    }
}
