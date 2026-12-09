//! Who may open an account's file besides its owner: accounts the owner gave a role (view,
//! comment, edit), and invitations by email address that wait for the account with that address
//! (`docs/server-accounts.md`, "Sharing a file with people").
//!
//! The owner is `meta.account`; there is exactly one, and the owner can be neither removed nor
//! changed, so a file never ends up without one. Roles are enforced where the hub admits a hello
//! ([`Store::admit_account`](super::Store)): the access an admission carries is the role's, so a
//! viewer's edits are refused by the same code that refuses any viewer's, whatever a client's
//! interface offers.
//!
//! There is no mail delivery on this server: an invitation is a record the owner can see, resend
//! (which only extends it) and revoke, and it is accepted by the account whose email address it
//! names the next time that account asks for its files or opens the file. Accounts are made by the
//! server's operator (there is no self-registration), so an address that matches an account's is
//! the one the operator vouched for. Nothing here writes an email address to the log.

use serde::{Deserialize, Serialize};

use super::owned::AccountError;
use super::{Access, Entry, META, Meta, Store, now, token, write_json};
use crate::accounts::{Account, normal_email, valid_email};

/// How long an invitation stays open (seconds): 14 days.
pub const INVITE_LIFE: u64 = 14 * 24 * 3600;

/// Most people (accounts and invitations) one file is shared with.
pub const MAX_PEOPLE: usize = 100;

/// An account the owner gave a role in the file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The account's id.
    pub account: String,
    pub access: Access,
    /// When the role was given (seconds since 1970).
    pub since: u64,
}

/// An invitation for an email address (lower-cased).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    pub id: String,
    pub email: String,
    pub access: Access,
    /// The account that invited (an id).
    pub by: String,
    pub created: u64,
    /// After this time (seconds since 1970) the invitation can't be accepted, only renewed.
    pub expires: u64,
    /// How many times the owner asked to send it again.
    #[serde(default)]
    pub resent: u32,
}

/// One line of "who has access".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    /// The account's id.
    pub account: String,
    pub name: String,
    /// Only the owner of the file sees other people's addresses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    /// `owner`, `edit`, `comment` or `view`.
    pub role: String,
    /// This line is the asker.
    pub you: bool,
}

/// An invitation as the owner sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct InvitationInfo {
    pub id: String,
    pub email: String,
    pub role: String,
    pub created: u64,
    pub expires: u64,
    /// `pending` (waiting for the account) or `expired` (renew it to make it count again).
    pub state: String,
    /// What came of sending it: `not_configured` (this server has no mail delivery, so nothing was
    /// sent: the person finds the file when they sign in with that address).
    pub delivery: String,
    pub resent: u32,
}

/// What the asker may see of a file's access list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AccessList {
    pub file: String,
    /// The asker's role: `owner`, `edit`, `comment` or `view`.
    pub role: String,
    /// The asker may change roles, remove people and invite (only the owner).
    pub can_manage: bool,
    pub people: Vec<Person>,
    /// Only the owner sees invitations.
    pub invitations: Vec<InvitationInfo>,
    /// Whether this server sends invitations by email. It does not: none is sent.
    pub mail_delivery: bool,
}

/// `owner`, `edit`, `comment` or `view`.
pub fn role_id(owner: bool, access: Access) -> &'static str {
    if owner { "owner" } else { access.id() }
}

/// The role an account has in a file: its owner (`true`, full access), or a member.
pub(super) fn role_in(meta: &Meta, account: &str) -> Option<(Access, bool)> {
    if meta.account.as_deref() == Some(account) {
        return Some((Access::Edit, true));
    }
    meta.members.iter().find(|m| m.account == account).map(|m| (m.access, false))
}

fn invitation_info(i: &Invitation, at: u64) -> InvitationInfo {
    InvitationInfo {
        id: i.id.clone(),
        email: i.email.clone(),
        role: i.access.id().to_string(),
        created: i.created,
        expires: i.expires,
        state: if i.expires > at { "pending" } else { "expired" }.to_string(),
        delivery: "not_configured".to_string(),
        resent: i.resent,
    }
}

/// A role a person may be given: not the owner's.
fn parse_role(role: &str) -> Result<Access, AccountError> {
    Access::parse(role).ok_or_else(|| AccountError::Refused("the role must be view, comment or edit".into()))
}

impl Store {
    /// Change `file`'s description with `change`, keeping it only when it was written.
    fn change_meta(&mut self, file: &str, change: impl FnOnce(&mut Meta) -> Result<(), AccountError>) -> Result<(), AccountError> {
        let path = self.dir(file).join(META);
        let entry = self.entry(file).map_err(|_| AccountError::Missing)?;
        let mut meta = entry.meta.clone();
        change(&mut meta)?;
        write_json(&path, &meta).map_err(|e| AccountError::Refused(format!("couldn't keep the change: {e}")))?;
        entry.meta = meta;
        Ok(())
    }

    /// `file`, when `account` owns it.
    fn owned_entry(&self, account: &str, file: &str) -> Result<&Entry, AccountError> {
        let entry = self.files.get(file).ok_or(AccountError::Missing)?;
        match role_in(&entry.meta, account) {
            Some((_, true)) => Ok(entry),
            // A member knows the file; only its owner manages who else does.
            Some(_) => Err(AccountError::Forbidden("only the file's owner can change who has access".into())),
            None => Err(AccountError::Missing),
        }
    }

    /// The role of `account` in `file`, if it has one: the access it is admitted with, and
    /// whether it owns the file.
    pub(super) fn role_of(&self, account: &str, file: &str) -> Option<(Access, bool)> {
        self.files.get(file).and_then(|e| role_in(&e.meta, account))
    }

    /// Who has access to `file`, as `account` may see it (anyone with a role in it).
    pub fn account_access(&self, account: &Account, file: &str) -> Result<AccessList, AccountError> {
        let entry = self.files.get(file).ok_or(AccountError::Missing)?;
        let (access, owner) = role_in(&entry.meta, &account.id).ok_or(AccountError::Missing)?;
        let at = now();
        let accounts = self.accounts.clone();
        let who = |id: &str| accounts.as_ref().and_then(|a| a.by_id(id));
        let person = |id: &str, role: &str| {
            let found = who(id);
            Person {
                account: id.to_string(),
                name: found.as_ref().map_or_else(|| "Removed account".to_string(), |a| a.name.clone()),
                // Addresses are the owner's to see.
                email: found.as_ref().filter(|_| owner).map(|a| a.email.clone()),
                role: role.to_string(),
                you: id == account.id,
            }
        };
        let mut people = Vec::new();
        if let Some(o) = entry.meta.account.as_deref() {
            people.push(person(o, "owner"));
        }
        people.extend(entry.meta.members.iter().map(|m| person(&m.account, m.access.id())));
        let invitations = if owner { entry.meta.invites.iter().map(|i| invitation_info(i, at)).collect() } else { Vec::new() };
        Ok(AccessList {
            file: file.to_string(),
            role: role_id(owner, access).to_string(),
            can_manage: owner,
            people,
            invitations,
            mail_delivery: false,
        })
    }

    /// Invite `email` to `file` with `role` (`view`, `comment` or `edit`). The invitation waits
    /// for the account with that address; nothing is sent.
    pub fn invite_to_file(&mut self, owner: &Account, file: &str, email: &str, role: &str) -> Result<InvitationInfo, AccountError> {
        let access = parse_role(role)?;
        let email = normal_email(email);
        if !valid_email(&email) {
            return Err(AccountError::Refused("that isn't an email address".into()));
        }
        let entry = self.owned_entry(&owner.id, file)?;
        if email == owner.email {
            return Err(AccountError::Duplicate("that is your own address: you own this file".into()));
        }
        let accounts = self.accounts.clone();
        let known = accounts.as_ref().and_then(|a| a.find(&email));
        if known.as_ref().is_some_and(|k| entry.meta.members.iter().any(|m| m.account == k.id)) {
            return Err(AccountError::Duplicate("that person already has access: change their role instead".into()));
        }
        if entry.meta.invites.iter().any(|i| i.email == email) {
            return Err(AccountError::Duplicate("that address is invited already: renew or revoke the invitation".into()));
        }
        if entry.meta.members.len() + entry.meta.invites.len() >= MAX_PEOPLE {
            return Err(AccountError::Limit(format!("a file is shared with at most {MAX_PEOPLE} people: remove someone first")));
        }
        let at = now();
        let id = token::file_id().map_err(AccountError::Refused)?;
        let record = Invitation { id, email, access, by: owner.id.clone(), created: at, expires: at.saturating_add(INVITE_LIFE), resent: 0 };
        let info = invitation_info(&record, at);
        self.change_meta(file, |m| {
            m.invites.push(record);
            Ok(())
        })?;
        log::info!("event=invited file={file} by={} role={}", owner.id, access.id());
        Ok(info)
    }

    /// Take back invitation `invitation` of `file`.
    pub fn revoke_invitation(&mut self, owner: &Account, file: &str, invitation: &str) -> Result<(), AccountError> {
        self.owned_entry(&owner.id, file)?;
        self.change_meta(file, |m| {
            let before = m.invites.len();
            m.invites.retain(|i| i.id != invitation);
            if m.invites.len() == before { Err(AccountError::Missing) } else { Ok(()) }
        })?;
        log::info!("event=invitation_revoked file={file} by={}", owner.id);
        Ok(())
    }

    /// Ask for invitation `invitation` to be sent again: with no mail delivery that makes it count
    /// for another [`INVITE_LIFE`] (an expired one counts again), and nothing is sent.
    pub fn resend_invitation(&mut self, owner: &Account, file: &str, invitation: &str) -> Result<InvitationInfo, AccountError> {
        self.owned_entry(&owner.id, file)?;
        let at = now();
        let mut renewed = None;
        self.change_meta(file, |m| {
            let i = m.invites.iter_mut().find(|i| i.id == invitation).ok_or(AccountError::Missing)?;
            i.expires = at.saturating_add(INVITE_LIFE);
            i.resent = i.resent.saturating_add(1);
            renewed = Some(invitation_info(i, at));
            Ok(())
        })?;
        renewed.ok_or(AccountError::Missing)
    }

    /// Give invitation `invitation` of `file` another role.
    pub fn set_invitation_role(&mut self, owner: &Account, file: &str, invitation: &str, role: &str) -> Result<InvitationInfo, AccountError> {
        let access = parse_role(role)?;
        self.owned_entry(&owner.id, file)?;
        let at = now();
        let mut changed = None;
        self.change_meta(file, |m| {
            let i = m.invites.iter_mut().find(|i| i.id == invitation).ok_or(AccountError::Missing)?;
            i.access = access;
            changed = Some(invitation_info(i, at));
            Ok(())
        })?;
        changed.ok_or(AccountError::Missing)
    }

    /// Give `member` (an account id) of `file` another role. Whoever has the file open is cut off
    /// within the recheck time and opens it again with the new role.
    pub fn set_member_role(&mut self, owner: &Account, file: &str, member: &str, role: &str) -> Result<(), AccountError> {
        let access = parse_role(role)?;
        let entry = self.owned_entry(&owner.id, file)?;
        if entry.meta.account.as_deref() == Some(member) {
            return Err(AccountError::Refused("the owner's role can't be changed".into()));
        }
        self.change_meta(file, |m| {
            let found = m.members.iter_mut().find(|x| x.account == member).ok_or(AccountError::Missing)?;
            found.access = access;
            Ok(())
        })?;
        log::info!("event=role_changed file={file} by={} role={}", owner.id, access.id());
        Ok(())
    }

    /// Take `member`'s access to `file` away. The owner removes anyone but themselves; anyone else
    /// can only remove themselves (leave). The file's owner can't be removed: a file always has one.
    pub fn remove_member(&mut self, actor: &Account, file: &str, member: &str) -> Result<(), AccountError> {
        let entry = self.files.get(file).ok_or(AccountError::Missing)?;
        let (_, owner) = role_in(&entry.meta, &actor.id).ok_or(AccountError::Missing)?;
        if entry.meta.account.as_deref() == Some(member) {
            return Err(AccountError::Refused("the owner can't be removed: a file always has one".into()));
        }
        if !owner && member != actor.id {
            return Err(AccountError::Forbidden("only the file's owner can remove other people".into()));
        }
        self.change_meta(file, |m| {
            let before = m.members.len();
            m.members.retain(|x| x.account != member);
            if m.members.len() == before { Err(AccountError::Missing) } else { Ok(()) }
        })?;
        log::info!("event=access_removed file={file} by={}", actor.id);
        Ok(())
    }

    /// Make `account` a member of the files that invited its address and haven't run out; how many.
    /// An account that has the file already keeps the wider of the two roles.
    pub fn claim_invitations(&mut self, account: &Account) -> usize {
        self.claim_invitations_at(account, now())
    }

    /// [`claim_invitations`](Self::claim_invitations) as of the time `at` (seconds since 1970).
    pub fn claim_invitations_at(&mut self, account: &Account, at: u64) -> usize {
        let email = normal_email(&account.email);
        let due: Vec<String> =
            self.files.iter().filter(|(_, e)| e.meta.invites.iter().any(|i| i.email == email && i.expires > at)).map(|(id, _)| id.clone()).collect();
        due.iter().filter(|file| self.claim_in(file, account, at)).count()
    }

    /// [`claim_invitations`](Self::claim_invitations) for one file: whether anything was accepted.
    pub(super) fn claim_in(&mut self, file: &str, account: &Account, at: u64) -> bool {
        let email = normal_email(&account.email);
        let result = self.change_meta(file, |m| {
            let (mine, rest): (Vec<Invitation>, Vec<Invitation>) =
                std::mem::take(&mut m.invites).into_iter().partition(|i| i.email == email && i.expires > at);
            m.invites = rest;
            if mine.is_empty() {
                return Err(AccountError::Missing);
            }
            // The wider role of what was offered (edit before comment before view).
            let widest = mine.iter().map(|i| i.access).min_by_key(|a| rank(*a)).unwrap_or(Access::View);
            if m.account.as_deref() == Some(account.id.as_str()) {
                return Ok(());
            }
            match m.members.iter_mut().find(|x| x.account == account.id) {
                Some(x) => {
                    if rank(widest) < rank(x.access) {
                        x.access = widest;
                    }
                }
                None => m.members.push(Member { account: account.id.clone(), access: widest, since: at }),
            }
            Ok(())
        });
        if result.is_ok() {
            log::info!("event=invitation_accepted file={file} account={}", account.id);
        }
        result.is_ok()
    }
}

/// Lower is wider: edit, then comment, then view.
fn rank(a: Access) -> u8 {
    match a {
        Access::Edit => 0,
        Access::Comment => 1,
        Access::View => 2,
    }
}
