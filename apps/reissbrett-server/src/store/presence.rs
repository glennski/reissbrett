//! Who is in which file right now (RSB-55), as the hub tells the store: kept in memory only and
//! answered to an account for the files it has a role in ([`Store::account_presence`]).
//!
//! A session is there while its connection is (the hub drops one that stops pinging) and while it
//! does something: after [`STALE`] without a cursor, selection, view or change it is idle and not
//! listed.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use reissbrett_collab::presence::Present;

use super::{Store, now};

/// How long a connected session that does nothing still counts as there.
pub const STALE: Duration = Duration::from_secs(5 * 60);

/// How long after its last change a session counts as editing.
pub const EDITING: Duration = Duration::from_secs(60);

/// One session in a file.
#[derive(Clone)]
pub(super) struct Seat {
    /// The account it signed in with (`None`: joined by a shared link).
    account: Option<String>,
    name: String,
    color: String,
    agent: bool,
    seen: Instant,
    edited: Option<Instant>,
}

/// The open files' sessions: file id → client id → session.
pub(super) type Seats = BTreeMap<String, BTreeMap<u32, Seat>>;

impl Store {
    pub(super) fn seat(&mut self, file: &str, client: u32, link: Option<&str>, name: &str, color: &str, agent: bool) {
        // An account's link names the credential it hangs on (`acct:<origin>[:role]`).
        let origin = link.and_then(|l| l.strip_prefix(super::owned::LINK)).map(|rest| rest.split_once(':').map_or(rest, |(origin, _)| origin));
        let account = origin.and_then(|o| self.accounts.as_ref()?.origin_account(o, now()));
        let seat = Seat { account, name: name.to_string(), color: color.to_string(), agent, seen: Instant::now(), edited: None };
        self.seats.entry(file.to_string()).or_default().insert(client, seat);
    }

    pub(super) fn stir(&mut self, file: &str, client: u32, edit: bool) {
        if let Some(seat) = self.seats.get_mut(file).and_then(|s| s.get_mut(&client)) {
            seat.seen = Instant::now();
            if edit {
                seat.edited = Some(seat.seen);
            }
        }
    }

    pub(super) fn unseat(&mut self, file: &str, client: u32) {
        if let Some(seats) = self.seats.get_mut(file) {
            seats.remove(&client);
            if seats.is_empty() {
                self.seats.remove(file);
            }
        }
    }

    /// Who is in the files `account` has a role in, as of `at`: several sessions of one account
    /// are one person, and each of its agents is one entry. Files with nobody are left out.
    pub fn account_presence(&self, account: &str, at: Instant) -> BTreeMap<String, Vec<Present>> {
        let mut files = BTreeMap::new();
        for (file, seats) in &self.seats {
            if self.role_of(account, file).is_none() {
                continue;
            }
            let here = people(seats, account, at);
            if !here.is_empty() {
                files.insert(file.clone(), here);
            }
        }
        files
    }
}

/// The sessions of one file as `account` sees them at `at`.
fn people(seats: &BTreeMap<u32, Seat>, account: &str, at: Instant) -> Vec<Present> {
    let fresh = |t: Instant, within: Duration| at.saturating_duration_since(t) <= within;
    // Who it is → their entry and when it was last seen (the latest session names it).
    let mut people: BTreeMap<(bool, String, u32), (Present, Instant)> = BTreeMap::new();
    for (client, seat) in seats.iter().filter(|(_, s)| fresh(s.seen, STALE)) {
        let key = match &seat.account {
            Some(a) if seat.agent => (true, format!("{a}\n{}", seat.name), 0),
            Some(a) => (false, a.clone(), 0),
            // Nothing tells two guests of one name apart: each session is one.
            None => (seat.agent, seat.name.clone(), *client),
        };
        let present = Present {
            name: seat.name.clone(),
            color: seat.color.clone(),
            agent: seat.agent,
            you: !seat.agent && seat.account.as_deref() == Some(account),
            editing: seat.edited.is_some_and(|t| fresh(t, EDITING)),
        };
        match people.get_mut(&key) {
            None => {
                people.insert(key, (present, seat.seen));
            }
            Some((known, seen)) => {
                let editing = known.editing || present.editing;
                if seat.seen > *seen {
                    (*known, *seen) = (present, seat.seen);
                }
                known.editing = editing;
            }
        }
    }
    let mut here: Vec<Present> = people.into_values().map(|(p, _)| p).collect();
    here.sort_by(|a, b| (a.agent, &a.name).cmp(&(b.agent, &b.name)));
    here
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(account: Option<&str>, name: &str, agent: bool, seen: Instant, edited: Option<Instant>) -> Seat {
        Seat { account: account.map(str::to_string), name: name.into(), color: "#112233".into(), agent, seen, edited }
    }

    #[test]
    fn sessions_of_one_person_count_once_and_idle_ones_not_at_all() {
        let start = Instant::now();
        let later = start + Duration::from_secs(30);
        let seats = BTreeMap::from([
            (1, seat(Some("a"), "Ada", false, start, Some(start))),
            (2, seat(Some("a"), "Ada (laptop)", false, later, None)),
            (3, seat(Some("a"), "Claude (for Ada)", true, later, None)),
            (4, seat(None, "Guest 1", false, later, None)),
            (5, seat(None, "Guest 1", false, later, None)),
        ]);
        let now = people(&seats, "a", later);
        let shown: Vec<(&str, bool, bool, bool)> = now.iter().map(|p| (p.name.as_str(), p.agent, p.you, p.editing)).collect();
        assert_eq!(
            shown,
            [
                ("Ada (laptop)", false, true, true),
                ("Guest 1", false, false, false),
                ("Guest 1", false, false, false),
                ("Claude (for Ada)", true, false, false),
            ]
        );
        // A minute after the change nobody is editing; long after the last move nobody is there.
        assert!(people(&seats, "a", start + EDITING + Duration::from_secs(1)).iter().all(|p| !p.editing));
        assert!(people(&seats, "a", later + STALE + Duration::from_secs(1)).is_empty());
    }
}
