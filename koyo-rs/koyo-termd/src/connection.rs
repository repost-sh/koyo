//! One client's connection: the handshake, then its frames read and dispatched for as long
//! as it lasts, or until the daemon's stop ends its reading, and closed once what it owes the
//! client is written; and the `Client` the rest of the daemon addresses it by.

use std::collections::HashMap;
use std::io::{self, Read as _};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use koyo_daemon::Woken;
use koyo_term_control::message::decode_cbor;
use koyo_term_control::{
    Actor, ActorKind, ClientInfo, ClientKind, DAEMON_VERSION, Decoder, Event, EventKind, FrameKind,
    HANDSHAKE_LIMIT, Handle, Hello, HelloHead, Message, Outcome, PROTOCOL, ProtocolError, Response,
    ResponseBody, Speaks, Theme, Welcome,
};
use parking_lot::Mutex;

use crate::contained::TermReach;
use crate::outbound::{Lane, Outbound};
use crate::server::{Daemon, LAST_ANSWERS};

/// A client that said hello.
pub struct Client {
    pub id: u32,
    /// What it reaches, which the listener that accepted it decided.
    pub reach: TermReach,
    pub actor: Actor,
    pub info: ClientInfo,
    /// Where its hello says it runs, which `Current` reads; a held client's isn't kept.
    pub cwd: Option<PathBuf>,
    pub capabilities: Vec<String>,
    pub outbound: Outbound,
    attachments: Mutex<Attachments>,
    /// The client's theme, once it said one: the terminals it leads or opens tell it their
    /// programs.
    theme: Mutex<Option<Theme>>,
}

#[derive(Default)]
struct Attachments {
    next_index: u32,
    by_index: HashMap<u32, Handle>,
    by_handle: HashMap<Handle, (u32, Arc<Lane>)>,
}

impl Client {
    /// Queues a control message; what fails to encode is logged, since nothing on the wire
    /// could carry the failure.
    pub fn send(&self, message: &Message) {
        let mut out = Vec::new();
        match message.encode(&mut out) {
            Ok(()) => self.outbound.send(Bytes::from(out)),
            Err(error) => log::error!(
                "client {}: couldn't encode a {:?}: {error}",
                self.id,
                message.kind()
            ),
        }
    }

    pub fn respond(&self, req: u32, outcome: impl Into<Outcome>) {
        self.send(&Message::Response(Response {
            req,
            outcome: outcome.into(),
        }));
    }

    pub fn event(&self, handle: &Handle, kind: EventKind) {
        self.send(&Message::Event(Event {
            handle: handle.clone(),
            kind,
        }));
    }

    /// The index this connection's hot frames use for `handle`, allotted on first attach.
    pub fn attach(&self, handle: &Handle) -> (u32, Arc<Lane>) {
        let mut attachments = self.attachments.lock();
        if let Some((index, lane)) = attachments.by_handle.get(handle) {
            return (*index, Arc::clone(lane));
        }
        let index = attachments.next_index;
        attachments.next_index += 1;
        let lane = Arc::new(Lane::default());
        attachments.by_index.insert(index, handle.clone());
        attachments
            .by_handle
            .insert(handle.clone(), (index, Arc::clone(&lane)));
        (index, lane)
    }

    pub fn detach(&self, handle: &Handle) {
        let mut attachments = self.attachments.lock();
        if let Some((index, _)) = attachments.by_handle.remove(handle) {
            attachments.by_index.remove(&index);
        }
    }

    pub fn handle_at(&self, index: u32) -> Option<Handle> {
        self.attachments.lock().by_index.get(&index).cloned()
    }

    pub fn attached(&self) -> Vec<Handle> {
        self.attachments.lock().by_handle.keys().cloned().collect()
    }

    pub fn theme(&self) -> Option<Theme> {
        *self.theme.lock()
    }

    pub fn set_theme(&self, theme: Theme) {
        *self.theme.lock() = Some(theme);
    }

    /// Whether this client runs an engine that answers the terminal's queries itself.
    pub fn answers_queries(&self) -> bool {
        self.capabilities
            .iter()
            .any(|capability| capability == "answers_queries")
    }
}

/// Runs a connection to its end, or until the daemon's stop ends its reading, then closes it
/// once what it owes the client is written; on the connection's own thread. Its client reaches
/// what `reach` says.
pub fn serve(daemon: &Arc<Daemon>, mut stream: UnixStream, id: u32, reach: TermReach) {
    let client = match handshake(daemon, &mut stream, id, reach) {
        Ok(client) => client,
        Err(error) => {
            log::info!("connection {id} ended before it said hello: {error}");
            return;
        }
    };
    log::info!(
        "client {id} is {} ({} pid {})",
        client.actor.id,
        client.info.name,
        client.info.pid
    );
    daemon.add_client(Arc::clone(&client));
    let mut decoder = Decoder::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match daemon.wait_to_read(&stream) {
            Ok(Woken::Readable) => {}
            Ok(Woken::Stopped) => break,
            Err(error) => {
                log::warn!("client {id}: waiting to read failed: {error}");
                break;
            }
        }
        let n = match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                log::debug!("client {id}: read ended: {error}");
                break;
            }
        };
        decoder.feed(&buf[..n]);
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => match Message::decode(frame) {
                    Ok(Message::Request(request)) => daemon.request(&client, request),
                    Ok(Message::Input(input)) => daemon.input(&client, input),
                    Ok(Message::Paste(paste)) => daemon.paste(&client, paste),
                    Ok(other) => log::warn!(
                        "client {id} sent a {:?} frame, which only the daemon sends",
                        other.kind()
                    ),
                    Err(error) => {
                        log::warn!("client {id} sent a frame the daemon can't read: {error}");
                    }
                },
                Ok(None) => break,
                Err(error) => {
                    log::warn!("client {id}: closing, its stream is out of step: {error}");
                    client.outbound.close();
                    daemon.remove_client(&client);
                    return;
                }
            }
        }
        if client.outbound.is_closed() {
            break;
        }
    }
    client.outbound.close_after(Instant::now() + LAST_ANSWERS);
    daemon.remove_client(&client);
    log::info!("client {id} left");
}

/// Answers a connection that is refused before it's a client with `error`, as an answer to no
/// request, and closes it once that's written or a moment has passed.
pub fn refuse(stream: UnixStream, id: u32, error: ProtocolError) {
    match Outbound::start(stream, &id.to_string()) {
        Ok(outbound) => refused(&outbound, error),
        Err(error) => log::warn!("connection {id}: couldn't answer its refusal: {error}"),
    }
}

fn refused(outbound: &Outbound, error: ProtocolError) {
    let mut out = Vec::new();
    if Message::Response(Response {
        req: 0,
        outcome: Outcome::Err(error),
    })
    .encode(&mut out)
    .is_ok()
    {
        outbound.send(Bytes::from(out));
    }
    outbound.close_after(Instant::now() + Duration::from_secs(1));
}

/// Reads the `Hello`, answers `Welcome`, and makes the client, who reaches what `reach` says.
/// A hello in another protocol is refused, saying what the daemon speaks, read from the part of
/// it every protocol keeps.
fn handshake(
    daemon: &Arc<Daemon>,
    stream: &mut UnixStream,
    id: u32,
    reach: TermReach,
) -> io::Result<Arc<Client>> {
    stream.set_read_timeout(Some(HANDSHAKE_LIMIT))?;
    let payload = read_hello(stream)?;
    stream.set_read_timeout(None)?;
    let writer = stream.try_clone()?;
    let outbound = Outbound::start(writer, &id.to_string())?;
    let head: HelloHead = decode_cbor(FrameKind::Hello, &payload).map_err(io::Error::other)?;
    let speaks = head.speaks();
    if speaks.protocol != PROTOCOL {
        log::info!(
            "connection {id} speaks protocol {}, of Koyo {}",
            speaks.protocol,
            speaks.release
        );
        let ours = Speaks {
            protocol: PROTOCOL,
            release: daemon.host.release.to_owned(),
        };
        refused(&outbound, ProtocolError::speaks_other(ours, speaks.protocol));
        return Err(io::Error::other(format!(
            "client speaks protocol {}",
            speaks.protocol
        )));
    }
    let hello: Hello = decode_cbor(FrameKind::Hello, &payload).map_err(io::Error::other)?;
    log::info!("connection {id} is of Koyo {}", hello.client.version);
    let (actor, cwd) = match &reach {
        TermReach::Daemon => (actor_for(&hello.client, id), hello.cwd),
        TermReach::Worktree(worktree) => (worktree.actor(&hello.client, id), None),
    };
    let client = Arc::new(Client {
        id,
        reach,
        actor: actor.clone(),
        info: hello.client,
        cwd,
        capabilities: hello.capabilities,
        outbound,
        attachments: Mutex::default(),
        theme: Mutex::default(),
    });
    client.send(&Message::Welcome(Welcome {
        protocol: PROTOCOL,
        release: daemon.host.release.to_owned(),
        daemon_version: DAEMON_VERSION.to_string(),
        client_id: id,
        actor,
        features: daemon.features(),
    }));
    Ok(client)
}

/// The payload of the client's first frame, which must be a hello.
fn read_hello(stream: &mut UnixStream) -> io::Result<Bytes> {
    let mut decoder = Decoder::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "closed before hello",
            ));
        }
        decoder.feed(&buf[..n]);
        if let Some(frame) = decoder.next_frame().map_err(io::Error::other)? {
            return match frame.kind {
                FrameKind::Hello => Ok(frame.payload),
                other => Err(io::Error::other(format!(
                    "first frame was a {other:?}, not a hello"
                ))),
            };
        }
    }
}

/// Who a client is: the app's user and a command line are the person; a relay is the agent
/// behind it, named by its client name and this connection; a service of Koyo's is Koyo.
fn actor_for(info: &ClientInfo, id: u32) -> Actor {
    match info.kind {
        ClientKind::Koyo => Actor::system(),
        ClientKind::App | ClientKind::Mobile | ClientKind::Cli => Actor {
            kind: ActorKind::Human,
            id: "human".into(),
            label: "you".into(),
        },
        ClientKind::Relay => Actor {
            kind: ActorKind::Agent,
            id: format!("{}:{id:x}", info.name),
            label: info.name.clone(),
        },
    }
}

/// A quick way to say a request succeeded with nothing to add.
pub fn done() -> Outcome {
    Outcome::Ok(ResponseBody::Done)
}
