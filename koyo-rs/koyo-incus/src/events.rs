//! The lifecycle events of the client's project (`GET /1.0/events?type=lifecycle`), which Incus
//! sends on a websocket, each a JSON message, from when the websocket is joined: what happened
//! to an object of the project, an instance started, ready or stopped among them. The
//! websocket's own thread reads them as they come, answering Incus's pings all the while, so
//! they're followed however long their follower is busy elsewhere: Incus 6.0.4 pings a listener
//! every 10 seconds and lets go of one that leaves more than two unanswered
//! (`internal/server/events/connections.go`).

use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Instant;

use serde::Deserialize;
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use crate::websocket::{self, into_io};
use crate::{Client, IncusError};

/// The lifecycle events of a project, as they come.
pub struct Events {
    what: String,
    /// What the websocket's thread read, in order, and last how the websocket ended.
    read: Receiver<Result<Lifecycle, IncusError>>,
    /// The websocket's connection, shut down as the events are let go, which ends its thread.
    stream: UnixStream,
}

/// A lifecycle event: what happened (`instance-ready`), and to what, where Incus names it: an
/// instance's events name the instance, but a snapshot's, an image's or a profile's name
/// nothing, as Incus leaves the name out when it has none to give.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Lifecycle {
    pub action: String,
    pub name: Option<String>,
}

/// An event, as Incus renders it.
#[derive(Deserialize)]
struct Event {
    metadata: Lifecycle,
}

impl Client {
    /// Follows the lifecycle events of the client's project from now on: each that happens once
    /// this returns is read, in order.
    pub fn lifecycle_events(&self) -> Result<Events, IncusError> {
        let what = format!("follow the lifecycle events of project {}", self.project);
        let target = self.scoped(&["events"]).query("type", "lifecycle");
        let (stream, early) = websocket::join(self, &what, &target)?;
        let broken = |error: io::Error| IncusError::connection(&what, &error);
        let reading = stream.try_clone().map_err(broken)?;
        let websocket = WebSocket::from_partially_read(reading, early, Role::Client, None);
        let (sent, read) = mpsc::channel();
        let following = what.clone();
        thread::Builder::new()
            .name("incus-events".to_owned())
            .spawn(move || follow(websocket, &following, &sent))
            .map_err(broken)?;
        Ok(Events { what, read, stream })
    }
}

impl Events {
    /// The next event, waiting for it until `deadline`: none once `deadline` has passed.
    pub fn next(&mut self, deadline: Instant) -> Result<Option<Lifecycle>, IncusError> {
        let left = deadline.saturating_duration_since(Instant::now());
        match self.read.recv_timeout(left) {
            Ok(read) => read.map(Some),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(closed(&self.what)),
        }
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Reads `websocket`'s events, the follow `what`, into `sent` until it closes or fails, which
/// is sent last, or its events are let go. Each read sends the pong a ping it read asks for.
fn follow(
    mut websocket: WebSocket<UnixStream>,
    what: &str,
    sent: &Sender<Result<Lifecycle, IncusError>>,
) {
    loop {
        let read = match websocket.read() {
            Ok(Message::Text(text)) => event(what, text.as_bytes()),
            Ok(Message::Binary(bytes)) => event(what, &bytes),
            Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => continue,
            Ok(Message::Close(_)) => Err(closed(what)),
            Err(error) => Err(IncusError::connection(what, &into_io(error))),
        };
        let ended = read.is_err();
        if sent.send(read).is_err() || ended {
            return;
        }
    }
}

/// The lifecycle event `message` renders, read for the follow `what`.
fn event(what: &str, message: &[u8]) -> Result<Lifecycle, IncusError> {
    let event = serde_json::from_slice::<Event>(message).map_err(|error| {
        IncusError::answer(what, format!("an event not as its API says: {error}"))
    })?;
    Ok(event.metadata)
}

/// That Incus closed the follow `what`.
fn closed(what: &str) -> IncusError {
    let closed = io::Error::new(io::ErrorKind::ConnectionAborted, "Incus closed it");
    IncusError::connection(what, &closed)
}
