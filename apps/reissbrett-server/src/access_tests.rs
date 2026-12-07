//! Who may open an account's file besides its owner, on the server's own store: roles that the
//! hub enforces, invitations that wait for an address, and what a changed or removed role does to
//! a connection that is open (`store/access.rs`).

use std::sync::Arc;

use reissbrett_collab::message::Access;
use reissbrett_collab_net::hub::Backend;

use crate::accounts::{Account, Accounts};
use crate::store::{AccountError, INVITE_LIFE, Store, now};
use crate::test_util::{TempDir, config};

const PASSWORD: &str = "correct horse battery";

struct Fixture {
    _dir: TempDir,
    accounts: Arc<Accounts>,
    store: Store,
    ada: Account,
    bo: Account,
    cy: Account,
    file: String,
}

fn fixture() -> Fixture {
    let dir = TempDir::new("access");
    let cfg = crate::config::Config { accounts: true, data: dir.path().join("data"), ..config(dir.path()) };
    std::fs::create_dir_all(&cfg.data).unwrap();
    let accounts = Arc::new(Accounts::open(&cfg.data).unwrap());
    let ada = accounts.add("Ada", "ada@example.com", PASSWORD, true, 1).unwrap();
    let bo = accounts.add("Bo", "bo@example.com", PASSWORD, false, 1).unwrap();
    let cy = accounts.add("Cy", "cy@example.com", PASSWORD, false, 1).unwrap();
    let mut store = Store::open(&cfg.data, cfg.store()).unwrap();
    store.use_accounts(accounts.clone());
    let file = store.create_account_file(&ada.id, "Mine").unwrap().id;
    Fixture { _dir: dir, accounts, store, ada, bo, cy, file }
}

impl Fixture {
    /// `account` says hello for the file: what it is admitted with, and the link that connection holds.
    fn hello(&mut self, account: &Account) -> Result<(Access, String), String> {
        let pair = self.accounts.issue_scoped(account, "test", "files", now()).unwrap();
        let ticket = self.accounts.ticket(account, &pair.family, now()).unwrap();
        let admitted = self.store.admit(&self.file, &format!("acct.{ticket}"))?;
        Ok((admitted.access, admitted.link.unwrap_or_default()))
    }

    fn invite(&mut self, email: &str, role: &str) -> String {
        let (ada, file) = (self.ada.clone(), self.file.clone());
        self.store.invite_to_file(&ada, &file, email, role).unwrap().id
    }
}

#[test]
fn an_invitation_gives_the_account_with_that_address_its_role_and_nobody_else() {
    let mut f = fixture();
    assert!(f.hello(&f.bo.clone()).is_err(), "nothing is shared yet");
    f.invite("Bo@Example.com", "view");
    assert!(f.hello(&f.cy.clone()).is_err(), "an invitation is for its address only");
    let bo = f.bo.clone();
    let (access, _) = f.hello(&bo).unwrap();
    assert_eq!(access, Access::View, "the role is what the hub enforces");
    let listed = f.store.account_files(&bo.id);
    assert_eq!(listed.iter().map(|x| x.role.as_str()).collect::<Vec<_>>(), ["view"]);
    let after = f.store.account_access(&f.ada.clone(), &f.file).unwrap();
    assert!(after.invitations.is_empty(), "an accepted invitation is no longer pending");
    assert_eq!(after.people.len(), 2);
    assert!(!after.mail_delivery, "no mail is sent by this server and the list says so");
}

#[test]
fn an_expired_invitation_is_not_accepted_until_it_is_renewed() {
    let mut f = fixture();
    let id = f.invite("bo@example.com", "edit");
    let (bo, ada, file) = (f.bo.clone(), f.ada.clone(), f.file.clone());
    assert_eq!(f.store.claim_invitations_at(&bo, now() + INVITE_LIFE + 5), 0);
    let shown = f.store.account_access(&ada, &file).unwrap();
    assert_eq!(shown.invitations.len(), 1, "it stays, so the owner can renew it");
    f.store.resend_invitation(&ada, &file, &id).unwrap();
    assert_eq!(f.store.claim_invitations_at(&bo, now() + INVITE_LIFE - 5), 1, "a renewed one counts again");
}

#[test]
fn only_the_owner_manages_access_and_the_owner_cannot_be_removed() {
    let mut f = fixture();
    f.invite("bo@example.com", "edit");
    let (ada, bo, file) = (f.ada.clone(), f.bo.clone(), f.file.clone());
    f.hello(&bo).unwrap();
    assert!(matches!(f.store.invite_to_file(&bo, &file, "cy@example.com", "view"), Err(AccountError::Forbidden(_))));
    assert!(matches!(f.store.set_member_role(&bo, &file, &bo.id, "view"), Err(AccountError::Forbidden(_))));
    assert!(matches!(f.store.remove_member(&bo, &file, &ada.id), Err(AccountError::Refused(_))), "nobody removes the owner");
    assert!(matches!(f.store.remove_member(&ada, &file, &ada.id), Err(AccountError::Refused(_))), "not even the owner");
    assert!(matches!(f.store.set_member_role(&ada, &file, &ada.id, "view"), Err(AccountError::Refused(_))));
    let seen = f.store.account_access(&bo, &file).unwrap();
    assert!(!seen.can_manage && seen.invitations.is_empty());
    assert!(seen.people.iter().all(|p| p.email.is_none()), "addresses are the owner's to see");
}

#[test]
fn changing_or_removing_a_role_ends_the_connection_it_opened() {
    let mut f = fixture();
    f.invite("bo@example.com", "edit");
    let (ada, bo, file) = (f.ada.clone(), f.bo.clone(), f.file.clone());
    let (_, link) = f.hello(&bo).unwrap();
    assert!(f.store.still_valid(&file, &link).is_ok());
    f.store.set_member_role(&ada, &file, &bo.id, "view").unwrap();
    assert!(f.store.still_valid(&file, &link).is_err(), "the connection holds the old role");
    assert_eq!(f.hello(&bo).unwrap().0, Access::View, "and the next one the new role");
    let (_, link) = f.hello(&bo).unwrap();
    f.store.remove_member(&ada, &file, &bo.id).unwrap();
    assert!(f.store.still_valid(&file, &link).is_err());
    assert!(f.hello(&bo).is_err(), "removed: no way back in without a new invitation");
}

#[test]
fn duplicates_and_bad_addresses_are_refused_before_anything_is_kept() {
    let mut f = fixture();
    let (ada, file) = (f.ada.clone(), f.file.clone());
    f.invite("bo@example.com", "view");
    assert!(matches!(f.store.invite_to_file(&ada, &file, "BO@example.com", "edit"), Err(AccountError::Duplicate(_))));
    assert!(matches!(f.store.invite_to_file(&ada, &file, "ada@example.com", "edit"), Err(AccountError::Duplicate(_))), "that's the owner");
    assert!(matches!(f.store.invite_to_file(&ada, &file, "not an address", "edit"), Err(AccountError::Refused(_))));
    assert!(matches!(f.store.invite_to_file(&ada, &file, "cy@example.com", "owner"), Err(AccountError::Refused(_))), "a role can't make an owner");
    assert_eq!(f.store.account_access(&ada, &file).unwrap().invitations.len(), 1);
}

#[test]
fn what_was_given_is_still_there_after_the_server_restarts() {
    let mut f = fixture();
    f.invite("bo@example.com", "comment");
    f.invite("cy@example.com", "view");
    let bo = f.bo.clone();
    f.hello(&bo).unwrap();
    let root = f.store.root_for_tests();
    drop(f.store);
    let cfg = crate::config::Config { accounts: true, data: root, ..config(f._dir.path()) };
    let mut again = Store::open(&cfg.data, cfg.store()).unwrap();
    again.use_accounts(f.accounts.clone());
    let shown = again.account_access(&f.ada, &f.file).unwrap();
    assert_eq!(shown.people.len(), 2);
    assert_eq!(shown.invitations.len(), 1, "the one nobody has accepted yet");
    assert_eq!(again.account_files(&bo.id).first().map(|x| x.role.as_str()), Some("comment"));
}
