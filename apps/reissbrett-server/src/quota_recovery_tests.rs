//! A file that has reached its storage quota can be made smaller (RSB-138): a batch that only
//! deletes or removes is let through, everything that could grow the file is still refused, the
//! reason says which limit it is, and once the clean-up is stored the file takes edits again.

use reissbrett_collab::message::{self, Access, ClientMsg};
use reissbrett_collab::{Client, NoRecompute, Outgoing, Server};
use reissbrett_collab_net::hub::Backend;
use reissbrett_doc::{NodeId, NodeKind};

use crate::config::Config;
use crate::store::{Store, StoreConfig};
use crate::test_util::{TempDir, config, snapshot};

/// A client in `server` (as the hub would let it in).
fn join(server: &mut Server) -> Client {
    let ClientMsg::Hello(h) = Client::hello("f", "", "Ada", "#FF8800") else { panic!("not a hello") };
    let (_, out) = server.join_as(h, Access::Edit).unwrap();
    let Some(Outgoing::To(_, w)) = out.into_iter().next() else { panic!("no welcome") };
    Client::join(w).unwrap()
}

/// Give the server `m` as the hub would, once the file has room for it (or shrinking is allowed),
/// and let `c` hear the answer. The verdict is the backend's.
fn take(store: &mut Store, file: &str, server: &mut Server, c: &mut Client, m: ClientMsg, shrinking: bool) -> Result<(), String> {
    let n = message::encode(&m).unwrap().len();
    let verdict = if shrinking { Backend::room_to_shrink(store, file, server, n) } else { Backend::room(store, file, server, n) };
    verdict?;
    for o in server.receive(c.id(), m) {
        if let Outgoing::All(m) | Outgoing::To(_, m) = o {
            c.receive(m, &NoRecompute).unwrap();
        }
    }
    Backend::changed(store, file, server);
    Ok(())
}

fn add_layer(store: &mut Store, file: &str, server: &mut Server, c: &mut Client, name: &str) -> Result<NodeId, String> {
    let mut d = c.document().clone();
    let page = d.first_page().unwrap();
    let id = d.create(page, NodeKind::Rectangle, name, 0.0, 0.0, 10.0, 10.0).unwrap();
    let m = c.edit(&d).unwrap().unwrap();
    take(store, file, server, c, m, false).map(|()| id)
}

#[test]
fn a_file_over_its_quota_can_be_shrunk_and_then_takes_edits_again() {
    let dir = TempDir::new("shrink");
    // Fill a file to about 1.4 MiB under a 2 MiB quota, then open it under a 1 MiB quota: it is
    // already over (the situation of a file that grew before the quota was lowered), and still
    // under twice the quota, which is as large as a file the server opens.
    let (file, keep, big) = {
        let mut c = config(dir.path());
        c.max_file_mb = Some(2);
        let mut store = Store::open(dir.path(), c.store()).unwrap();
        let (info, ..) = store.publish("Full", &snapshot("Full")).unwrap();
        let mut server = Backend::open(&mut store, &info.id).unwrap();
        let mut client = join(&mut server);
        let keep = add_layer(&mut store, &info.id, &mut server, &mut client, "Keep me").unwrap();
        let mut big = Vec::new();
        for i in 0..6 {
            big.push(add_layer(&mut store, &info.id, &mut server, &mut client, &format!("{i}{}", "x".repeat(120_000))).unwrap());
        }
        Backend::stop(&mut store, vec![(info.id.as_str(), &mut server)]);
        (info.id, keep, big)
    };
    let mut c = config(dir.path());
    c.max_file_mb = Some(1);
    let mut store = Store::open(dir.path(), c.store()).unwrap();
    let mut server = Backend::open(&mut store, &file).unwrap();
    let mut client = join(&mut server);

    // Over the quota: nothing that could grow the file is taken, and the reason says what limit
    // this is and what is still possible.
    let why = add_layer(&mut store, &file, &mut server, &mut client, "one more").unwrap_err();
    assert!(why.contains("reached the server's limit of 1 MiB"), "{why}");
    assert!(why.contains("storage limit") && why.contains("delete"), "{why}");
    assert!(Backend::room(&mut store, &file, &server, 100).is_err(), "even a tiny batch that could grow it");

    // The refused batch never reached the server, so this client's next one would be out of order:
    // the person reconnects, as they do after a refusal, and edits from the server's state.
    let mut client = join(&mut server);

    // A batch that only deletes is let through, and the layers are gone.
    let mut d = client.document().clone();
    for id in &big[..4] {
        d.remove(*id).unwrap();
    }
    let m = client.edit(&d).unwrap().unwrap();
    take(&mut store, &file, &mut server, &mut client, m, true).expect("a batch that only deletes is taken over the quota");
    assert!(big[..4].iter().all(|id| !server.document().contains(*id)));
    assert!(server.document().contains(keep) && server.document().contains(big[5]), "what wasn't deleted is kept");

    // Stored again, the file is under its quota and takes edits; a batch as large as the quota
    // still doesn't fit.
    assert!(add_layer(&mut store, &file, &mut server, &mut client, "fits again").is_ok());
    assert!(Backend::room(&mut store, &file, &server, 2 << 20).is_err(), "the quota still holds for what would grow the file");
}

#[test]
fn how_large_a_deleting_batch_a_full_file_takes_follows_shrink_batch_kib() {
    let dir = TempDir::new("shrink-limit");
    let file = {
        let mut store = Store::open(dir.path(), config(dir.path()).store()).unwrap();
        store.publish("Full", &snapshot("Full")).unwrap().0.id
    };
    // Over a quota of half its size, which is the most it can be over and still open.
    let stored = snapshot_len(dir.path());
    for kib in [0u64, 1, 8] {
        // The file is over this quota from the start.
        let c = Config { shrink_batch_kib: kib, ..config(dir.path()) };
        let mut store = Store::open(dir.path(), StoreConfig { max_file_bytes: stored / 2 + 1, ..c.store() }).unwrap();
        let server = Backend::open(&mut store, &file).unwrap();
        let limit = (kib << 10) as usize;
        assert!(Backend::room_to_shrink(&mut store, &file, &server, limit + 1).is_err(), "kib={kib}: past the setting");
        assert_eq!(Backend::room_to_shrink(&mut store, &file, &server, limit).is_ok(), kib > 0, "kib={kib}: at the setting");
        assert!(Backend::room(&mut store, &file, &server, 1).is_err(), "kib={kib}: whatever could grow the file stays refused");
    }
}

#[test]
fn only_a_batch_of_removals_counts_as_shrinking() {
    use reissbrett_collab::Change;
    let mut d = reissbrett_doc::Document::new("x");
    let page = d.first_page().unwrap();
    let a = d.create(page, NodeKind::Rectangle, "A", 0.0, 0.0, 1.0, 1.0).unwrap();
    let mut client = Client::join(welcome(d)).unwrap();
    let mut doc = client.document().clone();
    doc.remove(a).unwrap();
    let Some(ClientMsg::Changes { changes, .. }) = client.edit(&doc).unwrap() else { panic!("no batch") };
    assert!(!changes.is_empty() && changes.iter().all(Change::shrinks), "a deletion shrinks");
    let mut doc = client.document().clone();
    let page = doc.first_page().unwrap();
    doc.create(page, NodeKind::Rectangle, "B", 0.0, 0.0, 1.0, 1.0).unwrap();
    let Some(ClientMsg::Changes { changes, .. }) = client.edit(&doc).unwrap() else { panic!("no batch") };
    assert!(!changes.iter().all(Change::shrinks), "a new layer can grow the file");
}

/// The welcome a server gives its first client for `doc`.
fn welcome(doc: reissbrett_doc::Document) -> reissbrett_collab::ServerMsg {
    let mut server = Server::new(doc, "", reissbrett_collab::Limits::default());
    let ClientMsg::Hello(h) = Client::hello("f", "", "Ada", "#FF8800") else { panic!("not a hello") };
    let (_, out) = server.join_as(h, Access::Edit).unwrap();
    let Some(Outgoing::To(_, w)) = out.into_iter().next() else { panic!("no welcome") };
    w
}

/// The size of the one file's snapshot under `root`.
fn snapshot_len(root: &std::path::Path) -> u64 {
    fn walk(dir: &std::path::Path, found: &mut Vec<u64>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, found);
            } else if p.file_name().is_some_and(|n| n == "snapshot.bin") {
                found.extend(std::fs::metadata(&p).map(|m| m.len()));
            }
        }
    }
    let mut found = Vec::new();
    walk(root, &mut found);
    found.into_iter().max().expect("a stored snapshot")
}
