//! The lifecycle events of the client's project (`GET /1.0/events?type=lifecycle`), which Incus
//! sends on a websocket, each a JSON message, from when the websocket is joined: what happened
//! to an object of the project, an instance started, ready or stopped among them. Whoever reads
//! answers Incus's pings, as the next read sends the pong a ping asks for.

use std::io;
use std::os::unix::net::UnixStream;
use std::time::Instant;

use serde::Deserialize;
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use crate::websocket::{self, into_io};
use crate::{Client, IncusError};

/// The lifecycle events of a project, as they come.
pub struct Events {
    what: String,
    websocket: WebSocket<UnixStream>,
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
        let websocket = WebSocket::from_partially_read(stream, early, Role::Client, None);
        Ok(Events { what, websocket })
    }
}

impl Events {
    /// The next event, waiting for it until `deadline`: none once `deadline` has passed.
    pub fn next(&mut self, deadline: Instant) -> Result<Option<Lifecycle>, IncusError> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            (self.websocket.get_ref().set_read_timeout(Some(left)))
                .map_err(|error| IncusError::connection(&self.what, &error))?;
            let message = match self.websocket.read() {
                Ok(message) => message,
                Err(tungstenite::Error::Io(error)) if timed_out(&error) => continue,
                Err(error) => return Err(IncusError::connection(&self.what, &into_io(error))),
            };
            let event = match message {
                Message::Text(text) => serde_json::from_slice::<Event>(text.as_bytes()),
                Message::Binary(bytes) => serde_json::from_slice::<Event>(&bytes),
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => continue,
                Message::Close(_) => {
                    let closed = io::Error::new(io::ErrorKind::ConnectionAborted, "Incus closed it");
                    return Err(IncusError::connection(&self.what, &closed));
                }
            };
            return event.map(|event| Some(event.metadata)).map_err(|error| {
                IncusError::answer(&self.what, format!("an event not as its API says: {error}"))
            });
        }
    }
}

/// Whether a read failed only as its time ran out, which a Unix socket says as `WouldBlock`.
fn timed_out(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::WouldBlock
}
