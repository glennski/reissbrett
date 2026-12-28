//! Chunked snapshots (RSB-138): a whole document sent as an ordered series of bounded messages
//! instead of one message that has to hold the entire file.
//!
//! The server announces the transfer in the welcome ([`CatchUp::Chunked`]) with a
//! [`SnapshotHeader`]: the snapshot's id, the revision it stands for (`seq`), the payload's format,
//! its size in bytes, the largest chunk message in bytes, the number of chunks, the window and the
//! payload's SHA-256. The chunks follow as [`SnapshotChunk`] messages, in order, at most `window`
//! of them ahead of what the client has acknowledged ([`ClientMsg::SnapshotAck`]). The client
//! assembles them in a [`SnapshotReceiver`]; only when every chunk is in, the checksum matches and
//! the server has declared the snapshot final ([`ServerMsg::SnapshotDone`], sent after the last
//! acknowledgement) does it hand on the welcome, with the ordinary [`CatchUp`] the payload stands for. Until then it
//! holds back everything else the server says (in order, bounded), so an incomplete snapshot
//! never replaces a valid state and nothing is applied before its revision.
//!
//! The server sends nothing of the session's batches to a client that is still receiving; once the
//! last chunk is acknowledged it sends [`ServerMsg::SnapshotDone`] and every batch after `seq` from
//! its log in order, or (when the log no longer reaches back that far) begins a new snapshot with
//! [`ServerMsg::SnapshotRestart`].
//! See `docs/collab-protocol.md`, "Chunked snapshots".

use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::message::{CatchUp, ClientMsg, ImageRef, Peer, Processed, ServerMsg};
use crate::{Access, Error};

/// The smallest chunk message (bytes, envelope included) a client may announce and a server uses.
pub const MIN_CHUNK_BYTES: usize = 4 << 10;

/// The largest chunk message a server sends, however large a client says it accepts.
pub const MAX_CHUNK_BYTES: usize = 16 << 20;

/// The chunk message size a server uses by default ([`Limits::snapshot_chunk_bytes`](crate::Limits)):
/// 1 MiB, far below the 1 GiB a whole welcome could take. The value is a starting point to be
/// confirmed by measurement on real links (RSB-138); it is a setting, not part of the format.
pub const DEFAULT_CHUNK_BYTES: usize = 1 << 20;

/// What the envelope of a [`SnapshotChunk`] message takes at most: the wire version byte, the
/// message's variant number, the snapshot id and index as varints and the data's length.
/// `chunk_bytes` limits the whole encoded message, so a chunk carries `chunk_bytes - CHUNK_OVERHEAD`
/// bytes of payload at most.
pub const CHUNK_OVERHEAD: usize = 32;

/// How many chunks a server sends ahead of what the client acknowledged, unless it says otherwise.
pub const WINDOW_CHUNKS: u32 = 8;

/// The largest window a client accepts from a server.
pub const MAX_WINDOW: u32 = 64;

/// Most messages a client holds back while a snapshot arrives (a presence message per person
/// counts once). A server sends little else meanwhile; past this the connection is given up.
pub const MAX_HELD: usize = 4096;

/// How the payload of a snapshot reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SnapshotFormat {
    /// postcard of `Vec<Change>`: what [`CatchUp::Snapshot`] holds.
    Changes,
    /// Deflate of the `Changes` bytes: what [`CatchUp::Packed`] holds.
    Packed,
    /// What [`CatchUp::DeltaSnapshot`] holds.
    Delta,
}

/// What a client needs to know to receive a snapshot and to check it (see the module docs).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotHeader {
    /// This transfer's id (unique per server run; chunks and acknowledgements name it).
    pub snapshot_id: u64,
    /// The revision the snapshot stands for: the sequence number of the last batch in it.
    pub seq: u64,
    pub format: SnapshotFormat,
    /// The payload's size in bytes, all chunks together.
    pub bytes: u64,
    /// The largest [`SnapshotChunk`] message in bytes, wire version and envelope included. A chunk
    /// carries `chunk_bytes - CHUNK_OVERHEAD` bytes of payload; only the last may carry fewer.
    pub chunk_bytes: u32,
    /// How many chunks there are (indexes `0..chunks`).
    pub chunks: u32,
    /// How many chunks the server sends ahead of what the client acknowledged. The client
    /// acknowledges at the latest after half a window.
    pub window: u32,
    /// The payload's SHA-256.
    pub sha256: [u8; 32],
}

/// One piece of a snapshot's payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotChunk {
    pub snapshot_id: u64,
    /// The chunk's place, from 0, without gaps.
    pub index: u32,
    pub data: Vec<u8>,
}

/// How many payload bytes a chunk message of `chunk_bytes` bytes carries.
pub fn data_per_chunk(chunk_bytes: usize) -> usize {
    chunk_bytes.saturating_sub(CHUNK_OVERHEAD).max(1)
}

/// How many chunks a payload of `bytes` bytes takes (at least one).
pub fn chunks_for(bytes: u64, chunk_bytes: usize) -> u64 {
    let per = data_per_chunk(chunk_bytes) as u64;
    bytes.div_ceil(per).max(1)
}

/// The chunk message size to use: what the client accepts at most and the server is set to,
/// within [`MIN_CHUNK_BYTES`] and [`MAX_CHUNK_BYTES`].
pub fn choose_chunk_bytes(client_max: usize, server: usize) -> usize {
    client_max.min(server).clamp(MIN_CHUNK_BYTES, MAX_CHUNK_BYTES)
}

/// A server's transfer to one client: the payload, what has gone out and what is acknowledged.
#[derive(Clone, Debug)]
pub(crate) struct Transfer {
    header: SnapshotHeader,
    payload: Arc<Vec<u8>>,
    /// What the client said it accepts (for a new snapshot after this one).
    client_max: usize,
    sent: u32,
    acked: u32,
    /// How often this client's snapshot was already started over before this one.
    restarts: u32,
}

impl Transfer {
    pub(crate) fn new(snapshot_id: u64, seq: u64, format: SnapshotFormat, payload: Arc<Vec<u8>>, chunk_bytes: usize, client_max: usize) -> Transfer {
        let digest: [u8; 32] = Sha256::digest(payload.as_slice()).into();
        let header = SnapshotHeader {
            snapshot_id,
            seq,
            format,
            bytes: payload.len() as u64,
            chunk_bytes: u32::try_from(chunk_bytes).unwrap_or(u32::MAX),
            chunks: u32::try_from(chunks_for(payload.len() as u64, chunk_bytes)).unwrap_or(u32::MAX),
            window: WINDOW_CHUNKS,
            sha256: digest,
        };
        Transfer { header, payload, client_max, sent: 0, acked: 0, restarts: 0 }
    }

    /// This transfer replaces one that was the `restarts`th start over of the client's snapshot.
    pub(crate) fn restarted(mut self, restarts: u32) -> Transfer {
        self.restarts = restarts;
        self
    }

    pub(crate) fn restarts(&self) -> u32 {
        self.restarts
    }

    pub(crate) fn header(&self) -> &SnapshotHeader {
        &self.header
    }

    pub(crate) fn seq(&self) -> u64 {
        self.header.seq
    }

    pub(crate) fn id(&self) -> u64 {
        self.header.snapshot_id
    }

    pub(crate) fn client_max(&self) -> usize {
        self.client_max
    }

    /// The chunks that may go now: those after what was sent, up to a window beyond what the client
    /// acknowledged.
    pub(crate) fn next_chunks(&mut self) -> Vec<SnapshotChunk> {
        let per = data_per_chunk(self.header.chunk_bytes as usize);
        let mut out = Vec::new();
        while self.sent < self.header.chunks && self.sent - self.acked < self.header.window {
            let start = (self.sent as usize).saturating_mul(per);
            let end = start.saturating_add(per).min(self.payload.len());
            let data = self.payload.get(start..end).unwrap_or_default().to_vec();
            out.push(SnapshotChunk { snapshot_id: self.header.snapshot_id, index: self.sent, data });
            self.sent += 1;
        }
        out
    }

    /// The client has every chunk below `next`. False for an acknowledgement that moves nothing
    /// forward (a duplicate) or claims chunks that weren't sent.
    pub(crate) fn ack(&mut self, next: u32) -> bool {
        if next <= self.acked || next > self.sent {
            return false;
        }
        self.acked = next;
        true
    }

    /// Every chunk is acknowledged.
    pub(crate) fn done(&self) -> bool {
        self.acked >= self.header.chunks
    }
}

/// What [`SnapshotReceiver::feed`] hands back.
#[derive(Debug, Default, PartialEq)]
pub struct Fed {
    /// Messages for the rest of the client, in order (empty while a snapshot is arriving).
    pub deliver: Vec<ServerMsg>,
    /// Messages to send to the server.
    pub reply: Vec<ClientMsg>,
}

/// The welcome's fields besides its document, kept until the snapshot is complete.
#[derive(Debug)]
struct Pending {
    session: u64,
    client_id: u32,
    processed: Processed,
    peers: Vec<Peer>,
    access: Access,
    secret: u64,
    /// The images a lean welcome left out of the document that is arriving.
    images: Option<Vec<ImageRef>>,
}

/// A snapshot being received.
#[derive(Debug)]
struct Assembling {
    welcome: Pending,
    header: SnapshotHeader,
    buf: Vec<u8>,
    /// The index the next chunk must have.
    next: u32,
    /// The chunks below this are acknowledged.
    acked: u32,
    /// What the server said meanwhile, in order.
    held: Vec<ServerMsg>,
    /// Every chunk is in and the checksum matches; the welcome waits for the server's
    /// [`ServerMsg::SnapshotDone`] (or is replaced by a [`ServerMsg::SnapshotRestart`]).
    complete: bool,
}

/// The client side of a chunked snapshot: put every server message through [`feed`](Self::feed)
/// and handle what it returns. Without a snapshot arriving it passes everything on unchanged.
#[derive(Debug)]
pub struct SnapshotReceiver {
    /// The chunk message size this client announced it accepts at most.
    max_chunk_bytes: usize,
    /// The most payload bytes this client accepts for one snapshot.
    max_bytes: usize,
    active: Option<Assembling>,
}

impl SnapshotReceiver {
    pub fn new(max_chunk_bytes: usize, max_bytes: usize) -> SnapshotReceiver {
        SnapshotReceiver { max_chunk_bytes, max_bytes, active: None }
    }

    /// A snapshot is arriving: its welcome hasn't been handed on yet.
    pub fn receiving(&self) -> bool {
        self.active.is_some()
    }

    /// Chunks received and chunks in all of the snapshot arriving, for a progress display.
    pub fn progress(&self) -> Option<(u32, u32)> {
        self.active.as_ref().map(|a| (a.next, a.header.chunks))
    }

    /// Take in one message from the server. An error means the connection is unusable (the server
    /// broke the protocol, or the snapshot is more than this client accepts); nothing of the
    /// snapshot was handed on.
    pub fn feed(&mut self, msg: ServerMsg) -> Result<Fed, Error> {
        match msg {
            ServerMsg::Welcome { session, client_id, seq, catch_up, processed, peers, access, secret } => {
                // A lean welcome's document may come in chunks too.
                let (header, images) = match catch_up {
                    CatchUp::Chunked(header) => (header, None),
                    CatchUp::Lean { base, images } => match *base {
                        CatchUp::Chunked(header) => (header, Some(images)),
                        base => {
                            let catch_up = CatchUp::Lean { base: Box::new(base), images };
                            return self.other(ServerMsg::Welcome { session, client_id, seq, catch_up, processed, peers, access, secret });
                        }
                    },
                    catch_up => return self.other(ServerMsg::Welcome { session, client_id, seq, catch_up, processed, peers, access, secret }),
                };
                if self.active.is_some() {
                    return Err(Error::Protocol("a welcome while a snapshot was still arriving".into()));
                }
                self.check(&header)?;
                let welcome = Pending { session, client_id, processed, peers, access, secret, images };
                self.active =
                    Some(Assembling { welcome, buf: reserve(&header), header: *header, next: 0, acked: 0, held: Vec::new(), complete: false });
                Ok(Fed::default())
            }
            ServerMsg::SnapshotRestart(header) => {
                self.check(&header)?;
                let Some(a) = self.active.as_mut() else {
                    return Err(Error::Protocol("a new snapshot began without a welcome".into()));
                };
                a.buf = reserve(&header);
                a.header = header;
                a.next = 0;
                a.acked = 0;
                a.complete = false;
                // The new snapshot is the whole document as it is now, images and all: a lean
                // welcome's list is out of date with the document it was made for.
                a.welcome.images = None;
                Ok(Fed::default())
            }
            ServerMsg::SnapshotDone { snapshot_id } => {
                if !self.active.as_ref().is_some_and(|a| a.complete && a.header.snapshot_id == snapshot_id) {
                    return Err(Error::Protocol("a snapshot was declared final that isn't whole".into()));
                }
                let Some(mut done) = self.active.take() else { return Ok(Fed::default()) };
                let held = std::mem::take(&mut done.held);
                let mut deliver = vec![done.finish()?];
                deliver.extend(held);
                Ok(Fed { deliver, reply: Vec::new() })
            }
            ServerMsg::SnapshotChunk(chunk) => self.chunk(chunk),
            // These end the connection or mean nothing to the document: always at once.
            m @ (ServerMsg::Refused { .. } | ServerMsg::Pong) => Ok(Fed { deliver: vec![m], reply: Vec::new() }),
            other => self.other(other),
        }
    }

    /// A message that isn't the snapshot's: on to the client, or held while one is arriving.
    fn other(&mut self, other: ServerMsg) -> Result<Fed, Error> {
        let Some(a) = self.active.as_mut() else { return Ok(Fed { deliver: vec![other], reply: Vec::new() }) };
        if let ServerMsg::Presence { client_id, .. } = &other {
            // Latest wins: one held presence per person.
            let who = *client_id;
            a.held.retain(|h| !matches!(h, ServerMsg::Presence { client_id, .. } if *client_id == who));
        }
        if a.held.len() >= MAX_HELD {
            return Err(Error::Protocol(format!("more than {MAX_HELD} messages while the document was arriving")));
        }
        a.held.push(other);
        Ok(Fed::default())
    }

    /// Whether `header` is a transfer this client takes: its chunk size within what it announced,
    /// its size within what it accepts, a chunk count that fits and a window it can follow.
    fn check(&self, header: &SnapshotHeader) -> Result<(), Error> {
        let chunk_bytes = header.chunk_bytes as usize;
        if !(MIN_CHUNK_BYTES..=self.max_chunk_bytes).contains(&chunk_bytes) {
            return Err(Error::Protocol(format!(
                "a snapshot in chunks of {chunk_bytes} bytes, outside {MIN_CHUNK_BYTES} to {} bytes",
                self.max_chunk_bytes
            )));
        }
        if usize::try_from(header.bytes).ok().is_none_or(|b| b > self.max_bytes) {
            return Err(Error::TooLarge(self.max_bytes));
        }
        if u64::from(header.chunks) != chunks_for(header.bytes, chunk_bytes) {
            return Err(Error::Protocol(format!("{} chunks can't hold {} bytes of {chunk_bytes}", header.chunks, header.bytes)));
        }
        if header.window == 0 || header.window > MAX_WINDOW {
            return Err(Error::Protocol(format!("a window of {} chunks", header.window)));
        }
        Ok(())
    }

    fn chunk(&mut self, chunk: SnapshotChunk) -> Result<Fed, Error> {
        let Some(a) = self.active.as_mut() else { return Ok(Fed::default()) };
        // Of a transfer that was replaced, or delivered twice: nothing to do.
        if a.complete || chunk.snapshot_id != a.header.snapshot_id || chunk.index < a.next {
            return Ok(Fed::default());
        }
        if chunk.index != a.next {
            return Err(Error::Protocol(format!("chunk {} arrived before chunk {}", chunk.index, a.next)));
        }
        let per = data_per_chunk(a.header.chunk_bytes as usize);
        let last = a.next + 1 == a.header.chunks;
        if chunk.data.len() > per || (!last && chunk.data.len() != per) {
            return Err(Error::Protocol(format!("chunk {} holds {} bytes, expected {per}", chunk.index, chunk.data.len())));
        }
        if (a.buf.len() as u64).saturating_add(chunk.data.len() as u64) > a.header.bytes {
            return Err(Error::Protocol("a snapshot longer than it said".into()));
        }
        a.buf.extend_from_slice(&chunk.data);
        a.next += 1;
        let finished = a.next == a.header.chunks;
        let mut reply = Vec::new();
        if finished || a.next - a.acked >= (a.header.window / 2).max(1) {
            a.acked = a.next;
            reply.push(ClientMsg::SnapshotAck { snapshot_id: a.header.snapshot_id, next: a.next });
        }
        if !finished {
            return Ok(Fed { deliver: Vec::new(), reply });
        }
        // Whole: check it now (the acknowledgement says so), hand the welcome on when the server
        // confirms the snapshot is final.
        a.verify()?;
        a.complete = true;
        Ok(Fed { deliver: Vec::new(), reply })
    }
}

impl Assembling {
    /// The payload is as long as the header said and matches its checksum.
    fn verify(&self) -> Result<(), Error> {
        if self.buf.len() as u64 != self.header.bytes {
            return Err(Error::Protocol(format!("a snapshot of {} bytes, {} said", self.buf.len(), self.header.bytes)));
        }
        let digest: [u8; 32] = Sha256::digest(self.buf.as_slice()).into();
        if digest != self.header.sha256 {
            return Err(Error::Decode("a snapshot that doesn't match its checksum".into()));
        }
        Ok(())
    }

    /// The welcome this snapshot completes (its held messages stay with the caller). Called once
    /// [`verify`](Self::verify) passed and the server declared the snapshot final.
    fn finish(self) -> Result<ServerMsg, Error> {
        let Assembling { welcome: w, header, buf, .. } = self;
        let catch_up = match header.format {
            SnapshotFormat::Changes => CatchUp::Snapshot(crate::message::from_postcard(&buf)?),
            SnapshotFormat::Packed => CatchUp::Packed(buf),
            SnapshotFormat::Delta => CatchUp::DeltaSnapshot(buf),
        };
        let catch_up = match w.images {
            Some(images) => CatchUp::Lean { base: Box::new(catch_up), images },
            None => catch_up,
        };
        Ok(ServerMsg::Welcome {
            session: w.session,
            client_id: w.client_id,
            seq: header.seq,
            catch_up,
            processed: w.processed,
            peers: w.peers,
            access: w.access,
            secret: w.secret,
        })
    }
}

/// A buffer for a snapshot: a part of what the header promises, not all of it at once (the header
/// is the server's word; the buffer grows as chunks really arrive).
fn reserve(header: &SnapshotHeader) -> Vec<u8> {
    Vec::with_capacity(usize::try_from(header.bytes).unwrap_or(usize::MAX).min(8 << 20))
}
