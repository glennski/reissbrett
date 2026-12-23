//! The server's side of chunked snapshots (RSB-138, see [`crate::snapshot`]): turning a joining
//! client's whole-document catch-up into a bounded series of chunks, sending them as the client
//! acknowledges, and bringing the client up to date with the batches ordered meanwhile.

use std::sync::Arc;

use super::{Outgoing, Server};
use crate::Error;
use crate::change::Change;
use crate::message::{CatchUp, ServerMsg, pack_changes};
use crate::snapshot::{SnapshotChunk, SnapshotFormat, Transfer, choose_chunk_bytes, data_per_chunk};

impl Server {
    /// `catch_up` for client `id` as a client that reads chunks ([`crate::message::chunk_limit`]:
    /// `client_max` bytes at most) gets it, with the chunks that go out right behind the welcome.
    /// A catch-up that isn't a whole document, or whose document fits one chunk, is returned as it
    /// is; a document that can't be encoded for chunking is too (the welcome carries it whole, as
    /// for a client that doesn't read chunks).
    pub(super) fn chunk_catch_up(&mut self, id: u32, catch_up: CatchUp, client_max: usize, packed: bool) -> (CatchUp, Vec<Outgoing>) {
        let chunk_bytes = choose_chunk_bytes(client_max, self.limits.snapshot_chunk_bytes);
        let fits = |payload: &[u8]| payload.len() <= data_per_chunk(chunk_bytes);
        let (format, payload) = match catch_up {
            // The document a lean welcome carries goes in chunks like a whole one (the images it
            // left out are asked for once it is assembled).
            CatchUp::Lean { base, images } => {
                let (base, chunks) = self.chunk_catch_up(id, *base, client_max, packed);
                return (CatchUp::Lean { base: Box::new(base), images }, chunks);
            }
            CatchUp::DeltaSnapshot(bytes) if fits(&bytes) => return (CatchUp::DeltaSnapshot(bytes), Vec::new()),
            CatchUp::DeltaSnapshot(bytes) => (SnapshotFormat::Delta, bytes),
            CatchUp::Snapshot(changes) => {
                let (format, encoded) = if packed {
                    (SnapshotFormat::Packed, pack_changes(&changes))
                } else {
                    (SnapshotFormat::Changes, postcard::to_allocvec(&changes).map_err(|e| Error::Encode(e.to_string())))
                };
                match encoded {
                    Ok(bytes) if !fits(&bytes) => (format, bytes),
                    _ => return (CatchUp::Snapshot(changes), Vec::new()),
                }
            }
            other => return (other, Vec::new()),
        };
        let snapshot_id = self.next_snapshot_id();
        let mut transfer = Transfer::new(snapshot_id, self.seq, format, Arc::new(payload), chunk_bytes, client_max);
        let header = transfer.header().clone();
        let outs = chunks_to(id, transfer.next_chunks());
        self.transfers.insert(id, transfer);
        (CatchUp::Chunked(Box::new(header)), outs)
    }

    fn next_snapshot_id(&mut self) -> u64 {
        self.next_snapshot = self.next_snapshot.saturating_add(1);
        self.next_snapshot
    }

    /// Client `from` has received the chunks of snapshot `snapshot_id` below `next`: more chunks
    /// go out, or, when that was the last one, the batches since the snapshot's revision (or a
    /// new snapshot, when the log no longer reaches back that far). An acknowledgement of
    /// another snapshot, or one that moves nothing forward, is ignored.
    pub(super) fn snapshot_ack(&mut self, from: u32, snapshot_id: u64, next: u32) -> Vec<Outgoing> {
        let Some(transfer) = self.transfers.get_mut(&from) else { return Vec::new() };
        if transfer.id() != snapshot_id || !transfer.ack(next) {
            return Vec::new();
        }
        if !transfer.done() {
            return chunks_to(from, transfer.next_chunks());
        }
        self.finish_transfer(from)
    }

    /// Client `id` has the whole snapshot: tell it the snapshot is final and send what was accepted
    /// after the snapshot's revision, in order, which is what everyone else got live.
    fn finish_transfer(&mut self, id: u32) -> Vec<Outgoing> {
        let Some(transfer) = self.transfers.remove(&id) else { return Vec::new() };
        // The log holds every batch after `floor`.
        let floor = self.log.front().map_or(self.seq, |a| a.seq.saturating_sub(1));
        if transfer.seq() < floor {
            return self.restart_transfer(id, &transfer);
        }
        let (design_review, context, motion) = (self.design_review.contains(&id), self.context.contains(&id), self.motion.contains(&id));
        let done = Outgoing::To(id, ServerMsg::SnapshotDone { snapshot_id: transfer.id() });
        let batches = self.log.iter().filter(|a| a.seq > transfer.seq()).map(|a| {
            let mut a = a.clone();
            if !(design_review && context && motion) {
                a.changes = Change::without_unread(std::mem::take(&mut a.changes), design_review, context, motion);
            }
            Outgoing::To(id, ServerMsg::Changes(a))
        });
        std::iter::once(done).chain(batches).collect()
    }

    /// The batches after `old`'s revision are no longer in the log: begin a snapshot of the
    /// current state for client `id`, in the same format.
    fn restart_transfer(&mut self, id: u32, old: &Transfer) -> Vec<Outgoing> {
        let cap = self.limits.max_snapshot_restarts;
        if cap != 0 && old.restarts() >= cap {
            let reason = format!(
                "the file changed too fast to hand over: its snapshot was started over {cap} times (the server's max_snapshot_restarts) because the changes made meanwhile no longer fit its log; reconnect to try again"
            );
            return vec![Outgoing::To(id, ServerMsg::Refused { reason })];
        }
        let format = old.header().format;
        let payload = match self.snapshot_payload(id, format) {
            Ok(payload) => payload,
            Err(e) => return vec![Outgoing::To(id, ServerMsg::Refused { reason: e.to_string() })],
        };
        let chunk_bytes = choose_chunk_bytes(old.client_max(), self.limits.snapshot_chunk_bytes);
        let snapshot_id = self.next_snapshot_id();
        let mut transfer = Transfer::new(snapshot_id, self.seq, format, Arc::new(payload), chunk_bytes, old.client_max())
            .restarted(old.restarts().saturating_add(1));
        let mut outs = vec![Outgoing::To(id, ServerMsg::SnapshotRestart(transfer.header().clone()))];
        outs.extend(chunks_to(id, transfer.next_chunks()));
        self.transfers.insert(id, transfer);
        outs
    }

    /// The payload of a snapshot of the current state in `format`, as client `id` reads it.
    fn snapshot_payload(&mut self, id: u32, format: SnapshotFormat) -> Result<Vec<u8>, Error> {
        if format == SnapshotFormat::Delta {
            return self.cached_delta_snapshot();
        }
        let (design_review, context, motion) = (self.design_review.contains(&id), self.context.contains(&id), self.motion.contains(&id));
        let changes = Change::without_unread(self.state.snapshot()?, design_review, context, motion);
        match format {
            SnapshotFormat::Packed => pack_changes(&changes),
            _ => postcard::to_allocvec(&changes).map_err(|e| Error::Encode(e.to_string())),
        }
    }

    /// Whether client `id` is still receiving a snapshot: the session sends it nothing of the
    /// batches until it has the whole snapshot.
    pub fn syncing(&self, id: u32) -> bool {
        self.transfers.contains_key(&id)
    }
}

fn chunks_to(id: u32, chunks: Vec<SnapshotChunk>) -> Vec<Outgoing> {
    chunks.into_iter().map(|c| Outgoing::To(id, ServerMsg::SnapshotChunk(c))).collect()
}
