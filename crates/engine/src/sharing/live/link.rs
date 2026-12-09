//! Links to a place in a file of the account (`docs/server-accounts.md`, "Links to a place in a
//! file"): `link.make` writes one for what is in front of you (the file, a branch, the selected
//! layers or the canvas position), `link.resolve` reads one without opening it, `link.open` opens
//! it. A link names a place and grants nothing: opening it takes a signed-in account that the file
//! is shared with, and the server's admission decides, as for any other way into the file.

use reissbrett_doc::NodeId;

use super::account::Signed;
use super::types::{SessionId, Status};
use super::{CommandSpec, Result, Session, Value, ViewState, bad, json, req_string, spec, string};
use crate::sharing::design_link::{DesignLink, MAX_NODES, looks_like, web_origin};

/// A link whose file is on its way open: what to do once the file, and its branches, are here.
#[derive(Clone, Debug)]
pub(super) struct PendingLink {
    link: DesignLink,
    /// How often this was tried (it is tried when something arrives from the server).
    tries: u32,
}

/// Tries before a link whose branch doesn't show up is given up on.
const MAX_TRIES: u32 = 40;

/// What came of going to a link's place.
enum Went {
    /// There; what of the link wasn't found there.
    Done(Vec<String>),
    /// Not yet: the file or the branch isn't here.
    Wait,
    Failed(String),
}

/// Whether `link` is for the server `signed` is signed in to (a link with no server is).
fn same_server(signed: &Signed, origin: &str) -> bool {
    origin.is_empty() || web_origin(&signed.origin).or_else(|| web_origin(&signed.server)).is_some_and(|o| o == origin)
}

/// Whether `text` is a design link, for the commands that take any link (`collab.join`).
pub(super) fn is_design_link(text: &str) -> bool {
    looks_like(text)
}

fn make(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "link.make";
    let signed = s.signed(CMD)?;
    let origin = web_origin(&signed.origin)
        .or_else(|| web_origin(&signed.server))
        .ok_or_else(|| bad(CMD, "the server's address isn't one a link can name"))?;
    let ds = s.ds()?;
    let (main, branch) = match &ds.branch_of {
        Some((main, id)) => (*main, Some(id.clone())),
        None => (ds.uid, None),
    };
    let file = s.live_of(main).account.clone().ok_or_else(|| {
        bad(CMD, "the open file isn't a file of your account on a server: open one (`account.files.open`) to link to a place in it")
    })?;
    let target = match string(p, "target").map(|t| t.trim().to_lowercase()) {
        Some(t) if ["file", "selection", "view"].contains(&t.as_str()) => t,
        Some(_) => return Err(bad(CMD, "`target` must be file, selection or view")),
        None if ds.selection.is_empty() => "file".to_string(),
        None => "selection".to_string(),
    };
    let mut link = DesignLink::to_file(&origin, &file);
    link.branch = branch;
    link.dev = match p.get("dev") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| bad(CMD, "`dev` must be true or false"))?,
    };
    match target.as_str() {
        "selection" => {
            if ds.selection.is_empty() {
                return Err(bad(CMD, "no layers are selected: select some, or link to the file or the view"));
            }
            if ds.selection.len() > MAX_NODES {
                return Err(bad(CMD, format!("a link names at most {MAX_NODES} layers: select fewer")));
            }
            link.page = Some(ds.page.0);
            link.nodes = ds.selection.iter().map(|n| n.0).collect();
        }
        "view" => {
            link.page = Some(ds.page.0);
            link.view = Some([ds.view.cx, ds.view.cy, ds.view.zoom]);
        }
        _ => {}
    }
    let url = link.url().map_err(|e| bad(CMD, e))?;
    let deep = link.deep_link().map_err(|e| bad(CMD, e))?;
    Ok(json!({
        "link": url,
        "deepLink": deep,
        "target": target,
        "file": link.file,
        "branch": link.branch,
        "page": link.page,
        "nodes": link.nodes,
        "view": link.view,
        "dev": link.dev,
    }))
}

fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "link.resolve";
    let link = DesignLink::parse(&req_string(CMD, p, "link")?).map_err(|e| bad(CMD, e))?;
    let signed = s.live.account.as_ref();
    let open = s.account_session(&link.file).is_some();
    Ok(json!({
        "origin": link.origin,
        "file": link.file,
        "branch": link.branch,
        "page": link.page,
        "nodes": link.nodes,
        "view": link.view,
        "dev": link.dev,
        "signedIn": signed.is_some(),
        "sameServer": signed.is_some_and(|sg| same_server(sg, &link.origin)),
        "open": open,
    }))
}

/// Open the link `text` for command `cmd`: the file (as `account.files.open` does), then the
/// branch, page, layers and position it names once they are here.
pub(super) fn open_text(s: &mut Session, cmd: &str, text: &str) -> Result<Value> {
    let link = DesignLink::parse(text).map_err(|e| bad(cmd, e))?;
    let Ok(signed) = s.signed(cmd) else {
        return Err(bad(cmd, "sign in first: a link opens a file only for an account the file is shared with"));
    };
    if !same_server(&signed, &link.origin) {
        return Err(bad(cmd, "this link is for another server than the one you're signed in to"));
    }
    let mut opened = super::account::join(s, cmd, &link.file)?;
    let session = opened.get("session").and_then(Value::as_u64);
    let dev = link.dev;
    let applied = match session {
        Some(id) => {
            if let Some(l) = s.live.sessions.get_mut(&id) {
                l.pending_link = Some(PendingLink { link, tries: 0 });
            }
            s.live_link_apply(id);
            s.live.sessions.get(&id).is_some_and(|l| l.pending_link.is_none())
        }
        // A file opened from its copy on this computer: it is here already.
        None => match s.tab() {
            Some(uid) => matches!(s.link_go(uid, &link, true, 0), Went::Done(_)),
            None => false,
        },
    };
    if let Some(o) = opened.as_object_mut() {
        o.insert("link".into(), json!({"applied": applied, "pending": !applied, "dev": dev}));
    }
    Ok(opened)
}

fn open(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "link.open";
    let text = req_string(CMD, p, "link")?;
    open_text(s, CMD, &text)
}

impl Session {
    /// Go to the place a pending link of session `id` names, when the file is there (called when
    /// something arrives from the server).
    pub(super) fn live_link_apply(&mut self, id: SessionId) {
        let Some(live) = self.live.sessions.get_mut(&id) else { return };
        let Some(mut pending) = live.pending_link.take() else { return };
        let (ready, uid, known) = (live.status == Status::Live, live.doc_uid, live.shared_branches);
        let Some(uid) = uid.filter(|_| ready) else {
            live.pending_link = Some(pending);
            return;
        };
        match self.link_go(uid, &pending.link, known, pending.tries) {
            Went::Done(notes) if notes.is_empty() => {}
            Went::Done(notes) => self.message = Some(format!("Opened the link; not found in this file: {}", notes.join(", "))),
            Went::Failed(why) => self.message = Some(format!("Couldn't open the link's place: {why}")),
            Went::Wait => {
                pending.tries += 1;
                if let Some(live) = self.live.sessions.get_mut(&id) {
                    live.pending_link = Some(pending);
                }
            }
        }
    }

    /// Show `link`'s place in the file whose main document is `uid`. `branches_known`: the server
    /// has told which branches there are, so a branch missing now is missing.
    fn link_go(&mut self, uid: u64, link: &DesignLink, branches_known: bool, tries: u32) -> Went {
        let Some(mi) = self.docs.iter().position(|d| d.uid == uid) else { return Went::Wait };
        match &link.branch {
            Some(b) => {
                if !self.docs[mi].branches.iter().any(|x| &x.id == b) {
                    return if branches_known || tries >= MAX_TRIES {
                        Went::Failed("the branch in the link isn't in this file (any more)".into())
                    } else {
                        Went::Wait
                    };
                }
                if let Err(e) = crate::branches::open_tab(self, uid, b) {
                    return Went::Failed(e.to_string());
                }
            }
            None => self.active = mi,
        }
        let mut notes = Vec::new();
        if let Some(p) = link.page
            && let Ok(ds) = self.ds_mut()
        {
            if ds.doc.pages.contains(&NodeId(p)) {
                ds.page = NodeId(p);
            } else {
                notes.push("the page".to_string());
            }
        }
        if !link.nodes.is_empty() {
            let present: Vec<NodeId> = match self.doc() {
                Ok(doc) => link.nodes.iter().map(|n| NodeId(*n)).filter(|n| doc.contains(*n)).collect(),
                Err(e) => return Went::Failed(e.to_string()),
            };
            if present.len() < link.nodes.len() {
                notes.push(format!("{} of {} layers", link.nodes.len() - present.len(), link.nodes.len()));
            }
            if !present.is_empty() {
                match crate::cmd::edit::select_and_page(self, present) {
                    Ok(()) => {
                        if link.view.is_none()
                            && let Ok(ds) = self.ds_mut()
                        {
                            let bounds = ds.doc.bounds_of(&ds.selection);
                            if let Some(b) = bounds {
                                ds.view.fit_selection(b, 256.0);
                            }
                        }
                    }
                    Err(e) => notes.push(e.to_string()),
                }
            }
        }
        if let Some([x, y, z]) = link.view
            && let Ok(ds) = self.ds_mut()
        {
            ds.view.cx = x;
            ds.view.cy = y;
            ds.view.zoom = z.clamp(ViewState::MIN_ZOOM, ViewState::MAX_ZOOM);
        }
        if link.dev {
            // The Inspect tab belongs to the window: a script without one only asks for it.
            self.request_ui("panel.inspect", json!({}));
        }
        Went::Done(notes)
    }
}

/// The commands that make, read and open links to a place in a file (`link.*`).
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "link.make",
            "Copy link to a place in the file",
            "{target? (file | selection | view; default: selection when layers are selected, else file), dev? (open with the Inspect tab, for a handoff)} → {link (https://host/?open=…), deepLink (figcraft://open?…), target, file, branch, page, nodes, view, dev}: a link to the open file of your account, to its branch when a branch is shown, and to the selected layers (`selection`) or the canvas position (`view`). The link names ids and carries no token or code: whoever opens it must be signed in to an account the file is shared with. Refused for a server on this computer, for no server file, and past 64 layers",
            false,
            make
        ),
        spec!(
            "link.resolve",
            "Read a link to a place in a file",
            "{link} → {origin, file, branch, page, nodes, view, dev, signedIn, sameServer, open}: what a link names, without opening it or asking the server (read only). A link with a token, code or key in it is refused",
            false,
            resolve
        ),
        spec!(
            "link.open",
            "Open a link to a place in a file",
            "{link} → the file as `account.files.open` answers, plus link: {applied, pending, dev}: opens the file (the server decides whether this account may), then shows the branch, page, layers and canvas position the link names once they arrive (pending until then; a note says what isn't in the file any more). `dev` asks for the Inspect tab, which only a window shows. Needs a signed-in account on the link's server",
            false,
            open
        ),
    ]
}
