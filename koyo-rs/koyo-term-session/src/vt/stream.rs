//! What reaches the VT thread from the daemon: the snapshot it restores its engine from, the
//! output that follows, which carries on where the engine is across a stream that ended and
//! one attached again, and what the session hears of the terminal.

use koyo_term_api::EventKind;
use koyo_term_api::client::{Frame, Output, SnapshotChunk};
use koyo_term_engine::{Engine, Size};

use super::{Thread, Update};
use crate::client::Stream;

impl Thread {
    pub(super) fn stream(&mut self, message: Stream) {
        match message {
            Stream::Frame(Frame::Output(output)) => self.output(&output),
            Stream::Frame(Frame::Snapshot(chunk)) => self.snapshot(&chunk),
            Stream::Frame(Frame::Lagging) => {
                let _ = self.updates.unbounded_send(Update::Lagging);
            }
            Stream::Frame(Frame::Refused(error)) => {
                log::info!("{}: refused: {}", self.name, error.message);
            }
            Stream::Event(kind) => self.event(kind),
            Stream::Disconnected => {
                let _ = self.updates.unbounded_send(Update::Disconnected);
            }
        }
    }

    fn event(&mut self, kind: Box<EventKind>) {
        let size = match &*kind {
            EventKind::Size { size, .. } => Some(*size),
            _ => None,
        };
        let _ = self.updates.unbounded_send(Update::Event(kind));
        if let Some(size) = size {
            self.resize_engine(size);
        }
    }

    pub(super) fn resize_engine(&mut self, size: koyo_term_api::Size) {
        if let Some(engine) = &mut self.engine
            && (engine.cols(), engine.rows()) != (size.cols, size.rows)
        {
            let resized = Size {
                cols: size.cols,
                rows: size.rows,
                cell_width_px: size.cell_width_px,
                cell_height_px: size.cell_height_px,
            };
            if let Err(error) = engine.resize(resized) {
                log::warn!("couldn't resize the view's engine: {error}");
            }
            self.dirty = true;
        }
    }

    fn output(&mut self, output: &Output) {
        let end = output.offset + output.bytes.len() as u64;
        if end <= self.offset {
            return;
        }
        if self.engine.is_none() {
            match Engine::new(Size::cells(80, 24), self.history) {
                Ok(engine) => self.engine = Some(engine),
                Err(error) => return log::error!("couldn't make an engine: {error}"),
            }
            self.apply_colors();
        }
        let skip = self.offset.saturating_sub(output.offset) as usize;
        if let Some(engine) = &mut self.engine {
            engine.write(&output.bytes[skip.min(output.bytes.len())..]);
        }
        self.reached(end);
        self.effects();
        self.dirty = true;
    }

    fn snapshot(&mut self, chunk: &SnapshotChunk) {
        if chunk.chunk == 0 {
            self.snapshot.clear();
        }
        self.snapshot.extend_from_slice(&chunk.bytes);
        if chunk.chunk + 1 < chunk.of {
            return;
        }
        let bytes = std::mem::take(&mut self.snapshot);
        let restored = if bytes.is_empty() {
            Engine::new(Size::cells(80, 24), self.history)
        } else {
            Engine::restore(&bytes)
        };
        match restored {
            Ok(engine) => {
                log::debug!("{}: restored a snapshot at {}", self.name, chunk.offset);
                self.engine = Some(engine);
                self.reached(chunk.offset);
                self.apply_colors();
                if let Some(engine) = &mut self.engine {
                    engine.take_effects();
                }
                self.dirty = true;
            }
            Err(error) => log::error!("couldn't restore the terminal's snapshot: {error}"),
        }
    }

    /// Where the engine is, for the view to attach again from.
    fn reached(&mut self, offset: u64) {
        self.offset = offset;
        *self.slot.offset.lock() = Some(offset);
    }
}
