//! The connection's writing half: one thread writes the frames callers queue, in the order
//! they queued them, so typing, pastes and requests reach the daemon in order and no caller
//! waits on the socket. A write that waits `WRITE_LIMIT` on a peer that doesn't read ends
//! the connection, both halves, so the reader sees it end and its requests fail.

use std::net::Shutdown;

use crossbeam_channel::{Receiver, Sender, unbounded};
use koyo_frame::Stream;

use super::{ClientError, WRITE_LIMIT};

pub(super) struct Writer {
    frames: Sender<Vec<u8>>,
}

impl Writer {
    /// Starts the writing thread on `stream`.
    pub(super) fn start(mut stream: Box<dyn Stream>) -> std::io::Result<Writer> {
        stream.set_write_timeout(Some(WRITE_LIMIT))?;
        let (frames, queued) = unbounded();
        std::thread::Builder::new()
            .name("term-client-write".into())
            .spawn(move || drain(stream.as_mut(), &queued))?;
        Ok(Writer { frames })
    }

    /// Queues one or more whole frames; the connection ended when the thread has.
    pub(super) fn send(&self, frames: Vec<u8>) -> Result<(), ClientError> {
        if self.frames.send(frames).is_err() {
            return Err(ClientError::Closed);
        }
        Ok(())
    }
}

fn drain(stream: &mut dyn Stream, queued: &Receiver<Vec<u8>>) {
    while let Ok(frames) = queued.recv() {
        if let Err(error) = stream.write_all(&frames) {
            log::warn!("the connection ends, a write failed: {error}");
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
    }
}
