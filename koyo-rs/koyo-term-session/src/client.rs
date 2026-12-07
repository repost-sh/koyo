//! A connection to a daemon (`docs/terminals.md` 7.2, step 1): the app's own, which it starts
//! when none runs (`koyo_term::OwnTerminals`), or a host's, which it only connects to, through its
//! gateway or, from a phone, over TCP (`docs/remote.md` 6.8). A dispatcher thread hands each attached terminal's stream to that
//! terminal's VT thread and every event to whoever subscribed. Whatever asks once the
//! connection is gone connects again, and each new connection is told as
//! `Notice::Reachable`: the views attached through the one before attach again from where
//! they were.

use std::io;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use koyo_frame::{Behind, Stream as Transport};
use koyo_term_wire::{
    AttachMode, ClientError, ClientKind, Connection, ErrorCode, Event, EventKind, Handle, Hello,
    LogFrom, LogKind, LogRead, Message, Output, ProtocolError, RequestBody, ResponseBody, Size,
    SnapshotChunk, TerminalRecord, Theme, Welcome,
};
use parking_lot::Mutex;

use routes::Routes;

mod routes;

/// What reaches a terminal's VT thread from the daemon.
#[derive(Clone, Debug)]
pub enum Stream {
    Output(Output),
    Snapshot(SnapshotChunk),
    /// The daemon dropped output this view was too slow for; a snapshot follows.
    Lagging,
    Event(Box<EventKind>),
    /// The connection to the daemon ended: the terminal must be attached again.
    Disconnected,
}

/// What a subscriber hears.
#[derive(Clone, Debug)]
pub enum Notice {
    Event(Box<Event>),
    /// The connection ended; whatever was attached must be attached again.
    Disconnected,
    /// A connection was made: what waits for the daemon may ask it again.
    Reachable,
}

/// What the client found when it last tried the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Nothing asked it yet.
    Unasked,
    Online,
    /// It couldn't be reached, or its connection was lost.
    Offline,
    /// It speaks another protocol, and one side is behind.
    Behind(Behind),
    /// The app's own daemon is another build's, which `koyo_term::OwnTerminals` replaces.
    OtherBuild,
}

/// A terminal attached for one view.
pub struct Attachment {
    pub record: TerminalRecord,
    pub index: u32,
    /// Where in the terminal's output the stream begins.
    pub offset: u64,
    pub stream: Receiver<Stream>,
    pub connection: Arc<Connection>,
}

/// Gives a stream to a host's daemon through a local socket, however it's reached: what the
/// app hands a client that only connects (`TermClient::over`), so whoever hands one over names
/// no socket.
pub type Connector = Box<dyn Fn() -> io::Result<UnixStream> + Send + Sync>;

/// Connects to the daemon and says the hello given, the connection's messages going to the
/// inbox given: the app's own as it makes them (`koyo_term_control::OwnDaemon::connection`),
/// started when none runs and taken only when it's this build's, or a host's, whose build is
/// the host's own, over a stream of whatever kind ([`TermClient::over`]).
pub type Connect = Box<
    dyn Fn(&Hello, Sender<Message>) -> Result<(Arc<Connection>, Welcome), ClientError>
        + Send
        + Sync,
>;

pub struct TermClient {
    connect: Connect,
    /// What every connection says first.
    hello: Hello,
    live: Mutex<Option<Live>>,
    presence: Mutex<Presence>,
    subscribers: Arc<Mutex<Vec<UnboundedSender<Notice>>>>,
    /// The app's theme, which every daemon this client connects to is told.
    theme: Mutex<Option<Theme>>,
}

struct Live {
    connection: Arc<Connection>,
    welcome: Welcome,
    routes: Arc<Mutex<Routes>>,
    /// Held across an attach or a detach and the daemon's answer, so a detach of a terminal
    /// another view is attaching can't reach the daemon after it.
    serial: Arc<Mutex<()>>,
}

impl TermClient {
    /// The app's client of its own daemon, which `connection` connects to, starting it when
    /// none runs, as Koyo's `release`. Nothing connects until the first request.
    pub fn own(connection: Connect, release: &str) -> Arc<TermClient> {
        TermClient::reaching(connection, ClientKind::App, release)
    }

    /// A client of a host's daemon, which it reaches through `connect` and never starts or
    /// stops, as Koyo's `release`. Nothing connects until the first request.
    pub fn over<S: Transport>(
        connect: impl Fn() -> io::Result<S> + Send + Sync + 'static,
        release: &str,
    ) -> Arc<TermClient> {
        TermClient::over_as(ClientKind::App, connect, release)
    }

    /// A client of a host's daemon, as [`over`](TermClient::over) makes one, whose hello says
    /// it is a client of `kind`: a phone's says `ClientKind::Mobile`.
    pub fn over_as<S: Transport>(
        kind: ClientKind,
        connect: impl Fn() -> io::Result<S> + Send + Sync + 'static,
        release: &str,
    ) -> Arc<TermClient> {
        let connection: Connect = Box::new(move |hello, inbox| {
            Connection::over(connect().map_err(ClientError::Offline)?, hello, inbox)
        });
        TermClient::reaching(connection, kind, release)
    }

    fn reaching(connect: Connect, kind: ClientKind, release: &str) -> Arc<TermClient> {
        Arc::new(TermClient {
            connect,
            hello: Hello::new(kind, "koyo", release),
            live: Mutex::new(None),
            presence: Mutex::new(Presence::Unasked),
            subscribers: Arc::default(),
            theme: Mutex::new(None),
        })
    }

    /// What every connection says first.
    pub fn hello(&self) -> &Hello {
        &self.hello
    }

    /// Every event of every terminal, word when the connection ends, and when one is made.
    pub fn subscribe(&self) -> UnboundedReceiver<Notice> {
        let (tx, rx) = unbounded();
        self.subscribers.lock().push(tx);
        rx
    }

    /// What the client found when it last tried the daemon.
    pub fn presence(&self) -> Presence {
        let presence = self.presence.lock().clone();
        if presence == Presence::Online && self.connection().is_none() {
            return Presence::Offline;
        }
        presence
    }

    /// The daemon's welcome, connecting first if need be.
    pub fn welcome(&self) -> Result<Welcome, ClientError> {
        self.with_live(|live| Ok(live.welcome.clone()))
    }

    /// Connects now when no connection is open, as a view that lost its terminal asks: a
    /// connection made is told every subscriber as `Notice::Reachable`. Blocks like
    /// `request`.
    pub fn reach(&self) -> Result<(), ClientError> {
        self.with_live(|_| Ok(()))
    }

    /// Sends a request and waits for its answer; blocks, so call it off the UI thread.
    pub fn request(&self, body: RequestBody) -> Result<ResponseBody, ClientError> {
        self.connection_now()?.request(body)
    }

    /// The complete lines of one of terminal `handle`'s logs from `from` on, about `max_bytes`
    /// of them, asked of the daemon, whose files these are (`docs/remote.md` 6.6). Blocks like
    /// `request`.
    pub fn read_log(
        &self,
        handle: &Handle,
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
    ) -> Result<LogRead, ClientError> {
        let read = RequestBody::ReadLog {
            handle: handle.clone(),
            kind,
            from,
            max_bytes,
        };
        match self.request(read)? {
            ResponseBody::Log(read) => Ok(read),
            other => Err(unexpected(&other)),
        }
    }

    /// The PNG of terminal `handle`'s screenshot at `path`, as its screenshots log names it.
    /// Blocks like `request`.
    pub fn screenshot(&self, handle: &Handle, path: &str) -> Result<Vec<u8>, ClientError> {
        let read = RequestBody::ReadScreenshot {
            handle: handle.clone(),
            path: path.to_owned(),
        };
        match self.request(read)? {
            ResponseBody::Screenshot { bytes } => Ok(bytes),
            other => Err(unexpected(&other)),
        }
    }

    /// Keeps `theme` for the daemon to tell every terminal's program, on every connection
    /// from now on; whether it changed, when `send_theme` tells the daemon connected now.
    pub fn keep_theme(&self, theme: Theme) -> bool {
        self.theme.lock().replace(theme) != Some(theme)
    }

    /// Tells the daemon connected now `theme`; one connected later is told the theme kept as
    /// it connects. Blocks like `request`.
    pub fn send_theme(&self, theme: Theme) {
        if let Some(connection) = self.connection() {
            tell_theme(&connection, theme);
        }
    }

    /// The connection to the daemon, while it's open.
    pub fn connection(&self) -> Option<Arc<Connection>> {
        (self.live.lock().as_ref())
            .filter(|live| !live.connection.is_closed())
            .map(|live| Arc::clone(&live.connection))
    }

    /// The connection to the daemon, made now if none is open.
    pub fn connection_now(&self) -> Result<Arc<Connection>, ClientError> {
        self.with_live(|live| Ok(Arc::clone(&live.connection)))
    }

    /// Attaches `handle` for a view of `size`: its stream starts with a snapshot, or with the
    /// output from `since` on when it's a view that showed the terminal up to there and the
    /// daemon still holds it.
    pub fn attach(
        &self,
        handle: &Handle,
        size: Size,
        mode: AttachMode,
        since: Option<u64>,
    ) -> Result<Attachment, ClientError> {
        let (connection, routes, serial) = self.with_live(|live| {
            let routes = Arc::clone(&live.routes);
            Ok((
                Arc::clone(&live.connection),
                routes,
                Arc::clone(&live.serial),
            ))
        })?;
        let _serial = serial.lock();
        let shared = routes.lock().expect(handle);
        let body = RequestBody::Attach {
            handle: handle.clone(),
            size: Some(size),
            mode,
            since_offset: since,
        };
        let (terminal, index, offset) = match connection.request(body) {
            Ok(ResponseBody::Attached {
                terminal,
                index,
                offset,
            }) => (terminal, index, offset),
            other => {
                routes.lock().unexpect(shared);
                return Err(other.err().unwrap_or(ClientError::Closed));
            }
        };
        let (tx, stream) = crossbeam_channel::unbounded();
        routes.lock().claim(index, handle.clone(), tx);
        Ok(Attachment {
            record: *terminal,
            index,
            offset,
            stream,
            connection,
        })
    }

    /// Lets the terminal at `index` go; the terminal keeps running. The daemon is told only
    /// when no other view of this connection still shows it. Blocks like `request`.
    pub fn detach(&self, handle: &Handle, index: u32) {
        let live = self.live.lock().as_ref().map(|live| {
            let routes = Arc::clone(&live.routes);
            (
                Arc::clone(&live.connection),
                routes,
                Arc::clone(&live.serial),
            )
        });
        let Some((connection, routes, serial)) = live else {
            return;
        };
        let _serial = serial.lock();
        if !routes.lock().release(index) {
            return;
        }
        if let Err(error) = connection.request(RequestBody::Detach {
            handle: handle.clone(),
        }) {
            log::debug!("detaching {handle}: {error}");
        }
    }

    fn with_live<T>(
        &self,
        f: impl FnOnce(&Live) -> Result<T, ClientError>,
    ) -> Result<T, ClientError> {
        let mut live = self.live.lock();
        if live.as_ref().is_none_or(|live| live.connection.is_closed()) {
            let connected = self.connect();
            *self.presence.lock() = match &connected {
                Ok(_) => Presence::Online,
                Err(ClientError::Behind(behind)) => Presence::Behind(behind.clone()),
                Err(ClientError::OtherBuild(_)) => Presence::OtherBuild,
                Err(_) => Presence::Offline,
            };
            *live = Some(connected?);
            (self.subscribers.lock()).retain(|tx| tx.unbounded_send(Notice::Reachable).is_ok());
        }
        match live.as_ref() {
            Some(live) => f(live),
            None => Err(ClientError::Closed),
        }
    }

    fn connect(&self) -> Result<Live, ClientError> {
        let (inbox, received) = koyo_term_wire::client::inbox();
        let (connection, welcome) = (self.connect)(&self.hello, inbox)?;
        log::info!(
            "connected to the terminal daemon {} of Koyo {}",
            welcome.daemon_version,
            welcome.release
        );
        let routes = Arc::new(Mutex::new(Routes::default()));
        let (for_thread, subscribers) = (Arc::clone(&routes), Arc::clone(&self.subscribers));
        std::thread::Builder::new()
            .name("term-dispatch".into())
            .spawn(move || dispatch(&received, &for_thread, &subscribers))?;
        if let Some(theme) = *self.theme.lock() {
            tell_theme(&connection, theme);
        }
        Ok(Live {
            connection,
            welcome,
            routes,
            serial: Arc::default(),
        })
    }
}

fn dispatch(
    inbox: &Receiver<Message>,
    routes: &Mutex<Routes>,
    subscribers: &Mutex<Vec<UnboundedSender<Notice>>>,
) {
    while let Ok(message) = inbox.recv() {
        match message {
            Message::Output(output) => routes.lock().route(output.index, Stream::Output(output)),
            Message::Snapshot(chunk) => routes.lock().route(chunk.index, Stream::Snapshot(chunk)),
            Message::Lagging(lagging) => routes.lock().route(lagging.index, Stream::Lagging),
            Message::Event(event) => {
                {
                    let mut routes = routes.lock();
                    if let Some(&index) = routes.by_handle.get(&event.handle) {
                        routes.route(index, Stream::Event(Box::new(event.kind.clone())));
                    }
                }
                subscribers.lock().retain(|tx| {
                    tx.unbounded_send(Notice::Event(Box::new(event.clone())))
                        .is_ok()
                });
            }
            other => log::debug!("the daemon sent an unexpected {:?} frame", other.kind()),
        }
    }
    log::warn!("the terminal daemon's connection ended");
    let streams: Vec<Sender<Stream>> = (routes.lock().streams.drain())
        .flat_map(|(_, views)| views)
        .collect();
    for tx in streams {
        let _ = tx.send(Stream::Disconnected);
    }
    subscribers
        .lock()
        .retain(|tx| tx.unbounded_send(Notice::Disconnected).is_ok());
}

fn unexpected(body: &ResponseBody) -> ClientError {
    ClientError::Protocol(ProtocolError::new(
        ErrorCode::Internal,
        format!("the daemon answered with something else: {body:?}"),
    ))
}

fn tell_theme(connection: &Connection, theme: Theme) {
    if let Err(error) = connection.request(RequestBody::Theme(theme)) {
        log::warn!("couldn't tell the terminal daemon the theme: {error}");
    }
}

#[cfg(test)]
mod tests;
