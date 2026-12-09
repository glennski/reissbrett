//! Who has access to a file of the account (`docs/server-accounts.md`, "Sharing a file with
//! people"): the owner, the accounts the owner gave a role (view, comment, edit) and the
//! invitations that wait for an email address. The server decides everything (the owner alone
//! changes anything, the owner can't be removed, a role is enforced where the file is opened);
//! these commands only ask it, so a script, an agent and the Share dialog do the same.
//!
//! This server sends no email. An invitation is a record that the account with that address finds
//! the first time it asks for its files or opens the file; the answers say `mailDelivery: false`
//! and every invitation has `delivery: "not_configured"`, and the Share dialog says so.

use super::account::valid_id;
use super::types::{AccessReq, FilesReply, FilesReq};
use super::{CommandSpec, EngineError, Result, Session, Value, bad, get, json, req_string, spec, string};

/// The most addresses one `account.access.invite` takes.
pub const MAX_INVITES: usize = 20;

/// The roles a person can be given (the owner is the account the file belongs to).
pub const ROLES: [&str; 3] = ["view", "comment", "edit"];

/// Whether `s` can be an email address to invite: one `@` between a local part and a domain with
/// a dot, no spaces or control characters, at most 254 characters. The server has the last word
/// (an address no account has still waits); this is what is checked before anything is sent.
pub fn valid_email(s: &str) -> bool {
    let s = s.trim();
    let Some((local, domain)) = s.split_once('@') else { return false };
    s.len() <= 254
        && !local.is_empty()
        && !domain.contains('@')
        && domain.len() >= 3
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// The addresses in `typed`, separated by commas, semicolons or white space: each trimmed and
/// lower-cased, none twice, empty ones left out.
pub fn split_emails(typed: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in typed.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let email = part.trim().to_lowercase();
        if !email.is_empty() && !out.contains(&email) {
            out.push(email);
        }
    }
    out
}

impl AccessReq {
    /// The file this request is about.
    pub fn file(&self) -> &str {
        match self {
            AccessReq::List { id }
            | AccessReq::Invite { id, .. }
            | AccessReq::Resend { id, .. }
            | AccessReq::Revoke { id, .. }
            | AccessReq::SetRole { id, .. }
            | AccessReq::SetInvitationRole { id, .. }
            | AccessReq::Remove { id, .. } => id,
        }
    }

    /// The HTTP request of the server's JSON API this stands for: the method, the path after
    /// `/api/v1` and the JSON body, if there is one. Every id in the path was checked
    /// ([`valid_id`]) before the request was made, so none can bend the path.
    pub fn http(&self) -> (&'static str, String, Option<Value>) {
        let file = self.file();
        match self {
            AccessReq::List { .. } => ("GET", format!("/files/{file}/access"), None),
            AccessReq::Invite { email, role, .. } => ("POST", format!("/files/{file}/invitations"), Some(json!({"email": email, "role": role}))),
            AccessReq::Resend { invitation, .. } => ("POST", format!("/files/{file}/invitations/{invitation}/resend"), Some(json!({}))),
            AccessReq::Revoke { invitation, .. } => ("DELETE", format!("/files/{file}/invitations/{invitation}"), None),
            AccessReq::SetRole { account, role, .. } => ("PATCH", format!("/files/{file}/members/{account}"), Some(json!({"role": role}))),
            AccessReq::SetInvitationRole { invitation, role, .. } => {
                ("PATCH", format!("/files/{file}/invitations/{invitation}"), Some(json!({"role": role})))
            }
            AccessReq::Remove { account, .. } => ("DELETE", format!("/files/{file}/members/{account}"), None),
        }
    }

    /// The reply to this request from the body the server answered with (empty or `null` for what
    /// was taken away).
    pub fn reply(body: &str) -> std::result::Result<FilesReply, String> {
        if body.trim().is_empty() {
            return Ok(FilesReply::Access(Value::Null));
        }
        serde_json::from_str::<Value>(body).map(FilesReply::Access).map_err(|_| "the server's answer about who has access couldn't be read".into())
    }
}

/// A name or address as shown: no control characters, at most 256 characters.
fn clean(s: &str) -> String {
    s.trim().chars().filter(|c| !c.is_control()).take(256).collect()
}

/// A line of text from the server's JSON.
fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).map(clean).unwrap_or_default()
}

/// The server's access list as these commands answer it (camel case, text cleaned).
fn access_json(v: &Value) -> Value {
    let people: Vec<Value> = v
        .get("people")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|p| {
                    let mut one = json!({
                        "account": text(p, "account"),
                        "name": text(p, "name"),
                        "role": text(p, "role"),
                        "you": p.get("you").and_then(Value::as_bool).unwrap_or(false),
                    });
                    if let (Some(email), Some(o)) = (p.get("email").and_then(Value::as_str), one.as_object_mut()) {
                        o.insert("email".into(), json!(clean(email)));
                    }
                    one
                })
                .collect()
        })
        .unwrap_or_default();
    let invitations: Vec<Value> = v.get("invitations").and_then(Value::as_array).map(|a| a.iter().map(invitation_json).collect()).unwrap_or_default();
    json!({
        "file": text(v, "file"),
        "role": text(v, "role"),
        "canManage": v.get("can_manage").and_then(Value::as_bool).unwrap_or(false),
        "people": people,
        "invitations": invitations,
        "mailDelivery": v.get("mail_delivery").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn invitation_json(i: &Value) -> Value {
    json!({
        "id": text(i, "id"),
        "email": text(i, "email"),
        "role": text(i, "role"),
        "created": i.get("created").and_then(Value::as_u64).unwrap_or(0),
        "expires": i.get("expires").and_then(Value::as_u64).unwrap_or(0),
        "state": text(i, "state"),
        "delivery": text(i, "delivery"),
        "resent": i.get("resent").and_then(Value::as_u64).unwrap_or(0),
    })
}

impl Session {
    /// The file `cmd` is about: its `id`, else the file of the account that is open.
    fn access_file(&self, cmd: &str, p: &Value) -> Result<String> {
        self.signed(cmd)?;
        let id = match string(p, "id") {
            Some(id) => id.trim().to_string(),
            None => {
                self.live().account.clone().ok_or_else(|| bad(cmd, "no file of your account is open: give the file's `id` (`account.files.list`)"))?
            }
        };
        if valid_id(&id) { Ok(id) } else { Err(bad(cmd, "`id` must be the id of one of your files (`account.files.list`)")) }
    }

    /// Ask the server `req`; its JSON answer.
    fn access_ask(&mut self, req: AccessReq) -> Result<Value> {
        match self.account_ask(FilesReq::Access(req))? {
            FilesReply::Access(v) => Ok(v),
            _ => Err(EngineError::Other("the server answered something else".into())),
        }
    }
}

/// A role the person can be given.
fn role_of(cmd: &str, p: &Value) -> Result<String> {
    let role = req_string(cmd, p, "role")?.trim().to_lowercase();
    if ROLES.contains(&role.as_str()) { Ok(role) } else { Err(bad(cmd, "`role` must be view, comment or edit")) }
}

/// An id of a person or an invitation, as the server makes them.
fn id_param(cmd: &str, p: &Value, key: &str) -> Result<String> {
    let id = req_string(cmd, p, key)?.trim().to_string();
    if valid_id(&id) { Ok(id) } else { Err(bad(cmd, format!("`{key}` isn't an id from `account.access.list`"))) }
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.access.list";
    let id = s.access_file(CMD, p)?;
    Ok(access_json(&s.access_ask(AccessReq::List { id })?))
}

fn invite(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.access.invite";
    let id = s.access_file(CMD, p)?;
    let role = role_of(CMD, p)?;
    let mut emails: Vec<String> = match get(p, "emails") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).flat_map(split_emails).collect(),
        Some(_) => return Err(bad(CMD, "`emails` must be a list of addresses")),
        None => Vec::new(),
    };
    if let Some(one) = string(p, "email") {
        emails.extend(split_emails(&one));
    }
    emails.dedup();
    if emails.is_empty() {
        return Err(bad(CMD, "give an address in `email`, or several in `emails`"));
    }
    if emails.len() > MAX_INVITES {
        return Err(bad(CMD, format!("invite at most {MAX_INVITES} addresses at a time")));
    }
    if let Some(wrong) = emails.iter().find(|e| !valid_email(e)) {
        // Nothing is sent when any address is wrong: say which.
        return Err(bad(CMD, format!("`{}` isn't an email address", clean(wrong))));
    }
    let (mut invited, mut failed) = (Vec::new(), Vec::new());
    for email in emails {
        match s.access_ask(AccessReq::Invite { id: id.clone(), email: email.clone(), role: role.clone() }) {
            Ok(v) => invited.push(invitation_json(&v)),
            // Not an answer yet: the command runs again when it arrives.
            Err(EngineError::Waiting) => return Err(EngineError::Waiting),
            Err(e) => failed.push(json!({"email": email, "reason": clean(&e.to_string())})),
        }
    }
    // Whether anything was delivered: nothing is, by email; the invitation waits for the account.
    Ok(json!({"file": id, "invited": invited, "failed": failed, "delivered": false}))
}

fn resend(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.access.resend";
    let id = s.access_file(CMD, p)?;
    let invitation = id_param(CMD, p, "invitation")?;
    Ok(invitation_json(&s.access_ask(AccessReq::Resend { id, invitation })?))
}

fn revoke(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.access.revoke";
    let id = s.access_file(CMD, p)?;
    let invitation = id_param(CMD, p, "invitation")?;
    s.access_ask(AccessReq::Revoke { id: id.clone(), invitation: invitation.clone() })?;
    Ok(json!({"file": id, "invitation": invitation, "revoked": true}))
}

fn set_role(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.access.setRole";
    let id = s.access_file(CMD, p)?;
    let role = role_of(CMD, p)?;
    match (string(p, "account"), string(p, "invitation")) {
        (Some(_), Some(_)) => Err(bad(CMD, "give `account` or `invitation`, not both")),
        (Some(_), None) => {
            let account = id_param(CMD, p, "account")?;
            s.access_ask(AccessReq::SetRole { id: id.clone(), account: account.clone(), role: role.clone() })?;
            Ok(json!({"file": id, "account": account, "role": role}))
        }
        (None, Some(_)) => {
            let invitation = id_param(CMD, p, "invitation")?;
            Ok(invitation_json(&s.access_ask(AccessReq::SetInvitationRole { id, invitation, role })?))
        }
        (None, None) => Err(bad(CMD, "give the `account` (or the `invitation`) whose role changes")),
    }
}

fn remove(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "account.access.remove";
    let id = s.access_file(CMD, p)?;
    let account = id_param(CMD, p, "account")?;
    s.access_ask(AccessReq::Remove { id: id.clone(), account: account.clone() })?;
    Ok(json!({"file": id, "account": account, "removed": true}))
}

/// The commands that show and change who has access (`account.access.*`).
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "account.access.list",
            "Who has access to a file",
            "{id? (a file of your account; default: the open one)} → {file, role (yours: owner|edit|comment|view), canManage, people: [{account, name, email? (the owner sees addresses), role, you}], invitations: [{id, email, role, created, expires, state: pending|expired, delivery: not_configured, resent}], mailDelivery}: the owner, the accounts that were given a role and, for the owner, the invitations still waiting. Asks the server; changes nothing",
            false,
            list
        ),
        spec!(
            "account.access.invite",
            "Invite people by email",
            "{id? (default: the open file), email? | emails? (addresses; commas separate several), role (view|comment|edit)} → {file, invited: [invitation], failed: [{email, reason}], delivered: false}: records an invitation per address on the server (owner only). This server sends no email: the invitation is accepted when the account with that address next asks for its files or opens the file, and `delivered` says so. An address already invited, or with access, is refused",
            false,
            invite
        ),
        spec!(
            "account.access.resend",
            "Send an invitation again",
            "{id? (default: the open file), invitation (from `account.access.list`)} → invitation: renews it for another 14 days (an expired one counts again). No email is sent",
            false,
            resend
        ),
        spec!(
            "account.access.revoke",
            "Revoke an invitation",
            "{id? (default: the open file), invitation} → {file, invitation, revoked: true}: the address can no longer accept it. People who already accepted keep their access: `account.access.remove` takes that away",
            false,
            revoke
        ),
        spec!(
            "account.access.setRole",
            "Change a role",
            "{id? (default: the open file), account | invitation, role (view|comment|edit)}: another role for someone who has access (they are cut off within seconds and open the file again with the new role) or for a pending invitation. The owner's role can't be changed",
            false,
            set_role
        ),
        spec!(
            "account.access.remove",
            "Remove access",
            "{id? (default: the open file), account} → {file, account, removed: true}: takes the account's access away (open sessions end within seconds); a person can remove themselves. The owner can't be removed. A pending invitation is revoked with `account.access.revoke`",
            false,
            remove
        ),
    ]
}
