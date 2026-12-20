//! The stand-in's lifecycle events (`GET /1.0/events?type=lifecycle&project=…`): each listener
//! is a websocket that gets every lifecycle event of its project sent from then on, as Incus
//! renders one, until it closes, until Incus's daemon goes ([`Listeners::close`]), or until the
//! stand-in stops, after which none joins ([`Listeners::stop`]). It's pinged as it joins and each
//! time it says nothing for a while, every [`PING`] as Incus 6.0.4 pings one or as often as the
//! test says ([`Listeners::ping_every`]), and let go once it leaves more than [`UNANSWERED`]
//! pings unanswered, as Incus lets one go (`internal/server/events/connections.go`). The
//! stand-in sees its pongs ("pong events of <project>").

use std::io;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::json;
use tungstenite::Message;

use super::conn::Conn;
use super::{Request, Shared};

/// How long a listener may say nothing before Incus pings it.
const PING: Duration = Duration::from_secs(10);
/// How many pings a listener may leave unanswered, as Incus lets it.
const UNANSWERED: u32 = 2;

pub(super) struct Listeners {
    /// Each listener joined; none once the stand-in has stopped, when none joins.
    joined: Mutex<Option<Vec<Listener>>>,
    /// How long a listener joining may say nothing before it's pinged.
    every: Mutex<Duration>,
}

impl Default for Listeners {
    fn default() -> Listeners {
        Listeners {
            joined: Mutex::new(Some(Vec::new())),
            every: Mutex::new(PING),
        }
    }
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
            let mut kept = self.joined.lock();
            let Some(joined) = kept.as_mut() else {
                return;
            };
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
        let every = *self.every.lock();
        let _ = thread::Builder::new()
            .name("incus-standin-events".to_owned())
            .spawn(move || listen(&shared, &conn, &project, every));
    }

    /// Pings each listener joining from now on whenever it says nothing for `every`.
    pub fn ping_every(&self, every: Duration) {
        *self.every.lock() = every;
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
        for listener in self.joined.lock().iter().flatten() {
            if listener.project == project {
                listener.conn.text(&text);
            }
        }
    }

    /// Closes every listener, as Incus's daemon going closes its connections.
    pub fn close(&self) {
        for listener in self.joined.lock().iter().flatten() {
            listener.conn.shutdown();
        }
    }

    /// Closes every listener, as the stand-in stops, and keeps none from then on: none joins.
    pub fn stop(&self) {
        for listener in self.joined.lock().take().into_iter().flatten() {
            listener.conn.shutdown();
        }
    }
}

/// Reads what the listener `conn` of `project`'s events sends, its pongs, pinging it whenever it
/// says nothing for `every`, until it closes or leaves more than [`UNANSWERED`] pings
/// unanswered, then lets it go.
fn listen(shared: &Shared, conn: &Arc<Conn>, project: &str, every: Duration) {
    if let Some(mut socket) = conn.reader()
        && socket.get_ref().set_read_timeout(Some(every)).is_ok()
    {
        let mut unanswered = 1;
        loop {
            match socket.read() {
                Ok(Message::Pong(_)) => {
                    unanswered = 0;
                    shared.event(format!("pong events of {project}"));
                }
                Err(tungstenite::Error::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {
                    if unanswered > UNANSWERED {
                        conn.shutdown();
                        break;
                    }
                    conn.ping();
                    unanswered += 1;
                }
                Ok(Message::Close(_)) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }
    if let Some(joined) = shared.listeners.joined.lock().as_mut() {
        joined.retain(|listener| !Arc::ptr_eq(&listener.conn, conn));
    }
}
