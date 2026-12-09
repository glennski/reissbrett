//! A document sent in bounded chunks (RSB-138): every message stays within the size the two sides
//! agreed on, the client opens the same document from the chunks, an incomplete or damaged snapshot
//! never becomes a welcome, and what is ordered while it travels reaches the client afterwards, in
//! order.

use std::collections::VecDeque;

use reissbrett_doc::{Document, NodeId, NodeKind};

use crate::message::{self, CatchUp, ClientMsg, Hello, ServerMsg, chunk_limit, client_version_chunked};
use crate::snapshot::{MAX_HELD, MIN_CHUNK_BYTES, SnapshotChunk, SnapshotHeader, SnapshotReceiver};
use crate::{Client, Error, Limits, NoRecompute, Outgoing, Server};

/// Chunk messages of this size (bytes) in the tests: the smallest there is, so a modest document
/// takes many.
const CHUNK: usize = MIN_CHUNK_BYTES;

/// A design file with `screens` frames of `cards` rectangles each, every one a little different
/// (sizes that don't compress away), so a document of a few thousand layers is dozens of chunks.
fn big_doc(screens: u32, cards: u32) -> (Document, NodeId) {
    let mut doc = Document::new("Synthetic");
    let page = doc.first_page().unwrap();
    let mut first = page;
    for f in 0..screens {
        let screen =
            doc.create(page, NodeKind::Frame, &format!("Screen {f}"), f64::from(f % 8) * 1500.0, f64::from(f / 8) * 1000.0, 1440.0, 900.0).unwrap();
        if f == 0 {
            first = screen;
        }
        for i in 0..cards {
            let (x, y) = (f64::from(i % 10) * 140.0, f64::from(i / 10) * 88.0);
            let n = f64::from(f * cards + i);
            doc.create(screen, NodeKind::Rectangle, &format!("Card {i} of screen {f}"), x, y, 100.0 + n * 0.0137, 60.0 + n * 0.0291).unwrap();
        }
    }
    doc.repair();
    (doc, first)
}

fn limits(max_log_batches: usize) -> Limits {
    Limits { snapshot_chunk_bytes: CHUNK, max_log_batches, ..Limits::default() }
}

/// A hello announcing `version` (default: this build's, with chunks up to [`CHUNK`] bytes).
fn hello(version: Option<&str>) -> Hello {
    let ClientMsg::Hello(mut h) = Client::hello("f", "tok", "Ada", "#FF8800") else { panic!("not a hello") };
    h.client_version = version.map_or_else(|| client_version_chunked(CHUNK), str::to_string);
    h
}

/// What `outs` addresses to client `id`.
fn for_me(outs: &[Outgoing], id: u32) -> Vec<ServerMsg> {
    outs.iter()
        .filter_map(|o| match o {
            Outgoing::To(t, m) if *t == id => Some(m.clone()),
            Outgoing::All(m) => Some(m.clone()),
            Outgoing::Others(not, m) if *not != id => Some(m.clone()),
            _ => None,
        })
        .collect()
}

/// A plain (not chunk-reading) client already in the session.
fn plain_client(server: &mut Server) -> Client {
    let ClientMsg::Hello(h) = Client::hello("f", "tok", "Bo", "#0088FF") else { panic!("not a hello") };
    let (id, out) = server.join(h).unwrap();
    let Some(w) = for_me(&out, id).into_iter().next() else { panic!("no welcome") };
    Client::join(w).unwrap()
}

/// `a` adds a rectangle; the server orders it and `a` hears the confirmation.
fn edit(server: &mut Server, a: &mut Client, parent: NodeId, name: &str) -> Vec<Outgoing> {
    let mut d = a.document().clone();
    d.create(parent, NodeKind::Rectangle, name, 1.0, 2.0, 3.0, 4.0).unwrap();
    let msg = a.edit(&d).unwrap().expect("a change");
    let outs = server.receive(a.id(), msg);
    for m in for_me(&outs, a.id()) {
        a.receive(m, &NoRecompute).unwrap();
    }
    outs
}

/// Run the exchange between the server and the receiving client `id` until nothing is left in
/// flight: what the server says goes through the receiver, its acknowledgements back to the server.
/// Returns what the receiver handed on, in order.
fn run(server: &mut Server, id: u32, rx: &mut SnapshotReceiver, mut queue: VecDeque<ServerMsg>) -> Vec<ServerMsg> {
    let mut delivered = Vec::new();
    while let Some(m) = queue.pop_front() {
        let fed = rx.feed(m).unwrap();
        delivered.extend(fed.deliver);
        for reply in fed.reply {
            queue.extend(for_me(&server.receive(id, reply), id));
        }
    }
    delivered
}

/// The welcome in `msgs`, unpacked as the transport would.
fn opened(mut msg: ServerMsg) -> Client {
    message::unpack(&mut msg, usize::MAX).unwrap();
    Client::join(msg).unwrap()
}

#[test]
fn a_large_document_arrives_in_bounded_chunks_and_opens_the_same() {
    // What a client announces decides the payload: the newest build reads the delta form, an older
    // one the packed form, the oldest plain changes. All of them chunk.
    let versions = [
        None,
        Some(format!("0.18.1 signals hosting comments packed design-review branches chunked-snapshot={CHUNK}")),
        Some(format!("0.12.1 signals hosting comments chunked-snapshot={CHUNK}")),
    ];
    for version in versions {
        let (doc, _) = big_doc(20, 150);
        let mut server = Server::new(doc, "tok", limits(10_000));
        let (id, outs) = server.join(hello(version.as_deref())).unwrap();
        let msgs = for_me(&outs, id);
        let ServerMsg::Welcome { catch_up: CatchUp::Chunked(header), seq, .. } = &msgs[0] else { panic!("not chunked: {:?}", msgs[0]) };
        assert!(header.chunks > 1, "{version:?}: a document of 3,000 layers is more than one chunk");
        assert_eq!(header.seq, *seq, "the snapshot says which revision it is");
        // Every message stays within the size that was agreed, envelope included.
        let chunk_messages: Vec<_> = msgs.iter().filter(|m| matches!(m, ServerMsg::SnapshotChunk(_))).collect();
        assert!(!chunk_messages.is_empty());
        for m in &chunk_messages {
            assert!(message::encode(m).unwrap().len() <= header.chunk_bytes as usize, "{version:?}: a chunk over its size");
        }
        let header = header.clone();
        let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
        let delivered = run(&mut server, id, &mut rx, msgs.into());
        assert!(!rx.receiving(), "{version:?}: the snapshot is complete");
        let welcome = delivered.into_iter().find(|m| matches!(m, ServerMsg::Welcome { .. })).expect("a welcome after the last chunk");
        let ServerMsg::Welcome { seq, .. } = &welcome else { panic!() };
        assert_eq!(*seq, header.seq);
        let client = opened(welcome);
        assert_eq!(client.document(), server.document(), "{version:?}: the client opens the document the server has");
    }
}

#[test]
fn a_small_document_or_a_client_without_the_word_gets_the_whole_welcome() {
    let (doc, _) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", limits(10_000));
    let (id, outs) = server.join(hello(Some(&message::client_version()))).unwrap();
    let msgs = for_me(&outs, id);
    assert!(matches!(&msgs[0], ServerMsg::Welcome { catch_up: CatchUp::DeltaSnapshot(_) | CatchUp::Snapshot(_), .. }), "{:?}", msgs[0]);
    assert!(!msgs.iter().any(|m| matches!(m, ServerMsg::SnapshotChunk(_))));
    assert!(!server.syncing(id));

    // A document that fits one chunk isn't chunked even for a client that reads them.
    let (small, _) = big_doc(1, 1);
    let mut server = Server::new(small, "tok", Limits::default());
    let (id, outs) = server.join(hello(None)).unwrap();
    assert!(!matches!(&for_me(&outs, id)[0], ServerMsg::Welcome { catch_up: CatchUp::Chunked(_), .. }));
}

#[test]
fn the_announced_chunk_size_is_read_with_care() {
    assert_eq!(chunk_limit(&client_version_chunked(65_536)), Some(65_536));
    assert_eq!(chunk_limit("0.20.0 packed chunked-snapshot=8192 signals"), Some(8192));
    assert_eq!(chunk_limit(&format!("chunked-snapshot={}", MIN_CHUNK_BYTES - 1)), None, "smaller than a chunk can be");
    assert_eq!(chunk_limit(&message::client_version()), None, "a client that doesn't assemble chunks");
    for bad in ["chunked-snapshot", "chunked-snapshot=", "chunked-snapshot=abc", "chunked-snapshot=-1", "chunked-snapshot=1"] {
        assert_eq!(chunk_limit(bad), None, "{bad}");
    }
}

#[test]
fn what_is_ordered_meanwhile_reaches_the_client_after_its_snapshot_in_order() {
    let (doc, frame) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", limits(10_000));
    let mut a = plain_client(&mut server);
    let (b, outs) = server.join(hello(None)).unwrap();
    let initial: VecDeque<_> = for_me(&outs, b).into();
    assert!(server.syncing(b));
    let ServerMsg::Welcome { seq: snapshot_seq, .. } = initial[0].clone() else { panic!("no welcome") };

    // Edits while the snapshot is on its way: not sent to the client that is still receiving.
    for n in 0..3 {
        let outs = edit(&mut server, &mut a, frame, &format!("During {n}"));
        assert!(for_me(&outs, b).iter().all(|m| !matches!(m, ServerMsg::Changes(_))), "no batch goes to a client still receiving a snapshot");
    }
    assert_eq!(server.seq(), snapshot_seq + 3);

    let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
    let delivered = run(&mut server, b, &mut rx, initial);
    let seqs: Vec<u64> = delivered
        .iter()
        .filter_map(|m| match m {
            ServerMsg::Changes(acc) => Some(acc.seq),
            _ => None,
        })
        .collect();
    assert_eq!(seqs, vec![snapshot_seq + 1, snapshot_seq + 2, snapshot_seq + 3], "every later batch, once, in order");
    assert!(matches!(delivered.first(), Some(ServerMsg::Welcome { .. })), "the welcome comes first");
    assert!(!server.syncing(b), "the transfer is over");

    // The client that applied the welcome and then those batches has the server's document.
    let mut it = delivered.into_iter();
    let Some(mut welcome) = it.next() else { panic!("nothing delivered") };
    message::unpack(&mut welcome, usize::MAX).unwrap();
    let mut client = Client::join(welcome).unwrap();
    for m in it {
        if matches!(m, ServerMsg::Changes(_)) {
            client.receive(m, &NoRecompute).unwrap();
        }
    }
    assert_eq!(client.document(), server.document());
    assert_eq!(client.seq(), server.seq());

    // And live batches reach it directly from then on.
    let outs = edit(&mut server, &mut a, frame, "After");
    assert!(for_me(&outs, b).iter().any(|m| matches!(m, ServerMsg::Changes(_))));
}

#[test]
fn a_log_that_no_longer_reaches_back_starts_the_snapshot_over() {
    let (doc, frame) = big_doc(20, 150);
    // A log of two batches: a few edits push the snapshot's revision out of it.
    let mut server = Server::new(doc, "tok", limits(2));
    let mut a = plain_client(&mut server);
    let (b, outs) = server.join(hello(None)).unwrap();
    let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
    let mut first_replies = Vec::new();
    let mut first_id = 0;
    for m in for_me(&outs, b) {
        if let ServerMsg::Welcome { catch_up: CatchUp::Chunked(h), .. } = &m {
            first_id = h.snapshot_id;
        }
        first_replies.extend(rx.feed(m).unwrap().reply);
    }
    assert!(rx.receiving() && !first_replies.is_empty(), "the first window arrived, the rest waits for acknowledgements");

    for n in 0..5 {
        edit(&mut server, &mut a, frame, &format!("Busy {n}"));
    }
    let mut queue = VecDeque::new();
    for r in first_replies {
        queue.extend(for_me(&server.receive(b, r), b));
    }
    assert!(queue.iter().any(|m| matches!(m, ServerMsg::SnapshotChunk(c) if c.snapshot_id == first_id)), "the first transfer goes on");
    let delivered = run(&mut server, b, &mut rx, queue);
    let welcome = delivered.into_iter().find(|m| matches!(m, ServerMsg::Welcome { .. })).expect("a welcome in the end");
    let ServerMsg::Welcome { seq, .. } = &welcome else { panic!() };
    assert_eq!(*seq, server.seq(), "the new snapshot is of the current state");
    assert_eq!(opened(welcome).document(), server.document());
}

/// A joining client that loses the race against a busy file at the end of every transfer: three
/// batches are ordered before the server hears the last acknowledgement, and the log holds two.
/// Returns how many times its snapshot was started over (at most `stop_at`) and the refusal that
/// ended it, if there was one.
fn lose_the_race(max_snapshot_restarts: u32, stop_at: u32) -> (u32, Option<String>) {
    let (doc, frame) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", Limits { max_snapshot_restarts, ..limits(2) });
    let mut a = plain_client(&mut server);
    let (b, outs) = server.join(hello(None)).unwrap();
    let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
    let mut queue: VecDeque<ServerMsg> = for_me(&outs, b).into();
    let mut restarts = 0;
    while let Some(m) = queue.pop_front() {
        match &m {
            ServerMsg::Refused { reason } => return (restarts, Some(reason.clone())),
            ServerMsg::SnapshotRestart(_) => restarts += 1,
            _ => {}
        }
        if restarts >= stop_at {
            break;
        }
        for reply in rx.feed(m).unwrap().reply {
            // The last acknowledgement: before the server hears it, batches are ordered.
            if rx.progress().is_some_and(|(have, all)| have == all) {
                for n in 0..3 {
                    edit(&mut server, &mut a, frame, &format!("Busy {restarts}.{n}"));
                }
            }
            queue.extend(for_me(&server.receive(b, reply), b));
        }
    }
    (restarts, None)
}

#[test]
fn a_cap_on_snapshot_restarts_refuses_the_one_past_it_and_zero_never_does() {
    let (restarts, refused) = lose_the_race(2, 10);
    assert_eq!(restarts, 2, "two restarts are allowed");
    let reason = refused.expect("the third is refused, with a reason the client can show");
    assert!(reason.contains("max_snapshot_restarts"), "{reason}");

    let (restarts, refused) = lose_the_race(0, 5);
    assert_eq!((restarts, refused), (5, None), "0: never capped");
}

#[test]
fn a_duplicate_or_stale_chunk_changes_nothing_and_a_gap_ends_the_exchange() {
    let (doc, _) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", limits(10_000));
    let (id, outs) = server.join(hello(None)).unwrap();
    let msgs = for_me(&outs, id);
    let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
    let mut it = msgs.into_iter();
    assert!(rx.feed(it.next().unwrap()).unwrap().deliver.is_empty());
    let chunks: Vec<SnapshotChunk> = it
        .filter_map(|m| match m {
            ServerMsg::SnapshotChunk(c) => Some(c),
            _ => None,
        })
        .collect();
    assert!(chunks.len() >= 3);
    rx.feed(ServerMsg::SnapshotChunk(chunks[0].clone())).unwrap();
    let before = rx.progress();
    // Delivered twice: ignored. Of another snapshot: ignored.
    assert_eq!(rx.feed(ServerMsg::SnapshotChunk(chunks[0].clone())).unwrap(), crate::snapshot::Fed::default());
    let other = SnapshotChunk { snapshot_id: chunks[1].snapshot_id + 100, ..chunks[1].clone() };
    assert_eq!(rx.feed(ServerMsg::SnapshotChunk(other)).unwrap(), crate::snapshot::Fed::default());
    assert_eq!(rx.progress(), before, "neither moved the snapshot");
    // A chunk after a gap is a protocol error.
    assert!(matches!(rx.feed(ServerMsg::SnapshotChunk(chunks[2].clone())), Err(Error::Protocol(_))));
    // So is one that is not the size the header promised.
    let short = SnapshotChunk { data: chunks[1].data[..chunks[1].data.len() - 1].to_vec(), ..chunks[1].clone() };
    assert!(matches!(rx.feed(ServerMsg::SnapshotChunk(short)), Err(Error::Protocol(_))));
}

#[test]
fn an_incomplete_or_damaged_snapshot_never_becomes_a_welcome() {
    let (doc, frame) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", limits(10_000));
    let mut a = plain_client(&mut server);
    let (id, outs) = server.join(hello(None)).unwrap();
    let mut chunks = Vec::new();
    let mut msgs = for_me(&outs, id).into_iter();
    let welcome = msgs.next().unwrap();
    // Everything of the transfer, by acknowledging as a client would.
    let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
    let mut queue: VecDeque<ServerMsg> = msgs.collect();
    rx.feed(welcome.clone()).unwrap();
    while let Some(m) = queue.pop_front() {
        if let ServerMsg::SnapshotChunk(c) = &m {
            chunks.push(c.clone());
        }
        for r in rx.feed(m).unwrap().reply {
            queue.extend(for_me(&server.receive(id, r), id));
        }
    }
    assert!(chunks.len() > 2);

    // Without its last chunk the snapshot delivers nothing, however much else the host says, and
    // holds that back (a server sends little else: a bounded number, the latest presence only).
    let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
    assert!(rx.feed(welcome.clone()).unwrap().deliver.is_empty());
    for c in &chunks[..chunks.len() - 1] {
        assert!(rx.feed(ServerMsg::SnapshotChunk(c.clone())).unwrap().deliver.is_empty());
    }
    let echo = edit(&mut server, &mut a, frame, "Late");
    for m in for_me(&echo, a.id()) {
        assert!(rx.feed(m).unwrap().deliver.is_empty(), "held until the snapshot is whole");
    }
    for n in 0..(MAX_HELD + 1) {
        let m = ServerMsg::PeerJoined(crate::Peer { client_id: 1_000 + u32::try_from(n).unwrap(), name: "x".into(), color: "#000000".into() });
        if rx.feed(m).is_err() {
            assert!(n >= MAX_HELD - 1, "the hold is bounded, and not before its bound");
            break;
        }
        assert!(n < MAX_HELD, "the hold is bounded");
    }
    assert!(rx.receiving());

    // A damaged chunk: the checksum refuses the snapshot instead of opening something else.
    let mut rx = SnapshotReceiver::new(CHUNK, 1 << 30);
    rx.feed(welcome).unwrap();
    for (i, c) in chunks.iter().enumerate() {
        let mut c = c.clone();
        if i == 1 {
            c.data[0] ^= 0xFF;
        }
        let fed = rx.feed(ServerMsg::SnapshotChunk(c));
        if i + 1 < chunks.len() {
            assert!(fed.unwrap().deliver.is_empty());
        } else {
            assert!(matches!(fed, Err(Error::Decode(_))), "the checksum catches it: {fed:?}");
        }
    }
}

#[test]
fn a_header_the_client_cannot_take_is_refused() {
    let (doc, _) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", limits(10_000));
    let (id, outs) = server.join(hello(None)).unwrap();
    let welcome = for_me(&outs, id).into_iter().next().unwrap();
    let ServerMsg::Welcome { catch_up: CatchUp::Chunked(header), .. } = &welcome else { panic!("not chunked") };
    let with = |h: SnapshotHeader| {
        let mut w = welcome.clone();
        if let ServerMsg::Welcome { catch_up, .. } = &mut w {
            *catch_up = CatchUp::Chunked(Box::new(h));
        }
        w
    };
    // Larger chunks than the client said it takes.
    assert!(SnapshotReceiver::new(CHUNK / 2, 1 << 30).feed(welcome.clone()).is_err());
    // More bytes than it accepts for a snapshot.
    assert!(matches!(SnapshotReceiver::new(CHUNK, header.bytes as usize - 1).feed(welcome.clone()), Err(Error::TooLarge(_))));
    // A chunk count that doesn't fit the size, and a window of nothing.
    assert!(SnapshotReceiver::new(CHUNK, 1 << 30).feed(with(SnapshotHeader { chunks: header.chunks + 1, ..SnapshotHeader::clone(header) })).is_err());
    assert!(SnapshotReceiver::new(CHUNK, 1 << 30).feed(with(SnapshotHeader { window: 0, ..SnapshotHeader::clone(header) })).is_err());
    // Taken as it is, it is fine.
    assert!(SnapshotReceiver::new(CHUNK, 1 << 30).feed(welcome.clone()).is_ok());
    // The sync client itself never takes a welcome that is still in chunks.
    assert!(Client::join(welcome).is_err());
}

#[test]
fn acknowledgements_of_another_snapshot_or_ahead_of_what_was_sent_are_ignored() {
    let (doc, _) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", limits(10_000));
    let (id, outs) = server.join(hello(None)).unwrap();
    let ServerMsg::Welcome { catch_up: CatchUp::Chunked(h), .. } = for_me(&outs, id).remove(0) else { panic!("not chunked") };
    assert!(server.receive(id, ClientMsg::SnapshotAck { snapshot_id: h.snapshot_id + 1, next: 1 }).is_empty(), "another snapshot");
    assert!(server.receive(id, ClientMsg::SnapshotAck { snapshot_id: h.snapshot_id, next: h.chunks }).is_empty(), "chunks never sent");
    assert!(server.receive(id, ClientMsg::SnapshotAck { snapshot_id: h.snapshot_id, next: 0 }).is_empty(), "nothing new");
    assert!(server.syncing(id));
    // A real acknowledgement moves it on; the same one again does nothing.
    let more = server.receive(id, ClientMsg::SnapshotAck { snapshot_id: h.snapshot_id, next: h.window });
    assert!(!more.is_empty(), "more chunks follow");
    assert!(server.receive(id, ClientMsg::SnapshotAck { snapshot_id: h.snapshot_id, next: h.window }).is_empty());
    // Leaving ends the transfer.
    server.leave(id);
    assert!(!server.syncing(id));
}

#[test]
fn the_server_never_has_more_than_a_window_in_flight() {
    let (doc, _) = big_doc(20, 150);
    let mut server = Server::new(doc, "tok", limits(10_000));
    let (id, outs) = server.join(hello(None)).unwrap();
    let msgs = for_me(&outs, id);
    let ServerMsg::Welcome { catch_up: CatchUp::Chunked(h), .. } = &msgs[0] else { panic!("not chunked") };
    let sent = msgs.iter().filter(|m| matches!(m, ServerMsg::SnapshotChunk(_))).count();
    assert!(sent <= h.window as usize, "{sent} chunks went out with a window of {}", h.window);
    assert!(h.chunks as usize > sent, "the document is larger than the window, so the rest waits");
}

#[test]
fn chunk_messages_read_back_in_both_encodings() {
    let chunk = ServerMsg::SnapshotChunk(SnapshotChunk { snapshot_id: 7, index: 3, data: vec![1, 2, 3, 250] });
    let ack = ClientMsg::SnapshotAck { snapshot_id: 7, next: 4 };
    assert_eq!(message::decode::<ServerMsg>(&message::encode(&chunk).unwrap(), 1 << 20).unwrap(), chunk);
    assert_eq!(message::decode::<ClientMsg>(&message::encode(&ack).unwrap(), 1 << 20).unwrap(), ack);
    assert_eq!(message::decode_json::<ServerMsg>(&message::encode_json(&chunk).unwrap(), 1 << 20).unwrap(), chunk);
    assert_eq!(message::decode_json::<ClientMsg>(&message::encode_json(&ack).unwrap(), 1 << 20).unwrap(), ack);
}
