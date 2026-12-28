//! `/mcp`: MCP over HTTP (the Streamable HTTP transport, JSON responses only).
//!
//! Every request carries a bearer access token with scope `mcp`; the tools act on that token's
//! account, never on another's. What an agent has open lives in a *workspace*, one for each
//! account and app (OAuth client): a headless engine session on a thread of its own (the engine
//! isn't `Send`), run through [`reissbrett_mcp::Server`]. It does not belong to a connection: a
//! client that sends `initialize` again, leaves out `Mcp-Session-Id`, sends one the server doesn't
//! know or ends its "session" with `DELETE` finds the same workspace and its open files. Many
//! clients do one of these on every call, so nothing may hang on the header. The workspace has no
//! file system at all: [`Roots`] with no folder refuse every path, and the one network it may reach
//! is this server, to join the account's files, so people in the browser see what the agent does
//! as it happens. A workspace ends after it has been idle for half an hour (the files stay as they
//! are on the server), when a newer one of the account's apps takes its place, or when the person
//! ends the app's access.
//!
//! `/mcp/dev` is the same server as a read-only development profile (RSB-165): a token with the
//! scope `mcp.dev` (or `mcp`) reaches it, its workspace offers only the tools that read a design
//! (`reissbrett_mcp::Profile::DevRead`), and the session joins the files with a viewer's hello, so
//! the file refuses an edit whatever a tool would try. Its workspace is kept apart from the app's
//! editing one. `/mcp` takes `mcp` only: a token made for reading cannot edit.

mod tools;

use std::collections::{BTreeMap, HashMap};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reissbrett_collab::folders::{Folder, FolderError, Folders};
use reissbrett_collab::presence::Present;
use reissbrett_collab_net::hub::HttpResponse;
use reissbrett_engine::file_access::Roots;
use reissbrett_mcp::{Headless, Profile, SUPPORTED_VERSIONS, Server};
use serde_json::{Value, json};

use self::tools::AccountTools;
pub use self::tools::Keep;
use super::{Ctx, Req};
use crate::accounts::{Account, Accounts, Granted, random_id};
use crate::store::{AccountError, AccountFile, SharedStore, hash, now};

/// A file of an account, as the agent sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRef {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    /// Seconds since 1970.
    pub updated: u64,
}

/// The account's files, which the MCP tools act on. Whatever answers it must keep an account to
/// its own files: `list` and `create` name the account, and the link `link` makes is how the
/// agent is admitted, so the store's own check is the second line behind this one.
pub trait AccountFiles: Send + Sync + 'static {
    /// The files `account` (an id) owns.
    fn list(&self, account: &str) -> Result<Vec<FileRef>, String>;

    /// A new, empty file for `account`.
    fn create(&self, account: &str, name: &str) -> Result<FileRef, String>;

    /// `account`'s folders and which of its files is in which.
    fn folders(&self, _account: &str) -> Result<Folders, String> {
        Ok(Folders::default())
    }

    /// Who is in `account`'s files right now.
    fn presence(&self, _account: &str) -> BTreeMap<String, Vec<Present>> {
        BTreeMap::new()
    }

    /// A new folder of `account` in `parent` (`None`: the top level).
    fn create_folder(&self, _account: &str, _name: &str, _parent: Option<&str>) -> Result<Folder, String> {
        Err(NO_FOLDERS.into())
    }

    /// Rename folder `id` of `account`, move it (`Some(None)`: to the top level), or both.
    fn update_folder(&self, _account: &str, _id: &str, _name: Option<&str>, _parent: Option<Option<&str>>) -> Result<Folder, String> {
        Err(NO_FOLDERS.into())
    }

    /// Remove folder `id`; one that holds something only with `move_contents`: the folders and
    /// files moved to the folder above.
    fn remove_folder(&self, _account: &str, _id: &str, _move_contents: bool) -> Result<(usize, usize), String> {
        Err(NO_FOLDERS.into())
    }

    /// Put `file` into `folder` (`None`: the top level).
    fn place_file(&self, _account: &str, _file: &str, _folder: Option<&str>) -> Result<(), String> {
        Err(NO_FOLDERS.into())
    }

    /// The `ws://` invite `account` joins its own file `file` with from this process, where the
    /// server listens at `local`; `hello` is the session's own hello token (`fca_…`, see
    /// [`Accounts::agent_token`]), good again at each reconnect (a link's token can't carry the
    /// `acct.` prefix, so the hub takes this kind of token without it). `file` was checked against
    /// [`AccountFiles::list`].
    fn link(&self, account: &Account, file: &str, local: SocketAddr, hello: &str) -> Result<String, String>;
}

const NO_FOLDERS: &str = "this server keeps no folders";

/// A refusal of the store as an agent reads it (`what` is what was missing).
fn said(e: AccountError, what: &str) -> String {
    match e {
        AccountError::Missing => format!("there is no such {what}"),
        AccountError::Limit(m) | AccountError::Refused(m) | AccountError::Forbidden(m) | AccountError::Duplicate(m) => m,
        AccountError::NotEmpty { folders, files } => FolderError::NotEmpty { folders, files }.to_string(),
    }
}

/// The account files of the server's own store: the same files the web API lists, and the join
/// links its hub admits (`acct.` hellos).
pub struct StoreFiles(SharedStore);

impl StoreFiles {
    pub fn new(store: SharedStore) -> StoreFiles {
        StoreFiles(store)
    }
}

impl From<AccountFile> for FileRef {
    fn from(f: AccountFile) -> FileRef {
        FileRef { id: f.id, name: f.name, bytes: f.bytes, updated: f.updated }
    }
}

impl AccountFiles for StoreFiles {
    fn list(&self, account: &str) -> Result<Vec<FileRef>, String> {
        Ok(self.0.with(|s| s.account_files(account)).into_iter().map(FileRef::from).collect())
    }

    fn create(&self, account: &str, name: &str) -> Result<FileRef, String> {
        self.0.with(|s| s.create_account_file(account, name)).map(FileRef::from).map_err(|e| said(e, "file"))
    }

    fn folders(&self, account: &str) -> Result<Folders, String> {
        self.0.with(|s| s.account_folders(account))
    }

    fn presence(&self, account: &str) -> BTreeMap<String, Vec<Present>> {
        self.0.with(|s| s.account_presence(account, std::time::Instant::now()))
    }

    fn create_folder(&self, account: &str, name: &str, parent: Option<&str>) -> Result<Folder, String> {
        self.0.with(|s| s.create_folder(account, name, parent)).map_err(|e| said(e, "folder"))
    }

    fn update_folder(&self, account: &str, id: &str, name: Option<&str>, parent: Option<Option<&str>>) -> Result<Folder, String> {
        self.0.with(|s| s.update_folder(account, id, name, parent)).map_err(|e| said(e, "folder"))
    }

    fn remove_folder(&self, account: &str, id: &str, move_contents: bool) -> Result<(usize, usize), String> {
        self.0.with(|s| s.remove_folder(account, id, move_contents)).map_err(|e| said(e, "folder"))
    }

    fn place_file(&self, account: &str, file: &str, folder: Option<&str>) -> Result<(), String> {
        self.0.with(|s| s.place_file(account, file, folder)).map_err(|e| said(e, "file"))
    }

    fn link(&self, account: &Account, file: &str, local: SocketAddr, hello: &str) -> Result<String, String> {
        // The hub checks the file's owner again when it admits the hello.
        if !self.list(&account.id)?.iter().any(|f| f.id == file) {
            return Err(format!("no file `{file}` in this account"));
        }
        Ok(format!("ws://{local}/?file={file}&token={hello}"))
    }
}

/// No files: a server whose files aren't tied to accounts has nothing for an agent to open.
pub struct NoFiles;

impl AccountFiles for NoFiles {
    fn list(&self, _: &str) -> Result<Vec<FileRef>, String> {
        Ok(Vec::new())
    }

    fn create(&self, _: &str, _: &str) -> Result<FileRef, String> {
        Err("this server doesn't keep files for accounts".into())
    }

    fn link(&self, _: &Account, _: &str, _: SocketAddr, _: &str) -> Result<String, String> {
        Err("this server doesn't keep files for accounts".into())
    }
}

/// Most workspaces one account holds (a new one makes the least recently used go), and in all.
const PER_ACCOUNT: usize = 4;
const IN_ALL: usize = 64;
/// A workspace with no request for this long ends.
const IDLE: u64 = 30 * 60;
/// How often a workspace looks for files its agent stopped using.
const HOUSEKEEPING: Duration = Duration::from_secs(20);
/// Longest a request waits for its answer.
const ANSWER: Duration = Duration::from_secs(120);
/// Requests one token may make in a minute.
const PER_MINUTE: u32 = 240;
/// Largest answer sent (a screenshot or an export is the largest thing there is).
const MAX_ANSWER: usize = 24 << 20;

/// One request for a session's thread, and where its answer goes.
struct Job {
    line: String,
    answer: Sender<Option<String>>,
}

/// One workspace: what an account's app has open.
struct Entry {
    account: String,
    /// The OAuth client (the app) it belongs to.
    client: String,
    /// What its access token hangs on ([`Granted::family`]): the workspace ends with it.
    origin: String,
    jobs: Sender<Job>,
    last: u64,
    /// The read-only development profile (`/mcp/dev`), kept apart from the app's editing workspace.
    dev: bool,
    /// How many files the session has open (kept by its thread, read by the memory report).
    open: Arc<AtomicUsize>,
}

/// What the memory report says about one workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceStat {
    /// The first characters of its account's id.
    pub account: String,
    pub dev: bool,
    pub open_files: usize,
    /// Seconds since its last request.
    pub idle_secs: u64,
}

/// The workspaces, the files they act on and how often each token asks.
pub struct Mcp {
    workspaces: Mutex<Vec<Entry>>,
    rate: Mutex<HashMap<String, (u64, u32)>>,
    files: Arc<dyn AccountFiles>,
    /// Where the server listens, as this machine reaches it (`None`: no workspaces start).
    local: Option<SocketAddr>,
    /// What a workspace keeps open for an agent.
    keep: Keep,
    /// The server is short of memory (see [`crate::memory::Level`]): no new workspace starts.
    short_of_memory: AtomicBool,
}

impl Default for Mcp {
    fn default() -> Self {
        Mcp {
            workspaces: Mutex::new(Vec::new()),
            rate: Mutex::new(HashMap::new()),
            files: Arc::new(NoFiles),
            local: None,
            keep: Keep::default(),
            short_of_memory: AtomicBool::new(false),
        }
    }
}

/// A short, harmless handle for the log: the first characters of an id.
fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

impl Mcp {
    /// Act on `files`, joining them at `local`.
    pub fn serving(files: Arc<dyn AccountFiles>, local: SocketAddr) -> Mcp {
        Mcp { files, local: Some(local), ..Mcp::default() }
    }

    /// Keep this much open for an agent (see [`Keep`]).
    pub fn keeping(mut self, keep: Keep) -> Mcp {
        self.keep = keep;
        self
    }

    /// The server is short of memory (`on`): no new workspace starts until it isn't.
    pub fn set_short_of_memory(&self, on: bool) {
        self.short_of_memory.store(on, Ordering::Relaxed);
    }

    /// End the workspace nobody has asked anything of for the longest, to give its memory back (its
    /// agent's next call starts a new one and opens its files again). Returns whether there was one.
    pub fn shed_idlest(&self) -> bool {
        let mut g = self.workspaces.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(i) = g.iter().enumerate().min_by_key(|(_, e)| e.last).map(|(i, _)| i) else { return false };
        log::warn!("MCP workspace of account {} ended: the server is short of memory", short(&g[i].account));
        g.remove(i);
        true
    }

    /// End the workspaces `account` has through `client`.
    pub fn close_client(&self, account: &str, client: &str) {
        self.workspaces.lock().unwrap_or_else(PoisonError::into_inner).retain(|e| !(e.account == account && e.client == client));
    }

    /// End the workspaces whose access has ended (signed out, the app's access removed, the
    /// password changed, the account gone): their threads, and the files they have open, go with
    /// them.
    pub fn end_revoked(&self, accounts: &Accounts, at: u64) {
        let mut g = self.workspaces.lock().unwrap_or_else(PoisonError::into_inner);
        g.retain(|e| {
            let live = accounts.origin_account(&e.origin, at).as_deref() == Some(e.account.as_str());
            if !live {
                log::info!("MCP workspace of account {} ended: its access ended", short(&e.account));
            }
            live
        });
    }

    /// Workspaces open now.
    pub fn open_sessions(&self) -> usize {
        self.workspaces.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// Each workspace's open files and idle time, at second `at`.
    pub fn workspaces(&self, at: u64) -> Vec<WorkspaceStat> {
        let g = self.workspaces.lock().unwrap_or_else(PoisonError::into_inner);
        g.iter()
            .map(|e| WorkspaceStat {
                account: short(&e.account).to_string(),
                dev: e.dev,
                open_files: e.open.load(Ordering::Relaxed),
                idle_secs: at.saturating_sub(e.last),
            })
            .collect()
    }

    /// Whether the token `key` (a hash) may make another request this minute.
    fn allow(&self, key: &str, at: u64) -> bool {
        let mut m = self.rate.lock().unwrap_or_else(PoisonError::into_inner);
        if m.len() > 10_000 {
            m.retain(|_, (since, _)| at.saturating_sub(*since) < 60);
        }
        let e = m.entry(key.to_string()).or_insert((at, 0));
        if at.saturating_sub(e.0) >= 60 {
            *e = (at, 0);
        }
        e.1 += 1;
        e.1 <= PER_MINUTE
    }

    /// End the workspace of `account` and `client` that `jobs` belongs to (its thread has stopped).
    fn drop_dead(&self, account: &str, client: &str, dev: bool) {
        self.workspaces.lock().unwrap_or_else(PoisonError::into_inner).retain(|e| !(e.account == account && e.client == client && e.dev == dev));
    }

    /// Where requests for the workspace of `granted`'s account and app go: the one it has, or a new
    /// one. `display` names its agent (a new workspace only); the flag says it is new.
    fn workspace(&self, accounts: &Accounts, granted: &Granted, display: &str, dev: bool, at: u64) -> Result<(Sender<Job>, bool), HttpResponse> {
        let who = &granted.account;
        let Some(local) = self.local else { return Err(HttpResponse::text(503, "MCP isn't set up on this server\n")) };
        let mut g = self.workspaces.lock().unwrap_or_else(PoisonError::into_inner);
        g.retain(|e| {
            let fresh = at.saturating_sub(e.last) < IDLE;
            if !fresh {
                log::info!("MCP workspace of account {} ended: idle", short(&e.account));
            }
            fresh
        });
        if let Some(e) = g.iter_mut().find(|e| e.account == who.id && e.client == granted.client && e.dev == dev) {
            if e.origin == granted.family {
                e.last = at;
                return Ok((e.jobs.clone(), false));
            }
            // The person allowed the app again: what it holds hangs on the old access.
            let (account, client) = (e.account.clone(), e.client.clone());
            g.retain(|e| !(e.account == account && e.client == client));
        }
        // Short of memory: nothing new starts (and no workspace ends to make room for it).
        if self.short_of_memory.load(Ordering::Relaxed) {
            return Err(HttpResponse::text(503, "the server is short of memory; try again in a minute\n"));
        }
        // The account's least recently used workspace makes room for a new one.
        while g.iter().filter(|e| e.account == who.id).count() >= PER_ACCOUNT {
            let Some(oldest) = g.iter().enumerate().filter(|(_, e)| e.account == who.id).min_by_key(|(_, e)| e.last).map(|(i, _)| i) else { break };
            log::info!("MCP workspace of account {} ended: the account's limit of {PER_ACCOUNT}", short(&who.id));
            g.remove(oldest);
        }
        if g.len() >= IN_ALL {
            return Err(HttpResponse::text(503, "too many MCP workspaces on this server; try again later\n"));
        }
        let (jobs, inbox) = channel();
        // The development profile's hello admits the session to the file as a viewer.
        let hello = accounts.agent_token_for(who, &granted.family, dev, at).map_err(|e| {
            log::error!("can't make a hello token: {e}");
            HttpResponse::text(500, "can't start a session\n")
        })?;
        let open = Arc::new(AtomicUsize::new(0));
        let env = Env {
            account: who.clone(),
            files: self.files.clone(),
            local,
            hello,
            agent: format!("{display} (for {})", who.name),
            dev,
            open: open.clone(),
            keep: self.keep,
        };
        std::thread::Builder::new().name("reissbrett-mcp-session".into()).spawn(move || run_session(&inbox, &env)).map_err(|e| {
            log::error!("can't start an MCP session: {e}");
            HttpResponse::text(500, "can't start a session\n")
        })?;
        log::info!("MCP workspace started for account {} (app {})", short(&who.id), short(&granted.client));
        g.push(Entry {
            account: who.id.clone(),
            client: granted.client.clone(),
            origin: granted.family.clone(),
            jobs: jobs.clone(),
            last: at,
            dev,
            open,
        });
        Ok((jobs, true))
    }
}

/// What a session's thread works with.
struct Env {
    account: Account,
    files: Arc<dyn AccountFiles>,
    local: SocketAddr,
    /// What its files' links say hello with.
    hello: String,
    /// The name its cursor and comments carry.
    agent: String,
    /// The read-only development profile.
    dev: bool,
    /// Where the session says how many files it has open.
    open: Arc<AtomicUsize>,
    keep: Keep,
}

/// The session's thread: the engine session lives here and answers one request at a time until
/// nobody asks for [`IDLE`] seconds or the sessions list lets go of it.
fn run_session(inbox: &Receiver<Job>, env: &Env) {
    let roots = Roots::new(&[], &[]).map(|r| r.with_allowed_servers(vec![format!("ws://{}/", env.local)]));
    let Ok(roots) = roots else { return };
    let tools = AccountTools::new(env.account.clone(), env.files.clone(), env.local, env.hello.clone(), env.open.clone(), env.keep);
    let profile = if env.dev { Profile::DevRead } else { Profile::Full };
    // The files this session joins are joined by an AI agent: people in them see it as one.
    reissbrett_collab::message::set_agent_client(true);
    let mut server = Server::new(Box::new(Headless::new())).with_roots(Some(roots)).with_extension(Box::new(tools)).with_profile(profile);
    let name = json!({"command": "pref.userName", "params": {"name": env.agent.chars().take(64).collect::<String>()}});
    let _ = server.backend().call("engine.execute", name);
    let mut last = std::time::Instant::now();
    loop {
        match inbox.recv_timeout(HOUSEKEEPING) {
            Ok(job) => {
                let _ = job.answer.send(server.handle_line(&job.line));
                last = std::time::Instant::now();
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if last.elapsed() >= Duration::from_secs(IDLE) {
                    break;
                }
                // Files the agent stopped using are closed, so the server frees their rooms.
                server.housekeeping();
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Why a request got no answer from its workspace.
enum Unanswered {
    /// The workspace's thread has stopped.
    Ended,
    Slow,
}

/// Run `line` on a workspace's thread.
fn ask(jobs: &Sender<Job>, line: String) -> Result<Option<String>, Unanswered> {
    let (answer, reply) = channel();
    if jobs.send(Job { line, answer }).is_err() {
        return Err(Unanswered::Ended);
    }
    reply.recv_timeout(ANSWER).map_err(|e| match e {
        std::sync::mpsc::RecvTimeoutError::Timeout => Unanswered::Slow,
        std::sync::mpsc::RecvTimeoutError::Disconnected => Unanswered::Ended,
    })
}

/// The path of the read-only development profile.
pub const DEV_PATH: &str = "/mcp/dev";

pub fn handle(cx: &Ctx, req: &Req) -> Option<HttpResponse> {
    let dev = match req.http.path.as_str() {
        "/mcp" => false,
        DEV_PATH => true,
        _ => return None,
    };
    Some(match req.http.method.as_str() {
        "POST" => post(cx, req, dev),
        "DELETE" => delete(cx, req, dev),
        // There is no stream the server starts. A client that opens with `GET` (to listen) and has
        // no token yet is told how to sign in, as one that opens with `POST` is; with a token it
        // is told there is nothing to listen to.
        "GET" => authenticate(cx, req, dev).err().unwrap_or_else(not_a_stream),
        _ => not_a_stream(),
    })
}

fn not_a_stream() -> HttpResponse {
    HttpResponse::text(405, "this MCP endpoint answers POST (and DELETE to end a session)\n").with("Allow", "POST, DELETE")
}

/// A JSON-RPC error answer outside any request.
fn rpc_error(status: u16, code: i64, message: &str) -> HttpResponse {
    let body = json!({"jsonrpc": "2.0", "id": null, "error": {"code": code, "message": message}});
    HttpResponse::new(status, "application/json", body.to_string())
}

/// A browser says which site made a request: one that isn't this server's is a page trying to
/// reach an agent endpoint through the person's browser (DNS rebinding included).
fn wrong_origin(cx: &Ctx, req: &Req) -> bool {
    req.http.header("origin").is_some_and(|o| o.trim() != cx.oauth.origin.base(req.http))
}

/// The bearer token's owner, or the answer that tells the client how to sign in.
fn authenticate(cx: &Ctx, req: &Req, dev: bool) -> Result<Granted, HttpResponse> {
    let suffix = if dev { DEV_PATH } else { "" };
    let metadata = format!("{}/.well-known/oauth-protected-resource{suffix}", cx.oauth.origin.base(req.http));
    let challenge = |error: &str| {
        let code = if error.is_empty() { String::new() } else { format!("error=\"{error}\", ") };
        format!("Bearer {code}resource_metadata=\"{metadata}\"")
    };
    let presented = req.http.header("authorization").and_then(|h| {
        let (scheme, token) = h.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
    });
    let Some(token) = presented else {
        log::debug!("MCP {} without a token: answered 401 with the sign-in pointer", req.http.method);
        return Err(HttpResponse::text(401, "sign in with OAuth: see the WWW-Authenticate header\n").with("WWW-Authenticate", &challenge("")));
    };
    let Some(granted) = cx.accounts.access_scoped(token, now()) else {
        log::info!("event=mcp_token_refused reason=unknown_or_expired");
        return Err(HttpResponse::text(401, "the token is wrong, ran out or was revoked\n").with("WWW-Authenticate", &challenge("invalid_token")));
    };
    // The development endpoint takes `mcp.dev`, or `mcp`, which is more; the editing one takes
    // `mcp` only, so a token made for reading can't edit.
    let (allowed, needed) = if dev { (granted.allows("mcp.dev") || granted.allows("mcp"), "mcp.dev") } else { (granted.allows("mcp"), "mcp") };
    if !allowed {
        log::info!("event=mcp_token_refused reason=scope client={}", short(&granted.client));
        let header = format!("Bearer error=\"insufficient_scope\", scope=\"{needed}\", resource_metadata=\"{metadata}\"");
        return Err(HttpResponse::text(403, &format!("the token doesn't have the scope {needed}\n")).with("WWW-Authenticate", &header));
    }
    Ok(granted)
}

/// The checks every request passes before its body is looked at.
fn admit(cx: &Ctx, req: &Req, dev: bool) -> Result<Granted, HttpResponse> {
    if wrong_origin(cx, req) {
        return Err(HttpResponse::text(403, "this endpoint isn't for web pages\n"));
    }
    let granted = authenticate(cx, req, dev)?;
    let token = req.http.header("authorization").and_then(|h| h.split_once(' ')).map_or("", |(_, t)| t.trim());
    if !cx.mcp.allow(&hash(token), now()) {
        return Err(HttpResponse::text(429, "slow down\n").with("Retry-After", "30"));
    }
    Ok(granted)
}

fn accepts_json(accept: Option<&str>) -> bool {
    accept.is_none_or(|a| a.split(',').any(|t| matches!(t.split(';').next().map(str::trim), Some("application/json" | "application/*" | "*/*"))))
}

/// The request's headers, as far as they say what it can be: the answer when it can't be.
fn well_formed(req: &Req) -> Result<(), HttpResponse> {
    if !accepts_json(req.http.header("accept")) {
        return Err(HttpResponse::text(406, "this endpoint answers application/json\n"));
    }
    if !req.http.header("content-type").unwrap_or_default().to_ascii_lowercase().starts_with("application/json") {
        return Err(HttpResponse::text(415, "send application/json\n"));
    }
    match req.http.header("mcp-protocol-version").map(str::trim) {
        Some(v) if !SUPPORTED_VERSIONS.contains(&v) => Err(rpc_error(400, -32600, "unsupported MCP-Protocol-Version")),
        _ => Ok(()),
    }
}

/// Whether `body` is one `initialize` request, and the id it carries.
fn is_initialize(body: &Value) -> bool {
    body.get("method").and_then(Value::as_str) == Some("initialize") && body.get("id").is_some()
}

/// The name a client gives itself at `initialize`.
fn client_title(body: &Value) -> String {
    let info = body.pointer("/params/clientInfo");
    let name = |k: &str| info.and_then(|i| i.get(k)).and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
    name("title").or_else(|| name("name")).unwrap_or("An AI agent").chars().filter(|c| !c.is_control()).take(48).collect()
}

fn post(cx: &Ctx, req: &Req, dev: bool) -> HttpResponse {
    let granted = match admit(cx, req, dev) {
        Ok(g) => g,
        Err(r) => return r,
    };
    if let Err(r) = well_formed(req) {
        return r;
    }
    let Ok(body) = serde_json::from_slice::<Value>(&req.http.body) else { return rpc_error(400, -32700, "the body isn't JSON") };
    let at = now();
    cx.mcp.end_revoked(&cx.accounts, at);
    let initialize = is_initialize(&body);
    if initialize {
        let asked = body.pointer("/params/protocolVersion").and_then(Value::as_str).unwrap_or("none");
        log::info!("event=mcp_initialize client={} app={:?} protocol={asked}", short(&granted.client), client_title(&body));
    }
    let sent = req.http.header("mcp-session-id").map(str::trim).filter(|s| !s.is_empty());
    let display = cx.oauth.registry_name(&granted.client).unwrap_or_else(|| client_title(&body));
    let line = String::from_utf8_lossy(&req.http.body).into_owned();
    // A workspace whose thread stopped (idle, at the same moment) is replaced once.
    let mut said = Err(Unanswered::Ended);
    for _ in 0..2 {
        let (jobs, created) = match cx.mcp.workspace(&cx.accounts, &granted, &display, dev, at) {
            Ok(w) => w,
            Err(r) => return r,
        };
        log::debug!(
            "MCP request from app {}: initialize {initialize}, session header {}, workspace {}",
            short(&granted.client),
            if sent.is_some() { "sent" } else { "missing" },
            if created { "new" } else { "reused" }
        );
        said = ask(&jobs, line.clone());
        if !matches!(said, Err(Unanswered::Ended)) {
            break;
        }
        cx.mcp.drop_dead(&granted.account.id, &granted.client, dev);
    }
    answer(said, initialize, sent, &body)
}

/// The HTTP answer to what a workspace said. The session id is a courtesy to clients that want
/// one: `initialize` makes a new one, any other answer repeats the one the request carried.
fn answer(said: Result<Option<String>, Unanswered>, initialize: bool, sent: Option<&str>, body: &Value) -> HttpResponse {
    let text = match said {
        Ok(s) => s,
        Err(Unanswered::Ended) => return HttpResponse::text(503, "the workspace ended; try again\n"),
        Err(Unanswered::Slow) => {
            return HttpResponse::text(503, "the workspace is still busy with an earlier call; ask workspace_status, then try again\n");
        }
    };
    let Some(text) = text else { return HttpResponse::new(202, "text/plain; charset=utf-8", "") };
    let text = if text.len() > MAX_ANSWER {
        let id = body.get("id").cloned().unwrap_or(Value::Null);
        json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "the answer is too large to send: ask for less"}}).to_string()
    } else {
        text
    };
    let r = HttpResponse::new(200, "application/json", text.clone());
    if initialize && serde_json::from_str::<Value>(&text).is_ok_and(|v| v.get("result").is_some()) {
        return match random_id() {
            Ok(id) => r.with("Mcp-Session-Id", &id),
            Err(_) => r,
        };
    }
    match sent {
        Some(id) => r.with("Mcp-Session-Id", id),
        None => r,
    }
}

/// A client that ends its session lets go of the connection only: the workspace (and the files it
/// has open) stays for the app's next one, until it has been idle.
fn delete(cx: &Ctx, req: &Req, dev: bool) -> HttpResponse {
    match admit(cx, req, dev) {
        Ok(_) => HttpResponse::new(204, "text/plain; charset=utf-8", ""),
        Err(r) => r,
    }
}
