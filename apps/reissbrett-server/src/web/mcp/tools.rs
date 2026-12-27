//! The tools only this server has: the account's files. They take the place of the standard
//! `open_file` and `save_file` (which name a path: there is no file system here) and
//! `sync_mappings` (a code repository: there is none).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use reissbrett_collab::folders::Folder;
use reissbrett_mcp::{Backend, Extension, ToolResult};
use serde_json::{Value, json};

use super::{AccountFiles, FileRef};
use crate::accounts::Account;

/// What a workspace keeps open for an agent. A file the agent stopped using only costs the server
/// memory (its whole document sits in the server's room while the workspace is joined), and it
/// costs the agent nothing to close it: the next call that names the file joins it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keep {
    /// Most files open at once; opening another closes the one used least recently.
    pub max_open: usize,
    /// A file not used for this long is closed.
    pub leave_after: Duration,
}

impl Default for Keep {
    fn default() -> Self {
        Keep { max_open: 6, leave_after: Duration::from_secs(5 * 60) }
    }
}

/// How long opening a file waits for the live session to be up.
const JOIN: Duration = Duration::from_secs(20);
/// Longest file name taken.
const MAX_NAME: usize = 120;

pub struct AccountTools {
    account: Account,
    files: Arc<dyn AccountFiles>,
    local: SocketAddr,
    hello: String,
    /// The account's files this workspace has open: file id → the engine's document id.
    open: HashMap<String, u64>,
    /// How many of them, for the server's memory report (the map lives on the session's thread).
    open_count: Arc<AtomicUsize>,
    /// When each was last used.
    used: HashMap<String, Instant>,
    keep: Keep,
}

impl AccountTools {
    pub fn new(
        account: Account,
        files: Arc<dyn AccountFiles>,
        local: SocketAddr,
        hello: String,
        open_count: Arc<AtomicUsize>,
        keep: Keep,
    ) -> AccountTools {
        AccountTools { account, files, local, hello, open: HashMap::new(), open_count, used: HashMap::new(), keep }
    }

    /// Close the tab of `document` (the file stays on the server): the session leaves the file's
    /// room, so the server can free what it held for it.
    fn close_document(b: &mut dyn Backend, document: u64) -> Result<bool, String> {
        let docs = run(b, "doc.list", json!({}))?;
        let index = docs
            .as_array()
            .and_then(|d| d.iter().find(|x| x.get("id").and_then(Value::as_u64) == Some(document)))
            .and_then(|x| x.get("index"))
            .cloned();
        let closed = index.is_some();
        if let Some(i) = index {
            run(b, "file.close", json!({"index": i, "force": true}))?;
        }
        Ok(closed)
    }

    /// Close the file `id` (open here) because the agent isn't using it.
    fn let_go(&mut self, b: &mut dyn Backend, id: &str, why: &str) {
        let Some(document) = self.open.remove(id) else { return };
        self.used.remove(id);
        self.counted();
        match Self::close_document(b, document) {
            Ok(_) => log::info!(
                "MCP workspace of account {} closed file {}: {why}",
                self.account.id.get(..8).unwrap_or(&self.account.id),
                id.get(..8).unwrap_or(id)
            ),
            Err(e) => log::warn!("MCP workspace couldn't close file {}: {e}", id.get(..8).unwrap_or(id)),
        }
    }

    /// Close the files not used for [`Keep::leave_after`].
    fn let_go_unused(&mut self, b: &mut dyn Backend) {
        let now = Instant::now();
        // The file used last stays: a call that names no file acts on it.
        let latest = self.open.keys().max_by_key(|id| self.used.get(*id).copied()).cloned();
        let stale: Vec<String> = self
            .open
            .keys()
            .filter(|id| Some(*id) != latest.as_ref())
            .filter(|id| self.used.get(*id).is_none_or(|at| now.duration_since(*at) >= self.keep.leave_after))
            .cloned()
            .collect();
        for id in stale {
            self.let_go(b, &id, "unused for a while; the next call that names it joins it again");
        }
    }

    /// Close the file used least recently while `max_open` or more are open (not `except`).
    fn make_room(&mut self, b: &mut dyn Backend, except: &str) {
        while self.open.len() >= self.keep.max_open.max(1) {
            let oldest = self.open.keys().filter(|id| id.as_str() != except).min_by_key(|id| self.used.get(*id).copied()).cloned();
            let Some(id) = oldest else { break };
            self.let_go(b, &id, "the workspace keeps a few files open; the next call that names it joins it again");
        }
    }

    /// Tell the memory report how many files are open now.
    fn counted(&self) {
        self.open_count.store(self.open.len(), Ordering::Relaxed);
    }

    fn mine(&self) -> Result<Vec<FileRef>, String> {
        self.files.list(&self.account.id)
    }

    fn list(&self) -> Result<ToolResult, String> {
        let tree = self.files.folders(&self.account.id)?;
        let present = self.files.presence(&self.account.id);
        let files: Vec<Value> = self
            .mine()?
            .iter()
            .map(|f| {
                let mut v = file_json(f);
                v["folder"] = json!(tree.folder_of(&f.id));
                v["present"] = json!(present.get(&f.id).map_or(&[][..], Vec::as_slice));
                v
            })
            .collect();
        let folders: Vec<Value> = tree.folders.iter().map(folder_json).collect();
        Ok(ToolResult::json(&json!({"files": files, "folders": folders})))
    }

    fn create_folder(&self, args: &Value) -> Result<ToolResult, String> {
        let parent = folder_arg(args, "parent")?.flatten();
        let made = self.files.create_folder(&self.account.id, string_arg(args, "name")?, parent)?;
        Ok(ToolResult::json(&folder_json(&made)))
    }

    fn update_folder(&self, args: &Value) -> Result<ToolResult, String> {
        let name = args.get("name").map(|_| string_arg(args, "name")).transpose()?;
        let parent = folder_arg(args, "parent")?;
        if name.is_none() && parent.is_none() {
            return Err("give a new `name`, a new `parent`, or both".into());
        }
        let folder = self.files.update_folder(&self.account.id, string_arg(args, "folder")?, name, parent)?;
        Ok(ToolResult::json(&folder_json(&folder)))
    }

    fn delete_folder(&self, args: &Value) -> Result<ToolResult, String> {
        let id = string_arg(args, "folder")?;
        let move_contents = match args.get("contents").and_then(Value::as_str) {
            None | Some("") => false,
            Some("move") => true,
            Some(_) => return Err("`contents` can only be \"move\"".into()),
        };
        let (folders, files) = self.files.remove_folder(&self.account.id, id, move_contents)?;
        Ok(ToolResult::json(&json!({"folder": id, "removed": true, "movedFolders": folders, "movedFiles": files})))
    }

    fn move_file(&self, args: &Value) -> Result<ToolResult, String> {
        let file = self.file_of(string_arg(args, "file")?)?;
        let folder = folder_arg(args, "folder")?.ok_or("`folder` is required: a folder id, or null for the top level")?;
        self.files.place_file(&self.account.id, &file.id, folder)?;
        Ok(ToolResult::json(&json!({"file": file.id, "folder": folder})))
    }

    fn create(&mut self, b: &mut dyn Backend, args: &Value) -> Result<ToolResult, String> {
        let name: String = string_arg(args, "name")?.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
        let name = name.trim();
        if name.is_empty() {
            return Err("`name` is empty".into());
        }
        let folder = folder_arg(args, "folder")?.flatten();
        // Looked for first: a file must not be made and then be somewhere else.
        if let Some(f) = folder
            && self.files.folders(&self.account.id)?.get(f).is_none()
        {
            return Err("there is no such folder".into());
        }
        let file = self.files.create(&self.account.id, name)?;
        if folder.is_some() {
            self.files.place_file(&self.account.id, &file.id, folder)?;
        }
        self.open_file(b, &file)
    }

    fn open(&mut self, b: &mut dyn Backend, args: &Value) -> Result<ToolResult, String> {
        let file = self.file_of(string_arg(args, "file")?)?;
        self.open_file(b, &file)
    }

    /// A link to a place in a file (`https://host/?open=<file>&branch=…&page=…&nodes=…`, from
    /// the Share panel): which file, branch, page, layers and canvas position it names, with the
    /// file opened here when this account may open it. The link grants nothing: a file the account
    /// has no access to is refused like one that isn't there. The branch and layers are for the
    /// next calls (`document` of the answer, the layer ids with `get_node`); nothing is selected or
    /// moved for the agent.
    fn resolve_link(&mut self, b: &mut dyn Backend, args: &Value) -> Result<ToolResult, String> {
        let place = run(b, "link.resolve", json!({"link": string_arg(args, "link")?}))?;
        let id = place.get("file").and_then(Value::as_str).ok_or("the link names no file")?.to_string();
        let file = self.file_of(&id)?;
        let (document, reused) = self.ensure_open(b, &file)?;
        let named = |key: &str| place.get(key).cloned().unwrap_or(Value::Null);
        Ok(ToolResult::json(&json!({
            "file": file_json(&file),
            "document": document,
            "reused": reused,
            "branch": named("branch"),
            "page": named("page"),
            "nodes": named("nodes"),
            "view": named("view"),
            "dev": named("dev"),
        })))
    }

    /// One of the account's files by id. A file that isn't there and one that is someone else's
    /// look the same.
    fn file_of(&self, wanted: &str) -> Result<FileRef, String> {
        self.mine()?.into_iter().find(|f| f.id == wanted).ok_or_else(|| format!("no file `{wanted}` in this account (list_files has them)"))
    }

    /// `file` open in this workspace and in front, joining it first when it isn't open.
    fn open_file(&mut self, b: &mut dyn Backend, file: &FileRef) -> Result<ToolResult, String> {
        let (document, reused) = self.ensure_open(b, file)?;
        let docs = run(b, "doc.list", json!({}))?;
        if let Some(i) =
            docs.as_array().and_then(|d| d.iter().find(|x| x.get("id").and_then(Value::as_u64) == Some(document))).and_then(|x| x.get("index"))
        {
            run(b, "doc.switch", json!({"index": i}))?;
        }
        Ok(ToolResult::json(&json!({"file": file_json(file), "document": document, "live": true, "reused": reused})))
    }

    /// The engine's document for `file`: the one already open here, or a new live join. The file in
    /// front changes only when a join makes a new one.
    fn ensure_open(&mut self, b: &mut dyn Backend, file: &FileRef) -> Result<(u64, bool), String> {
        if let Some(&document) = self.open.get(&file.id) {
            let docs = run(b, "doc.list", json!({}))?;
            if docs.as_array().is_some_and(|d| d.iter().any(|x| x.get("id").and_then(Value::as_u64) == Some(document))) {
                self.used.insert(file.id.clone(), Instant::now());
                return Ok((document, true));
            }
            self.open.remove(&file.id);
            self.counted();
        }
        self.make_room(b, &file.id);
        let document = self.join(b, file)?;
        self.open.insert(file.id.clone(), document);
        self.used.insert(file.id.clone(), Instant::now());
        self.counted();
        Ok((document, false))
    }

    /// Join `file` (one of the account's) and wait until it is live in this session: its document.
    fn join(&self, b: &mut dyn Backend, file: &FileRef) -> Result<u64, String> {
        let link = self.files.link(&self.account, &file.id, self.local, &self.hello)?;
        let joined = run(b, "collab.join", json!({"link": link}))?;
        let session = joined.get("session").and_then(Value::as_u64).ok_or("the join didn't start")?;
        let started = Instant::now();
        loop {
            let peers = run(b, "collab.peers", json!({}))?;
            let mine = peers
                .get("sessions")
                .and_then(Value::as_array)
                .and_then(|s| s.iter().find(|x| x.get("session").and_then(Value::as_u64) == Some(session)));
            match mine.and_then(|s| s.get("status").and_then(Value::as_str)) {
                Some("live") => break,
                Some("failed") => {
                    let why = mine.and_then(|s| s.get("reason")).and_then(Value::as_str).unwrap_or("the server refused");
                    return Err(format!("couldn't open `{}`: {why}", file.name));
                }
                _ if started.elapsed() > JOIN => return Err(format!("couldn't open `{}` in time: try again", file.name)),
                _ => std::thread::sleep(Duration::from_millis(25)),
            }
        }
        let docs = run(b, "doc.list", json!({}))?;
        let front = docs.as_array().and_then(|d| d.iter().find(|x| x.get("active").and_then(Value::as_bool) == Some(true)));
        front.and_then(|d| d.get("id")).and_then(Value::as_u64).ok_or_else(|| "the opened file has no document".to_string())
    }

    /// Leave `file` and close its tab here; the file itself is untouched on the server.
    fn close(&mut self, b: &mut dyn Backend, args: &Value) -> Result<ToolResult, String> {
        let file = self.file_of(string_arg(args, "file")?)?;
        let Some(document) = self.open.remove(&file.id) else {
            return Ok(ToolResult::json(&json!({"file": file_json(&file), "closed": false, "reason": "it wasn't open"})));
        };
        self.used.remove(&file.id);
        self.counted();
        let closed = Self::close_document(b, document)?;
        Ok(ToolResult::json(&json!({"file": file_json(&file), "closed": closed})))
    }

    /// What this workspace holds: the account and the files it has open.
    fn status(&mut self, b: &mut dyn Backend) -> Result<ToolResult, String> {
        let docs = run(b, "doc.list", json!({}))?;
        let docs = docs.as_array().cloned().unwrap_or_default();
        // A file whose tab is gone is no longer open.
        self.open.retain(|_, d| docs.iter().any(|x| x.get("id").and_then(Value::as_u64) == Some(*d)));
        self.counted();
        let names: HashMap<String, String> = self.mine()?.into_iter().map(|f| (f.id, f.name)).collect();
        let mut open: Vec<Value> = self
            .open
            .iter()
            .map(|(file, document)| {
                let front = docs
                    .iter()
                    .any(|x| x.get("id").and_then(Value::as_u64) == Some(*document) && x.get("active").and_then(Value::as_bool) == Some(true));
                json!({"file": file, "name": names.get(file), "document": document, "live": true, "front": front})
            })
            .collect();
        open.sort_by_key(|o| o["file"].as_str().unwrap_or_default().to_string());
        Ok(ToolResult::json(&json!({"account": self.account.name, "open": open})))
    }
}

fn file_json(f: &FileRef) -> Value {
    json!({"id": f.id, "name": f.name, "bytes": f.bytes, "updated": f.updated})
}

fn folder_json(f: &Folder) -> Value {
    json!({"id": f.id, "name": f.name, "parent": f.parent})
}

/// A folder argument: `None` when it isn't given, `Some(None)` for `null` (the top level).
fn folder_arg<'a>(args: &'a Value, key: &str) -> Result<Option<Option<&'a str>>, String> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(Some(s))),
        Some(_) => Err(format!("`{key}` must be a folder id, or null for the top level")),
    }
}

fn string_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).ok_or_else(|| format!("`{key}` is required (a string)"))
}

/// A command, as the engine runs it.
fn run(b: &mut dyn Backend, command: &str, params: Value) -> Result<Value, String> {
    b.call("engine.execute", json!({"command": command, "params": params}))
}

fn definition(name: &str, title: &str, description: &str, properties: Value, required: &[&str], read_only: bool) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": {"type": "object", "properties": properties, "required": required},
        "annotations": {"title": title, "readOnlyHint": read_only, "destructiveHint": false, "openWorldHint": false},
    })
}

impl Extension for AccountTools {
    fn tools(&self) -> Vec<Value> {
        vec![
            definition(
                "list_files",
                "List files",
                "The files in the signed-in account and its folders: {files: [{id, name, bytes, updated, folder, present: [{name, color, agent, you, editing}]}], folders: [{id, name, parent}]} (`folder` and `parent` are folder ids; null: the top level; `present`: who is in the file right now, idle sessions left out). Open a file with open_file.",
                json!({}),
                &[],
                true,
            ),
            definition(
                "create_file",
                "Create file",
                "Make a new, empty file in the account and open it (like open_file). The people who have the file open see it appear.",
                json!({"name": {"type": "string", "description": "The file's name"}, "folder": {"type": ["string", "null"], "description": "The folder to make it in (an id from list_files); default the top level"}}),
                &["name"],
                false,
            ),
            definition(
                "create_folder",
                "Create folder",
                "Make a folder in the account: {id, name, parent}. Folders are the account's own way of arranging its file list; they change no file and no one's access.",
                json!({"name": {"type": "string", "description": "The folder's name"}, "parent": {"type": ["string", "null"], "description": "The folder it goes in; default the top level"}}),
                &["name"],
                false,
            ),
            definition(
                "update_folder",
                "Rename or move folder",
                "Give a folder a new name, move it into another folder (`parent`: its id, or null for the top level), or both. A folder can't be moved into itself or a folder inside it.",
                json!({"folder": {"type": "string", "description": "A folder id from list_files"}, "name": {"type": "string"}, "parent": {"type": ["string", "null"]}}),
                &["folder"],
                false,
            ),
            definition(
                "delete_folder",
                "Delete folder",
                "Remove a folder. One that holds something is refused unless `contents` is \"move\": its folders and files then go to the folder above. No file is ever deleted.",
                json!({"folder": {"type": "string", "description": "A folder id from list_files"}, "contents": {"type": "string", "enum": ["move"]}}),
                &["folder"],
                false,
            ),
            definition(
                "move_file",
                "Move file to folder",
                "Put one of the account's files into a folder (`folder`: its id, or null for the top level). The file keeps its id, links and who has access.",
                json!({"file": {"type": "string", "description": "A file id from list_files"}, "folder": {"type": ["string", "null"]}}),
                &["file", "folder"],
                false,
            ),
            definition(
                "open_file",
                "Open file",
                "Open one of the account's files (an `id` from list_files) as the file in front. It is a live session: whoever has it open in the browser sees your edits as you make them, and you see theirs. Returns the file and its `document` id for the tools that take one. There are no paths on this server: files are saved as you edit, and exports (export, screenshot) come back as data.",
                json!({"file": {"type": "string", "description": "A file id from list_files"}}),
                &["file"],
                false,
            ),
            definition(
                "resolve_link",
                "Open a link to a place in a file",
                "Read a link to a place in a file (https://host/?open=<file>&branch=…&page=…&nodes=…, from the Share panel's Copy link) and open its file here. Returns {file, document, branch, page, nodes, view, dev}: the branch id (absent: the main file), the page's layer id, the layers' ids, the canvas position [x, y, zoom] and whether it was made for developers. It selects nothing: read the layers with get_node. The link carries no access: a file this account can't open is refused as if it didn't exist.",
                json!({"link": {"type": "string", "description": "The link as copied"}}),
                &["link"],
                false,
            ),
            definition(
                "close_file",
                "Close file",
                "Leave one of the account's files this workspace has open and close its tab here. The file stays as it is on the server. Files stay open between calls on their own: close one only to let go of it.",
                json!({"file": {"type": "string", "description": "A file id from list_files"}}),
                &["file"],
                false,
            ),
            definition(
                "workspace_status",
                "Workspace status",
                "Which account this is and which files this workspace has open ({account, open: [{file, name, document, live, front}]}). The workspace belongs to your app, not to one connection: it keeps a few files open across calls and reconnects (the one you used longest ago is closed when another is opened, and a file you haven't used for five minutes is closed to spare the server), and a call that names a closed file joins it again, so nothing is lost: only the selection and the undo history of that file's tab go. The workspace itself ends after half an hour idle. Read this when a call says a file isn't open.",
                json!({}),
                &[],
                true,
            ),
        ]
    }

    fn removed(&self) -> &[&'static str] {
        &["save_file", "sync_mappings"]
    }

    fn housekeeping(&mut self, backend: &mut dyn Backend) {
        self.let_go_unused(backend);
    }

    /// What the read-only development profile (`/mcp/dev`) keeps of these: listing the files and
    /// saying what is open. Opening, making and closing files are left out.
    fn read_only_tools(&self) -> &[&'static str] {
        &["list_files", "workspace_status"]
    }

    fn call(&mut self, backend: &mut dyn Backend, name: &str, args: &Value) -> ToolResult {
        let r = match name {
            "list_files" => self.list(),
            "create_file" => self.create(backend, args),
            "create_folder" => self.create_folder(args),
            "update_folder" => self.update_folder(args),
            "delete_folder" => self.delete_folder(args),
            "move_file" => self.move_file(args),
            "open_file" => self.open(backend, args),
            "resolve_link" => self.resolve_link(backend, args),
            "close_file" => self.close(backend, args),
            "workspace_status" => self.status(backend),
            other => Err(format!("unknown tool `{other}`")),
        };
        r.unwrap_or_else(ToolResult::error)
    }

    fn file_schema(&self) -> Option<Value> {
        Some(
            json!({"type": "string", "description": "The account's file to act on: an `id` from list_files. The server opens it when it isn't open (live, as open_file does) and acts on it whether or not it is in front. Name it in every call: it needs no earlier open_file, and it works the same after a reconnect. Use this in place of `document`"}),
        )
    }

    fn document_of(&mut self, backend: &mut dyn Backend, file: &str) -> Result<Value, String> {
        let file = self.file_of(file)?;
        let (document, _) = self.ensure_open(backend, &file)?;
        Ok(json!(document))
    }

    fn instructions(&self) -> String {
        "This is Reißbrett on a server, signed in as one account: you can reach only that account's files (list_files, open_file, \
         create_file; changes are live for everyone who has the file open and are saved as you make them). Pass `file` (an id from \
         list_files) to any tool that acts on a file: it opens the file when needed, so it works after a reconnect too (workspace_status \
         shows what is open; the workspace belongs to your app, not to one connection). There is no file system: \
         anything that names a path is refused, and exports come back as data (screenshot, export without a path). Network and \
         other sessions are off."
            .into()
    }
}
