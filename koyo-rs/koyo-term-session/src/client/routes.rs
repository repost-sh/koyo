//! Where the frames of each terminal a connection attached go: to every view of it, or held
//! for a view whose attach answer hasn't been read yet.

use std::collections::{HashMap, HashSet};

use crossbeam_channel::Sender;
use koyo_term_wire::Handle;

use super::Stream;

/// Frames held for an index nobody claimed yet, past which they're dropped: the attach
/// answer and its first frames race, but never by this much.
const EARLY_LIMIT: usize = 64 << 20;

#[derive(Default)]
pub(super) struct Routes {
    /// Every view of the terminal attached at an index: the daemon gives a connection one
    /// index per terminal, however many views attach it.
    pub(super) streams: HashMap<u32, Vec<Sender<Stream>>>,
    /// How many views hold each index; the daemon is told to detach when the last lets go.
    holders: HashMap<u32, usize>,
    pub(super) by_handle: HashMap<Handle, u32>,
    /// Frames that arrived before their attach answer was read.
    pub(super) early: HashMap<u32, Vec<Stream>>,
    pub(super) early_bytes: usize,
    /// Indices shown that another view is attaching: what arrives is kept for it too, as the
    /// daemon sends its snapshot before answering.
    pub(super) expecting: HashSet<u32>,
    /// Indices given up: what still arrives for them is dropped.
    retired: HashSet<u32>,
}

impl Routes {
    pub(super) fn route(&mut self, index: u32, stream: Stream) {
        if let Some(views) = self.streams.get_mut(&index) {
            views.retain(|tx| tx.send(stream.clone()).is_ok());
            if !self.expecting.contains(&index) {
                return;
            }
        } else if self.retired.contains(&index) {
            return;
        }
        let len = weight(&stream);
        if self.early_bytes + len > EARLY_LIMIT {
            log::warn!("dropping frames for attach {index}, which nobody claimed");
            return;
        }
        self.early_bytes += len;
        self.early.entry(index).or_default().push(stream);
    }

    /// A view attaches `handle`, which this connection may show already: the index it has.
    pub(super) fn expect(&mut self, handle: &Handle) -> Option<u32> {
        let index = *self.by_handle.get(handle)?;
        self.expecting.insert(index);
        Some(index)
    }

    /// The attach `expect` was for failed: nothing more is kept for it.
    pub(super) fn unexpect(&mut self, index: Option<u32>) {
        if let Some(index) = index {
            self.expecting.remove(&index);
            self.take_early(index);
        }
    }

    pub(super) fn claim(&mut self, index: u32, handle: Handle, tx: Sender<Stream>) {
        for stream in self.take_early(index) {
            let _ = tx.send(stream);
        }
        self.expecting.remove(&index);
        self.retired.remove(&index);
        self.streams.entry(index).or_default().push(tx);
        *self.holders.entry(index).or_default() += 1;
        self.by_handle.insert(handle, index);
    }

    /// One view lets the index go; whether it was the last, and the index retired.
    pub(super) fn release(&mut self, index: u32) -> bool {
        let holders = self.holders.entry(index).or_default();
        *holders = holders.saturating_sub(1);
        if *holders > 0 {
            return false;
        }
        self.retire(index);
        true
    }

    fn retire(&mut self, index: u32) {
        self.streams.remove(&index);
        self.holders.remove(&index);
        self.by_handle.retain(|_, at| *at != index);
        self.take_early(index);
        self.retired.insert(index);
    }

    fn take_early(&mut self, index: u32) -> Vec<Stream> {
        let early = self.early.remove(&index).unwrap_or_default();
        let len: usize = early.iter().map(weight).sum();
        self.early_bytes = self.early_bytes.saturating_sub(len);
        early
    }
}

/// The bytes a frame holds, as the early frames are counted.
fn weight(stream: &Stream) -> usize {
    match stream {
        Stream::Output(output) => output.bytes.len(),
        Stream::Snapshot(chunk) => chunk.bytes.len(),
        _ => 0,
    }
}
