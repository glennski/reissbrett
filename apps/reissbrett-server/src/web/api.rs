//! `/api/v1`: JSON for the web client and the apps (`docs/server-accounts.md`, "JSON API").
//!
//! A request is signed in with the web session's cookie, which every request but a `GET` backs
//! with the `X-CSRF` header (the value `GET /me` gives), or with an access token in
//! `Authorization: Bearer`. `POST /session` and `POST /session/refresh` are the two that need
//! neither: they trade an email and password, or a refresh token, for tokens. Bodies are JSON
//! (`Content-Type: application/json`) and so are answers, errors included:
//! `{"error": "<code>", "message": "<text>"}`.

use reissbrett_collab::folders::FolderError;
use reissbrett_collab::{Change, same_secret};
use reissbrett_collab_net::hub::HttpResponse;
use serde_json::{Value, json};

use super::login::{ACCOUNT_FAILURES, ADDRESS_FAILURES};
use super::util::set_cookie;
use super::{Ctx, Req};
use crate::accounts::{Account, Kind, csrf_of, normal_email};
use crate::store::{AccountError, AccountFile, Store, now};

const PREFIX: &str = "/api/v1";

/// Failed refreshes in a window before an address is turned away (a token is 256 random bits:
/// this only stops a loop of guesses from costing the server).
const REFRESH_FAILURES: u32 = 30;

/// Longest name a client may say it is (`client` of `POST /session`), as the credential keeps it.
const MAX_BODY_NAME: usize = 256;

pub fn handle(cx: &Ctx, req: &Req) -> Option<HttpResponse> {
    let rest = req.http.path.strip_prefix(PREFIX)?;
    if !rest.is_empty() && !rest.starts_with('/') {
        return None;
    }
    Some(route(cx, req, rest.trim_matches('/')))
}

/// An error answer.
pub(super) fn fail(status: u16, code: &str, message: &str) -> HttpResponse {
    answer(status, &json!({"error": code, "message": message}))
}

/// A JSON answer.
pub(super) fn answer(status: u16, body: &Value) -> HttpResponse {
    HttpResponse::new(status, "application/json", body.to_string())
}

fn no_content() -> HttpResponse {
    HttpResponse::new(204, "application/json", Vec::new())
}

/// Who is asking, and how.
pub(super) struct Asker {
    pub(super) account: Account,
    /// The web session's token or the access token presented.
    token: String,
    /// It came with the session cookie (not a bearer token).
    cookie: bool,
}

fn route(cx: &Ctx, req: &Req, path: &str) -> HttpResponse {
    let segments: Vec<&str> = if path.is_empty() { Vec::new() } else { path.split('/').collect() };
    let method = req.http.method.as_str();
    // The two requests that sign in.
    match (method, segments.as_slice()) {
        ("POST", ["session"]) => return sign_in(cx, req),
        ("POST", ["session", "refresh"]) => return refresh(cx, req),
        _ => {}
    }
    // Everything else is the account's own; what is no route at all is told before who asks.
    let known = matches!(
        segments.as_slice(),
        ["me"]
            | ["session"]
            | ["ws-ticket"]
            | ["files"]
            | ["presence"]
            | ["files", _]
            | ["folders"]
            | ["folders", _]
            | ["files", _, "cover"]
            | ["session", "refresh"]
            | ["files", _, "access"]
            | ["files", _, "invitations"]
            | ["files", _, "invitations", _]
            | ["files", _, "invitations", _, "resend"]
            | ["files", _, "members", _]
    );
    if !known {
        return fail(404, "not_found", "There is no such request.");
    }
    // Ending a credential takes whatever scope it has; everything else is the scope `files`.
    let ends = method == "DELETE" && segments.as_slice() == ["session"];
    let who = match authenticate(cx, req, !ends) {
        Ok(a) => a,
        Err(r) => return r,
    };
    match (method, segments.as_slice()) {
        ("GET", ["me"]) => me(cx, &who),
        ("DELETE", ["session"]) => sign_out(cx, &who),
        ("GET", ["ws-ticket"]) => ticket(cx, &who),
        ("GET", ["files"]) => list(cx, &who),
        ("GET", ["presence"]) => presence(cx, &who),
        ("GET", ["files", id, "access"]) => access(cx, &who, id),
        ("POST", ["files", id, "invitations"]) => invite(cx, req, &who, id),
        ("PATCH", ["files", id, "invitations", invitation]) => invitation_role(cx, req, &who, id, invitation),
        ("DELETE", ["files", id, "invitations", invitation]) => revoke(cx, &who, id, invitation),
        ("POST", ["files", id, "invitations", invitation, "resend"]) => resend(cx, &who, id, invitation),
        ("PATCH", ["files", id, "members", member]) => member_role(cx, req, &who, id, member),
        ("DELETE", ["files", id, "members", member]) => remove_member(cx, &who, id, member),
        ("POST", ["files"]) => create(cx, req, &who),
        ("PATCH", ["files", id]) => change(cx, req, &who, id),
        ("GET", ["folders"]) => folders(cx, &who),
        ("POST", ["folders"]) => create_folder(cx, req, &who),
        ("PATCH", ["folders", id]) => update_folder(cx, req, &who, id),
        ("DELETE", ["folders", id]) => remove_folder(cx, req, &who, id),
        ("DELETE", ["files", id]) => remove(cx, &who, id),
        ("GET", ["files", id, "cover"]) => super::covers::get(cx, req, &who, id),
        ("POST", ["files", id, "cover"]) => super::covers::set(cx, req, &who, id),
        _ => fail(405, "method_not_allowed", "That request doesn't take this method.").with("Allow", "GET, POST, PATCH, DELETE"),
    }
}

/// The account the request is from, or the answer that says it isn't. An access token must have
/// the scope `files` when `files` says so (a web session has every scope).
fn authenticate(cx: &Ctx, req: &Req, files: bool) -> Result<Asker, HttpResponse> {
    let http = req.http;
    if let Some(header) = http.header("authorization") {
        let token = header.split_once(' ').filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer")).map(|(_, t)| t.trim());
        let Some((token, granted)) = token.and_then(|t| Some((t, cx.accounts.access_scoped(t, now())?))) else {
            return Err(
                fail(401, "unauthorized", "The access token isn't valid or has expired.").with("WWW-Authenticate", "Bearer error=\"invalid_token\"")
            );
        };
        if files && !granted.allows("files") {
            return Err(fail(403, "insufficient_scope", "The access token doesn't have the scope files.")
                .with("WWW-Authenticate", "Bearer error=\"insufficient_scope\", scope=\"files\""));
        }
        return Ok(Asker { account: granted.account, token: token.to_string(), cookie: false });
    }
    let Some(who) = &req.who else { return Err(fail(401, "unauthorized", "Sign in first.")) };
    // A browser says what started the request: another site's script can't act as the person.
    if http.header("sec-fetch-site").is_some_and(|s| !matches!(s, "same-origin" | "none")) {
        return Err(fail(403, "forbidden", "Requests from another site are refused."));
    }
    if !matches!(http.method.as_str(), "GET" | "HEAD") && !same_secret(&csrf_of(&who.token), http.header("x-csrf").unwrap_or_default()) {
        return Err(fail(403, "csrf", "Send the X-CSRF header with the value GET /api/v1/me gives."));
    }
    Ok(Asker { account: who.account.clone(), token: who.token.clone(), cookie: true })
}

fn account_json(a: &Account) -> Value {
    json!({"id": a.id, "name": a.name, "email": a.email, "admin": a.admin})
}

fn me(cx: &Ctx, who: &Asker) -> HttpResponse {
    // Signing in with the address an invitation names is what accepts it: the page asks who it is first.
    cx.store.with(|s| s.claim_invitations(&who.account));
    let mut body = account_json(&who.account);
    // The page's own requests carry it back as the `X-CSRF` header.
    if who.cookie
        && let Some(o) = body.as_object_mut()
    {
        o.insert("csrf".into(), json!(csrf_of(&who.token)));
    }
    answer(200, &body)
}

/// The JSON a request carries, or the answer that says why not.
pub(super) fn body(req: &Req) -> Result<Value, HttpResponse> {
    let kind = req.http.header("content-type").unwrap_or_default().to_ascii_lowercase();
    if !kind.starts_with("application/json") {
        return Err(fail(415, "unsupported_media_type", "Send JSON (Content-Type: application/json)."));
    }
    match serde_json::from_slice::<Value>(&req.http.body) {
        Ok(v) if v.is_object() => Ok(v),
        _ => Err(fail(400, "bad_request", "The body must be a JSON object.")),
    }
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn sign_in(cx: &Ctx, req: &Req) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let (email, password) = (text(&v, "email"), text(&v, "password"));
    let (ip, acct, at) = (format!("ip:{}", req.http.client), format!("acct:{}", normal_email(email)), now());
    if cx.throttle.blocked(&ip, ADDRESS_FAILURES, at) || cx.throttle.blocked(&acct, ACCOUNT_FAILURES, at) {
        log::info!("event=login_refused ip={} reason=too_many_failures", req.http.client);
        return fail(429, "too_many_attempts", "Too many failed attempts. Wait a few minutes and try again.");
    }
    // A wrong password and an unknown email give the same answer, after the same work.
    let Some(account) = cx.accounts.verify(email, password) else {
        cx.throttle.fail(&ip, at);
        cx.throttle.fail(&acct, at);
        log::info!("event=login_failed ip={}", req.http.client);
        return fail(401, "invalid_credentials", "Wrong email or password.");
    };
    cx.throttle.clear(&acct);
    let client: String = text(&v, "client").chars().take(MAX_BODY_NAME).collect();
    match cx.accounts.issue(&account, &client, at) {
        Ok(pair) => {
            log::info!("event=token_login account={} ip={}", account.id, req.http.client);
            answer(200, &tokens(&pair.access, &pair.refresh, pair.expires_in, Some(&account)))
        }
        Err(e) => {
            log::error!("can't make tokens: {e}");
            fail(500, "server_error", "The server couldn't sign you in. Its log says why.")
        }
    }
}

fn tokens(access: &str, refresh: &str, expires_in: u64, account: Option<&Account>) -> Value {
    let mut v = json!({"access_token": access, "refresh_token": refresh, "token_type": "Bearer", "expires_in": expires_in});
    if let (Some(a), Some(o)) = (account, v.as_object_mut()) {
        o.insert("account".into(), account_json(a));
    }
    v
}

fn refresh(cx: &Ctx, req: &Req) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let (key, at) = (format!("refresh:{}", req.http.client), now());
    if cx.throttle.blocked(&key, REFRESH_FAILURES, at) {
        return fail(429, "too_many_attempts", "Too many failed attempts. Wait a few minutes and try again.");
    }
    match cx.accounts.refresh(text(&v, "refresh_token"), at) {
        Ok(Some(pair)) => answer(200, &tokens(&pair.access, &pair.refresh, pair.expires_in, None)),
        Ok(None) => {
            cx.throttle.fail(&key, at);
            fail(401, "invalid_grant", "The refresh token isn't valid or has been used already: sign in again.")
        }
        Err(e) => {
            log::error!("can't refresh tokens: {e}");
            fail(500, "server_error", "The server couldn't make new tokens. Its log says why.")
        }
    }
}

fn sign_out(cx: &Ctx, who: &Asker) -> HttpResponse {
    cx.accounts.revoke(&who.token, now());
    let done = no_content();
    if who.cookie { done.with("Set-Cookie", &set_cookie(cx, cx.session_cookie(), "", 0, false)) } else { done }
}

fn ticket(cx: &Ctx, who: &Asker) -> HttpResponse {
    let at = now();
    let made = cx
        .accounts
        .origin(&who.token, at)
        .ok_or_else(|| "the credential ended".to_string())
        .and_then(|(account, origin)| cx.accounts.ticket(&account, &origin, at));
    match made {
        Ok(ticket) => answer(200, &json!({"ticket": ticket, "expires_in": Kind::Ticket.life()})),
        Err(e) => {
            log::error!("can't make a ticket: {e}");
            fail(500, "server_error", "The server couldn't make a ticket. Its log says why.")
        }
    }
}

/// The answer to a request about a file that didn't go through.
fn refused(e: AccountError) -> HttpResponse {
    match e {
        AccountError::Missing => fail(404, "not_found", "There is no such file in your account."),
        AccountError::Limit(m) => fail(409, "limit_reached", &m),
        AccountError::Refused(m) => fail(400, "refused", &m),
        AccountError::Forbidden(m) => fail(403, "forbidden", &m),
        AccountError::Duplicate(m) => fail(409, "duplicate", &m),
        AccountError::NotEmpty { folders, files } => answer(
            409,
            &json!({"error": "not_empty", "message": FolderError::NotEmpty { folders, files }.to_string(), "folders": folders, "files": files}),
        ),
    }
}

/// The account's files, including those others gave it a role in; invitations for its address
/// are accepted first, so a file someone invited it to is in the list the first time it asks.
fn list(cx: &Ctx, who: &Asker) -> HttpResponse {
    answer(
        200,
        &json!(cx.store.with(|s| {
            s.claim_invitations(&who.account);
            s.account_files(&who.account.id)
        })),
    )
}

/// `GET /presence`: who is in the account's files right now, all of them in one answer.
fn presence(cx: &Ctx, who: &Asker) -> HttpResponse {
    let files = cx.store.with(|s| s.account_presence(&who.account.id, std::time::Instant::now()));
    answer(200, &json!({"files": files}))
}

fn access(cx: &Ctx, who: &Asker, id: &str) -> HttpResponse {
    match cx.store.with(|s| s.account_access(&who.account, id)) {
        Ok(list) => answer(200, &json!(list)),
        Err(e) => refused(e),
    }
}

/// `POST /files/{id}/invitations` `{email, role}`: the invitation waits for the account with that
/// address; this server sends no email (`mail_delivery` of the access list says so).
fn invite(cx: &Ctx, req: &Req, who: &Asker, id: &str) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match cx.store.with(|s| s.invite_to_file(&who.account, id, text(&v, "email"), text(&v, "role"))) {
        Ok(i) => answer(201, &json!(i)),
        Err(e) => refused(e),
    }
}

fn invitation_role(cx: &Ctx, req: &Req, who: &Asker, id: &str, invitation: &str) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match cx.store.with(|s| s.set_invitation_role(&who.account, id, invitation, text(&v, "role"))) {
        Ok(i) => answer(200, &json!(i)),
        Err(e) => refused(e),
    }
}

fn revoke(cx: &Ctx, who: &Asker, id: &str, invitation: &str) -> HttpResponse {
    match cx.store.with(|s| s.revoke_invitation(&who.account, id, invitation)) {
        Ok(()) => no_content(),
        Err(e) => refused(e),
    }
}

fn resend(cx: &Ctx, who: &Asker, id: &str, invitation: &str) -> HttpResponse {
    match cx.store.with(|s| s.resend_invitation(&who.account, id, invitation)) {
        Ok(i) => answer(200, &json!(i)),
        Err(e) => refused(e),
    }
}

fn member_role(cx: &Ctx, req: &Req, who: &Asker, id: &str, member: &str) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match cx.store.with(|s| s.set_member_role(&who.account, id, member, text(&v, "role"))) {
        Ok(()) => answer(200, &json!({"account": member, "role": text(&v, "role").trim().to_ascii_lowercase()})),
        Err(e) => refused(e),
    }
}

fn remove_member(cx: &Ctx, who: &Asker, id: &str, member: &str) -> HttpResponse {
    match cx.store.with(|s| s.remove_member(&who.account, id, member)) {
        Ok(()) => no_content(),
        Err(e) => refused(e),
    }
}

fn file(f: &AccountFile) -> Value {
    json!(f)
}

/// What a document put in the account is sent as: `message::encode` of its snapshot.
const SNAPSHOT_TYPE: &str = "application/vnd.figcraft.snapshot";

fn create(cx: &Ctx, req: &Req, who: &Asker) -> HttpResponse {
    if req.http.header("content-type").is_some_and(|k| k.to_ascii_lowercase().starts_with(SNAPSHOT_TYPE)) {
        return import(cx, req, who);
    }
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let folder = match folder_field(&v, "folder") {
        Ok(f) => f.flatten(),
        Err(r) => return r,
    };
    let made = cx.store.with(|s| {
        // Looked for first: a file must not be made and then be somewhere else.
        check_folder(s, &who.account.id, folder)?;
        let f = s.create_account_file(&who.account.id, text(&v, "name"))?;
        if folder.is_some() {
            s.place_file(&who.account.id, &f.id, folder)?;
        }
        Ok(f)
    });
    match made {
        Ok(f) => answer(201, &file(&f)),
        Err(e) => refused(e),
    }
}

/// `POST /files?name=…` with a snapshot: a new file that starts as that document, ids and all.
/// The body is read as any client's message is (its size bounded by what the server keeps), and
/// the file is checked as one published to the server is.
fn import(cx: &Ctx, req: &Req, who: &Asker) -> HttpResponse {
    let limit = cx.store.with(|s| usize::try_from(s.max_file_bytes()).unwrap_or(usize::MAX));
    let snapshot = match reissbrett_collab::message::decode::<Vec<Change>>(&req.http.body, limit) {
        Ok(s) => s,
        Err(_) => return fail(400, "bad_request", "The body isn't a document snapshot this server can read."),
    };
    let query = super::util::Pairs::parse(&req.http.query);
    let name = query.get("name").to_string();
    let folder = Some(query.get("folder")).filter(|f| !f.is_empty()).map(str::to_string);
    let made = cx.store.with(|s| {
        check_folder(s, &who.account.id, folder.as_deref())?;
        let f = s.create_account_file_from(&who.account.id, &name, Some(&snapshot))?;
        if folder.is_some() {
            s.place_file(&who.account.id, &f.id, folder.as_deref())?;
        }
        Ok(f)
    });
    match made {
        Ok(f) => answer(201, &file(&f)),
        Err(e) => refused(e),
    }
}

/// `PATCH /files/{id}`: `{name}` renames the file (its owner), `{folder}` (an id, or `null` for
/// the top level) moves it in the asker's own folders.
fn change(cx: &Ctx, req: &Req, who: &Asker, id: &str) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match folder_field(&v, "folder") {
        Err(r) => return r,
        Ok(Some(_)) if v.get("name").is_some() => return fail(400, "bad_request", "Rename or move a file, one at a time."),
        Ok(Some(folder)) => {
            return match cx.store.with(|s| s.place_file(&who.account.id, id, folder)) {
                Ok(()) => answer(200, &json!({"id": id, "folder": folder})),
                Err(e) => refused(e),
            };
        }
        Ok(None) => {}
    }
    match cx.store.with(|s| s.rename_account_file(&who.account.id, id, text(&v, "name"))) {
        Ok(f) => answer(200, &file(&f)),
        Err(e) => refused(e),
    }
}

fn remove(cx: &Ctx, who: &Asker, id: &str) -> HttpResponse {
    match cx.store.with(|s| s.remove_account_file(&who.account.id, id)) {
        Ok(()) => {
            super::covers::forget(cx, &who.account.id, id);
            no_content()
        }
        Err(e) => refused(e),
    }
}

/// The folder a request names under `key`: `None` when it names none, `Some(None)` for `null` (the
/// top level).
fn folder_field<'a>(v: &'a Value, key: &str) -> Result<Option<Option<&'a str>>, HttpResponse> {
    match v.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(Some(s))),
        Some(_) => Err(fail(400, "bad_request", "A folder is its id, or null for the top level.")),
    }
}

fn check_folder(s: &mut Store, account: &str, folder: Option<&str>) -> Result<(), AccountError> {
    match folder {
        Some(f) if s.account_folders(account).map_err(AccountError::Refused)?.get(f).is_none() => {
            Err(AccountError::Refused("there is no such folder".into()))
        }
        _ => Ok(()),
    }
}

/// `GET /folders`: the account's folders and which of its files is in which.
fn folders(cx: &Ctx, who: &Asker) -> HttpResponse {
    let tree = cx.store.with(|s| {
        s.claim_invitations(&who.account);
        s.account_folders(&who.account.id)
    });
    match tree {
        Ok(tree) => answer(200, &json!(tree)),
        Err(why) => fail(500, "server_error", &why),
    }
}

fn create_folder(cx: &Ctx, req: &Req, who: &Asker) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let parent = match folder_field(&v, "parent") {
        Ok(p) => p.flatten(),
        Err(r) => return r,
    };
    match cx.store.with(|s| s.create_folder(&who.account.id, text(&v, "name"), parent)) {
        Ok(f) => answer(201, &json!(f)),
        Err(e) => refused_folder(e),
    }
}

fn update_folder(cx: &Ctx, req: &Req, who: &Asker, id: &str) -> HttpResponse {
    let v = match body(req) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let parent = match folder_field(&v, "parent") {
        Ok(p) => p,
        Err(r) => return r,
    };
    let name = v.get("name").map(|n| n.as_str().unwrap_or_default());
    match cx.store.with(|s| s.update_folder(&who.account.id, id, name, parent)) {
        Ok(f) => answer(200, &json!(f)),
        Err(e) => refused_folder(e),
    }
}

/// `DELETE /folders/{id}`: an empty folder goes; one that holds something only with
/// `?contents=move` (its folders and files go to the folder above). No file is ever deleted.
fn remove_folder(cx: &Ctx, req: &Req, who: &Asker, id: &str) -> HttpResponse {
    let move_contents = match super::util::Pairs::parse(&req.http.query).get("contents") {
        "" => false,
        "move" => true,
        _ => return fail(400, "bad_request", "contents can only be move."),
    };
    match cx.store.with(|s| s.remove_folder(&who.account.id, id, move_contents)) {
        Ok((folders, files)) => answer(200, &json!({"id": id, "removed": true, "movedFolders": folders, "movedFiles": files})),
        Err(e) => refused_folder(e),
    }
}

/// [`refused`] where what is missing is a folder.
fn refused_folder(e: AccountError) -> HttpResponse {
    match e {
        AccountError::Missing => fail(404, "not_found", "There is no such folder."),
        e => refused(e),
    }
}
