//! One connection, on a thread of its own: the hello, then each call answered in the order it
//! came, while what it follows is written to it from the follows' threads; or, from a frame of
//! a fetch's (`pack`, `join`), the connection commits from another host are fetched over
//! (`moves::pipe`), which follows nothing from then on.

use std::io::{self, BufReader};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use koyo_frame::Behind;
use koyo_frame::lines::{self, FrameError};
use koyo_workspace_control::protocol::{MAX_CLIENT_FRAME, MAX_SERVER_FRAME};
use koyo_workspace_control::{
    ClientFrame, Code, DAEMON_VERSION, Failure, Hello, PROTOCOL, ServerFrame, Welcome,
};
use parking_lot::Mutex;
use serde_json::Value;

use crate::follow::Subscriber;
use crate::moves::pipe;
use crate::service::Service;

/// How long a write waits for a client that doesn't read; one that doesn't is let go.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// A connection's writing end, shared by its own thread and the follows' threads.
#[derive(Debug)]
pub struct Writer {
    stream: Mutex<UnixStream>,
}

impl Writer {
    pub fn send(&self, frame: &ServerFrame) -> Result<(), FrameError> {
        lines::write_frame(&mut &*self.stream.lock(), frame, MAX_SERVER_FRAME)
    }
}

/// Serves the connection `id` on a thread of its own.
pub fn spawn(service: &Arc<Service>, stream: UnixStream, id: u64) -> io::Result<()> {
    let service = Arc::clone(service);
    std::thread::Builder::new()
        .name(format!("workspace-client-{id}"))
        .spawn(move || serve(&service, stream, id))
        .map(drop)
}

/// Serves the connection `id` until it ends, then ends what it followed.
fn serve(service: &Arc<Service>, stream: UnixStream, id: u64) {
    match converse(service, stream, id) {
        Ok(()) => log::debug!("connection {id} ended"),
        Err(error) => log::debug!("connection {id} ended: {error:?}"),
    }
    service.follows.forget(id);
}

fn converse(service: &Arc<Service>, stream: UnixStream, id: u64) -> Result<(), FrameError> {
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let writer = Arc::new(Writer {
        stream: Mutex::new(stream.try_clone()?),
    });
    let mut reader = BufReader::new(stream);
    if !welcome(service, &mut reader, &writer)? {
        return Ok(());
    }
    let subscriber = Subscriber {
        connection: id,
        writer: Arc::clone(&writer),
    };
    while let Some(line) = lines::read_line(&mut reader, MAX_CLIENT_FRAME)? {
        match decode(&line) {
            Ok(ClientFrame::Call { id, request }) => {
                let answer = service.handle(request, &subscriber);
                writer.send(&ServerFrame::answer(id, answer))?;
            }
            Ok(ClientFrame::Hello(_)) => {
                return refuse(&writer, "The connection said hello already.");
            }
            Ok(ClientFrame::Pack { fetch }) => {
                service.follows.forget(id);
                return pipe::carry(service, reader, &writer, &fetch);
            }
            Ok(ClientFrame::Join { fetch, protocol }) => {
                service.follows.forget(id);
                return pipe::join(service, reader, &writer, &fetch, protocol);
            }
            Err((Some(id), failure)) => writer.send(&ServerFrame::answer(id, Err(failure)))?,
            Err((None, failure)) => return refuse(&writer, &failure.message),
        }
    }
    Ok(())
}

/// Reads the hello and answers it: welcomed, or told which side is behind and let go.
fn welcome(
    service: &Service,
    reader: &mut BufReader<UnixStream>,
    writer: &Writer,
) -> Result<bool, FrameError> {
    let Some(line) = lines::read_line(reader, MAX_CLIENT_FRAME)? else {
        return Ok(false);
    };
    let hello = match decode(&line) {
        Ok(ClientFrame::Hello(hello)) => hello,
        Ok(ClientFrame::Call { .. } | ClientFrame::Pack { .. } | ClientFrame::Join { .. })
        | Err(_) => {
            refuse(writer, "A connection opens with its hello.")?;
            return Ok(false);
        }
    };
    let ours = Hello::new(service.release.clone());
    if let Some(behind) = Behind::between(
        (hello.protocol, &hello.release),
        (ours.protocol, &ours.release),
    ) {
        log::info!(
            "a client of protocol {} (Koyo {}) is behind or ahead: {behind}",
            hello.protocol,
            hello.release
        );
        writer.send(&ServerFrame::Behind {
            protocol: ours.protocol,
            release: ours.release,
            behind,
        })?;
        return Ok(false);
    }
    writer.send(&ServerFrame::Welcome(Welcome {
        protocol: PROTOCOL,
        release: ours.release,
        daemon: DAEMON_VERSION,
    }))?;
    Ok(true)
}

/// Refuses the connection with `message`, which then ends.
pub fn refuse(writer: &Writer, message: &str) -> Result<(), FrameError> {
    writer.send(&ServerFrame::Error {
        id: None,
        error: Failure::new(Code::Invalid, message),
    })
}

/// Reads a client frame. One that doesn't read still gives its call's `id` when it can, so
/// the call is answered rather than the connection ended.
fn decode(line: &[u8]) -> Result<ClientFrame, (Option<u64>, Failure)> {
    serde_json::from_slice(line).map_err(|error| {
        let id = serde_json::from_slice::<Value>(line)
            .ok()
            .filter(|frame| frame["type"] == "call")
            .and_then(|frame| frame["id"].as_u64());
        (
            id,
            Failure::new(Code::Invalid, format!("The frame doesn't read: {error}")),
        )
    })
}
