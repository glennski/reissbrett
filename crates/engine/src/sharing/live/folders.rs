//! Folders of the server account's files (`account.folders.*`, `account.files.move`, RSB-36). The
//! server keeps the tree (`docs/server-accounts.md`, "Folders") and checks every change; here is
//! what it said last, which the list of files shows each file's folder from and the desktop app
//! keeps for when the server can't be asked.

use reissbrett_collab::folders::{Folder, Folders};
use serde_json::{Value, json};

use super::account::valid_id;
use super::types::{FilesReply, FilesReq};
use super::{CommandSpec, EngineError, Result, Session, bad, req_string, spec};
use crate::folders::{move_contents, target, view};

impl FilesReq {
    /// The HTTP request of the server's JSON API a folder request stands for: the method, the path
    /// after `/api/v1` and the JSON body, if there is one (`None`: not a folder request). Every id
    /// in a path was checked ([`valid_id`]) before the request was made.
    pub fn folder_http(&self) -> Option<(&'static str, String, Option<Value>)> {
        Some(match self {
            FilesReq::Folders => ("GET", "/folders".to_string(), None),
            FilesReq::FolderCreate { name, parent } => ("POST", "/folders".to_string(), Some(json!({"name": name, "parent": parent}))),
            FilesReq::FolderUpdate { id, name, parent } => {
                let mut body = serde_json::Map::new();
                if let Some(n) = name {
                    body.insert("name".into(), json!(n));
                }
                if let Some(p) = parent {
                    body.insert("parent".into(), json!(p));
                }
                ("PATCH", format!("/folders/{id}"), Some(Value::Object(body)))
            }
            FilesReq::FolderRemove { id, move_contents } => {
                ("DELETE", format!("/folders/{id}{}", if *move_contents { "?contents=move" } else { "" }), None)
            }
            FilesReq::Move { file, folder } => ("PATCH", format!("/files/{file}"), Some(json!({"folder": folder}))),
            _ => return None,
        })
    }

    /// The reply to a folder request from the body of the server's successful answer.
    pub fn folder_reply(&self, body: &str) -> std::result::Result<FilesReply, String> {
        const BAD: &str = "the server's answer about folders couldn't be read";
        match self {
            FilesReq::Folders => folder_tree(body).map(|t| FilesReply::Folders(Some(t))),
            FilesReq::FolderCreate { .. } | FilesReq::FolderUpdate { .. } => {
                serde_json::from_str::<Folder>(body).map(FilesReply::Folder).map_err(|_| BAD.to_string())
            }
            _ => Ok(FilesReply::Done),
        }
    }
}

/// The answer to `GET /folders`, made sound.
pub fn folder_tree(body: &str) -> std::result::Result<Folders, String> {
    let mut tree: Folders = serde_json::from_str(body).map_err(|_| "the server's folders couldn't be read")?;
    tree.repair();
    tree.folders.retain(|f| valid_id(&f.id));
    tree.repair();
    Ok(tree)
}

impl Session {
    /// The account's folders as the server last said (`None`: not asked yet, or it has none).
    pub fn account_folders(&self) -> Option<&Folders> {
        self.live.account.as_ref()?.folders.as_ref()
    }

    /// The folders of the account as the commands answer them, each with what it holds; its
    /// previews are file ids, the last changed first.
    pub(super) fn account_folder_views(&self) -> Option<Vec<Value>> {
        let a = self.live.account.as_ref()?;
        let tree = a.folders.as_ref()?;
        let files = a.files.as_deref().unwrap_or_default();
        let order = |items: &mut Vec<&str>| items.sort_by_key(|i| std::cmp::Reverse(files.iter().find(|f| f.id == *i).map_or(0, |f| f.updated)));
        Some(tree.folders.iter().map(|f| view(tree, f, &order)).collect())
    }

    /// Take what the server just did into the tree kept here.
    fn folders_changed(&mut self, change: impl FnOnce(&mut Folders)) {
        if let Some(tree) = self.live.account.as_mut().map(|a| a.folders.get_or_insert_with(Folders::default)) {
            change(tree);
        }
        self.unified_list_changed();
    }
}

/// A folder id given to a command.
fn folder_id(cmd: &str, id: &str) -> Result<String> {
    let id = id.trim();
    if !valid_id(id) {
        return Err(bad(cmd, "`id` must be the id of one of your folders (`account.folders.list`)"));
    }
    Ok(id.to_string())
}

fn folder_target(cmd: &str, p: &Value, key: &str) -> Result<Option<Option<String>>> {
    let t = target(cmd, p, key)?;
    if let Some(Some(id)) = &t {
        folder_id(cmd, id)?;
    }
    Ok(t)
}

fn unexpected() -> EngineError {
    EngineError::Other("the server answered something else".into())
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.folders.list";
    s.signed(CMD)?;
    let refresh = match p.get("refresh") {
        None => true,
        Some(v) => v.as_bool().ok_or_else(|| bad(CMD, "`refresh` must be true or false"))?,
    };
    if refresh {
        match s.account_ask(FilesReq::Folders) {
            Ok(FilesReply::Folders(tree)) => {
                if let Some(a) = s.live.account.as_mut() {
                    a.folders = tree;
                }
                s.unified_list_changed();
            }
            Ok(_) => return Err(unexpected()),
            // The server can't be reached: the folders kept from earlier are what there is.
            Err(_) if s.account().is_some_and(|a| a.desktop && a.offline && a.folders.is_some()) => {}
            Err(e) => return Err(e),
        }
    }
    let views = s.account_folder_views();
    Ok(json!({"supported": views.is_some(), "folders": views.unwrap_or_default()}))
}

/// Ask for a folder to be made or changed, and take the answer into the tree.
fn ask_folder(s: &mut Session, req: FilesReq) -> Result<Value> {
    let FilesReply::Folder(made) = s.account_ask(req)? else { return Err(unexpected()) };
    let answer = json!({"id": made.id, "name": made.name, "parent": made.parent});
    s.folders_changed(|t| {
        t.folders.retain(|f| f.id != made.id);
        t.folders.push(made);
        t.repair();
    });
    Ok(answer)
}

fn create(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.folders.create";
    s.signed(CMD)?;
    let name = reissbrett_collab::folders::clean_name(&req_string(CMD, p, "name")?);
    if name.is_empty() {
        return Err(bad(CMD, "give the folder a `name`"));
    }
    let parent = folder_target(CMD, p, "parent")?.flatten();
    ask_folder(s, FilesReq::FolderCreate { name, parent })
}

fn rename(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.folders.rename";
    s.signed(CMD)?;
    let id = folder_id(CMD, &req_string(CMD, p, "id")?)?;
    let name = reissbrett_collab::folders::clean_name(&req_string(CMD, p, "name")?);
    if name.is_empty() {
        return Err(bad(CMD, "give the folder a `name`"));
    }
    ask_folder(s, FilesReq::FolderUpdate { id, name: Some(name), parent: None })
}

fn move_folder(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.folders.move";
    s.signed(CMD)?;
    let id = folder_id(CMD, &req_string(CMD, p, "id")?)?;
    let parent = folder_target(CMD, p, "parent")?.ok_or_else(|| bad(CMD, "give `parent`: a folder id, or null for the top level"))?;
    ask_folder(s, FilesReq::FolderUpdate { id, name: None, parent: Some(parent) })
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.folders.delete";
    s.signed(CMD)?;
    let id = folder_id(CMD, &req_string(CMD, p, "id")?)?;
    let with = move_contents(CMD, p)?;
    s.account_ask(FilesReq::FolderRemove { id: id.clone(), move_contents: with })?;
    s.folders_changed(|t| {
        // What the server did, done here; a tree that is behind it is set right at the next list.
        let _ = t.remove(&id, true);
    });
    Ok(json!({"id": id, "removed": true}))
}

fn move_file(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.files.move";
    s.signed(CMD)?;
    let file = req_string(CMD, p, "id")?.trim().to_string();
    if !valid_id(&file) {
        return Err(bad(CMD, "`id` must be the id of one of your files (`account.files.list`)"));
    }
    if s.unified() && s.live.unified.is_draft(&file) {
        return Err(bad(CMD, "this file isn't on the server yet: move it once it has been uploaded"));
    }
    let folder = folder_target(CMD, p, "folder")?.ok_or_else(|| bad(CMD, "give `folder`: a folder id, or null for the top level"))?;
    s.place_account_file(&file, folder.as_deref())?;
    Ok(json!({"id": file, "folder": folder}))
}

impl Session {
    /// Move the account's file `file` into `folder` on the server, and here.
    pub(super) fn place_account_file(&mut self, file: &str, folder: Option<&str>) -> Result<()> {
        self.account_ask(FilesReq::Move { file: file.to_string(), folder: folder.map(str::to_string) })?;
        self.folders_changed(|t| match folder {
            Some(f) => {
                t.placed.insert(file.to_string(), f.to_string());
            }
            None => {
                t.placed.remove(file);
            }
        });
        Ok(())
    }
}

pub(super) fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "account.folders.list",
            "Folders of your account's files",
            "{refresh? (default true; false: no network, the folders as they were last asked)} → {supported (false: not asked yet, or the server keeps no folders), folders: [{id, name, parent (a folder id, null: the top level), files, folders (how many are directly in it), previews (up to 4 of its files' ids, the last changed first)}]}. Which folder a file is in is `folder` in `account.files.list`",
            false,
            list
        ),
        spec!(
            "account.folders.create",
            "New folder in your account",
            "{name, parent? (a folder id; default the top level)} → {id, name, parent}",
            false,
            create
        ),
        spec!("account.folders.rename", "Rename folder in your account", "{id, name} → {id, name, parent}", false, rename),
        spec!(
            "account.folders.move",
            "Move folder in your account",
            "{id, parent (a folder id, or null for the top level)} → {id, name, parent}: a folder can't go into itself or a folder inside it",
            false,
            move_folder
        ),
        spec!(
            "account.folders.delete",
            "Delete folder from your account",
            "{id, contents? (\"move\": what it holds goes to the folder above; needed when it isn't empty)} → {id, removed: true}: no file is deleted",
            false,
            delete
        ),
        spec!(
            "account.files.move",
            "Move file to folder",
            "{id (a file, from `account.files.list`), folder (a folder id, or null for the top level)} → {id, folder}: the file keeps its id, links and who has access; the folders are yours alone",
            false,
            move_file
        ),
    ]
}
