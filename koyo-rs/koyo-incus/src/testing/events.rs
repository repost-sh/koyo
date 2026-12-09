//! The stand-in's lifecycle events (`GET /1.0/events?type=lifecycle&project=…`): each listener
//! is a websocket, pinged as it joins, that gets every lifecycle event of its project sent from
//! then on, as Incus renders one, until it closes. The stand-in sees its pongs ("pong events of
//! <project>"), which its client sends only as it reads.

use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::thread;

use parking_lot::Mutex;
use serde_json::json;
use tungstenite::Message;

use super::exec::Conn;
use super::{Request, Shared};

#[derive(Default)]
pub(super) struct Listeners {
    joined: Mutex<Vec<Listener>>,
}

struct Listener {
    project: String,
    conn: Arc<Conn>,
}

impl Listeners {
    /// Takes the websocket `request` asks for, which gets its project's events from the moment
    /// its handshake is answered.
    pub fn join(&self, shared: &Arc<Shared>, request: &Request, stream: UnixStream) {
        let project = request.project();
        let conn = {
            let mut joined = self.joined.lock();
            let Some(conn) = Conn::accept(request, stream) else {
                return;
            };
            joined.push(Listener {
                project: project.clone(),
                conn: conn.clone(),
            });
            conn
        };
        let shared = shared.clone();
        let _ = thread::Builder::new()
            .name("incus-standin-events".to_owned())
            .spawn(move || listen(&shared, &conn, &project));
    }

    /// Sends the lifecycle event `action` of `project`'s object at `source` to each of the
    /// project's listeners, naming it `name` where Incus names it: Incus leaves out the name
    /// of a snapshot's, an image's or a profile's.
    pub fn send(&self, project: &str, action: &str, name: Option<&str>, source: &str) {
        let mut metadata = json!({ "action": action, "project": project, "source": source });
        if let Some(name) = name {
            metadata["name"] = name.into();
        }
        let event = json!({
            "type": "lifecycle", "project": project, "location": "none",
            "timestamp": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Nanos, true),
            "metadata": metadata,
        });
        let text = event.to_string();
        for listener in self.joined.lock().iter() {
            if listener.project == project {
                listener.conn.text(&text);
            }
        }
    }
}

/// Reads what the listener `conn` of `project`'s events sends, its pongs, until it closes, then
/// lets it go.
fn listen(shared: &Shared, conn: &Arc<Conn>, project: &str) {
    if let Some(mut socket) = conn.reader() {
        loop {
            match socket.read() {
                Ok(Message::Pong(_)) => shared.event(format!("pong events of {project}")),
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }
    let mut joined = shared.listeners.joined.lock();
    joined.retain(|listener| !Arc::ptr_eq(&listener.conn, conn));
}
