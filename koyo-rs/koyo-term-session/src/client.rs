//! A client of a daemon: the app's own, which it starts when none runs (`koyo_term::OwnTerminals`),
//! or a host's, which it only connects to, through its gateway or, from a phone, on the phone's one
//! connection to the host. One session at a time: a thread hands its events to whoever subscribed
//! and to the views of the terminal each is of (`routes`). Every view is attached on a stream of
//! its own, which it owns ([`Feed`]). Whatever asks once the session is gone opens another, each
//! over a pipe of its own, and each new one is told as `Notice::Reachable`: the views attached
//! through the one before attach again from where they were.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crossbeam_channel::Receiver;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use koyo_frame::Behind;
use koyo_rpc::channel::Pipe;
use koyo_term_api::client::{Frame, Reading, Typist};
use koyo_term_api::{
    AttachMode, ClientError, ClientKind, Connection, Event, EventKind, Handle, Hello, LogFrom,
    LogKind, LogRead, Size, TerminalRecord, Theme, Welcome,
};
use parking_lot::Mutex;
use tonic::transport::Channel;

use routes::Routes;

mod routes;

/// What reaches a view's VT thread from the daemon.
#[derive(Clone, Debug)]
pub enum Stream {
    /// What the view's own stream brings.
    Frame(Frame),
    /// What the session heard of the terminal.
    Event(Box<EventKind>),
    /// The view's stream, or the session, ended: the terminal must be attached again.
    Disconnected,
}

/// What a subscriber hears.
#[derive(Clone, Debug)]
pub enum Notice {
    Event(Box<Event>),
    /// The session ended; whatever was attached must be attached again.
    Disconnected,
    /// A session was opened: what waits for the daemon may ask it again.
    Reachable,
}

/// What the client found when it last tried the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Presence {
    /// Nothing asked it yet.
    Unasked,
    Online,
    /// It couldn't be reached, or its session was lost.
    Offline,
    /// It lacks a call this side makes: it is behind.
    Behind(Behind),
    /// The app's own daemon is another build's, which `koyo_term::OwnTerminals` replaces.
    OtherBuild,
}

/// A terminal attached for one view.
pub struct Attachment {
    pub record: TerminalRecord,
    /// Which of the session's views this is, which `TermClient::detach` lets go.
    pub view: u64,
    /// Where in the terminal's output the stream begins.
    pub offset: u64,
    pub stream: Feed,
    /// What the view types into the terminal, and sizes it, through.
    pub typist: Typist,
}

/// A view's own stream of its terminal, which lasts as long as this is kept: what the stream
/// brings, and what the session hears of the terminal, for the view's VT thread to read.
pub struct Feed {
    pub(crate) frames: Receiver<Frame>,
    /// `Stream::Event`s, then `Stream::Disconnected` when the session ends.
    pub(crate) events: Receiver<Stream>,
    /// Lets the stream go as it's dropped.
    pub(crate) _reading: Reading,
    /// The history its view's engine keeps when it starts afresh, as much as a client of its
    /// kind keeps (`vt::history`).
    pub(crate) history: usize,
}

/// Gives a pipe to a host's daemon through a local socket, however it's reached: what the app
/// hands a client that only connects (`TermClient::over`), so whoever hands one over names no
/// socket.
pub type Connector = Box<dyn Fn() -> io::Result<std::os::unix::net::UnixStream> + Send + Sync>;

/// Opens a session with a daemon as `hello` says, over a pipe of its own: the app's own as it
/// opens them (`koyo_term_control::OwnDaemon::connection`), started when none runs and taken
/// only when it's this build's, or a host's, whose build is the host's own, through a pipe of
/// whatever kind ([`TermClient::over`]). The session, and the events it hears.
pub type Connect = Box<
    dyn Fn(&Hello) -> Result<(Arc<Connection>, Receiver<Event>), ClientError> + Send + Sync,
>;

pub struct TermClient {
    connect: Connect,
    /// What every session says first.
    hello: Hello,
    live: Mutex<Option<Live>>,
    presence: Mutex<Presence>,
    subscribers: Arc<Mutex<Vec<UnboundedSender<Notice>>>>,
    /// The app's theme, which every daemon this client connects to is told.
    theme: Mutex<Option<Theme>>,
    /// The number the next view is known by, in this session or any after it: a view of a
    /// session gone that lets go can't name a view of the one now.
    next_view: AtomicU64,
}

struct Live {
    connection: Arc<Connection>,
    routes: Arc<Mutex<Routes>>,
}

impl TermClient {
    /// The app's client of its own daemon, which `connection` connects to, starting it when
    /// none runs, as Koyo's `release`. Nothing connects until the first request.
    pub fn own(connection: Connect, release: &str) -> Arc<TermClient> {
        TermClient::reaching(connection, ClientKind::App, "koyo", release)
    }

    /// A client of a host's daemon, which it reaches through the pipe `connect` opens and never
    /// starts or stops, as Koyo's `release`. Nothing connects until the first request.
    pub fn over<P: Into<Pipe>>(
        connect: impl Fn() -> io::Result<P> + Send + Sync + 'static,
        release: &str,
    ) -> Arc<TermClient> {
        TermClient::over_as(ClientKind::App, connect, release)
    }

    /// A client of a host's daemon, as [`over`](TermClient::over) makes one, whose hello says
    /// it is a client of `kind`: a phone's says `ClientKind::Mobile`.
    pub fn over_as<P: Into<Pipe>>(
        kind: ClientKind,
        connect: impl Fn() -> io::Result<P> + Send + Sync + 'static,
        release: &str,
    ) -> Arc<TermClient> {
        let connection: Connect = Box::new(move |hello| {
            let pipe = connect().map_err(ClientError::Offline)?;
            Connection::on(pipe, hello)
        });
        TermClient::reaching(connection, kind, "koyo", release)
    }

    /// A client of a host's daemon, as [`over_as`](TermClient::over_as) makes one, whose every
    /// session is opened on the channel `connect` gives: a connection to the host that other
    /// clients share, as a phone's connection to a host's gateway carries every client of that
    /// host.
    pub fn on_channels(
        kind: ClientKind,
        connect: impl Fn() -> io::Result<Channel> + Send + Sync + 'static,
        release: &str,
    ) -> Arc<TermClient> {
        TermClient::on_channels_named(kind, "koyo", connect, release)
    }

    /// Like [`on_channels`](TermClient::on_channels), naming the client as `name` in its hello.
    pub fn on_channels_named(
        kind: ClientKind,
        name: &str,
        connect: impl Fn() -> io::Result<Channel> + Send + Sync + 'static,
        release: &str,
    ) -> Arc<TermClient> {
        let connection: Connect = Box::new(move |hello| {
            let channel = connect().map_err(ClientError::Offline)?;
            Connection::on_channel(channel, hello)
        });
        TermClient::reaching(connection, kind, name, release)
    }

    fn reaching(connect: Connect, kind: ClientKind, name: &str, release: &str) -> Arc<TermClient> {
        let mut hello = Hello::new(kind, name, release);
        hello.snapshot_format = Some(koyo_term_engine::snapshot_format());
        Arc::new(TermClient {
            connect,
            hello,
            live: Mutex::new(None),
            presence: Mutex::new(Presence::Unasked),
            subscribers: Arc::default(),
            theme: Mutex::new(None),
            next_view: AtomicU64::new(0),
        })
    }

    /// What every session says first.
    pub fn hello(&self) -> &Hello {
        &self.hello
    }

    /// Every event of every terminal, word when the session ends, and when one is opened.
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
        self.with_live(|live| Ok(live.connection.welcome().clone()))
    }

    /// Opens a session now when none is open, as a view that lost its terminal asks: a session
    /// opened is told every subscriber as `Notice::Reachable`. Blocks like a call.
    pub fn reach(&self) -> Result<(), ClientError> {
        self.with_live(|_| Ok(()))
    }

    /// The complete lines of one of terminal `handle`'s logs from `from` on, about `max_bytes`
    /// of them, asked of the daemon, whose files these are. Blocks like a call.
    pub fn read_log(
        &self,
        handle: &Handle,
        kind: LogKind,
        from: LogFrom,
        max_bytes: u32,
    ) -> Result<LogRead, ClientError> {
        self.connection_now()?
            .read_log(handle, kind, from, max_bytes)
    }

    /// The PNG of terminal `handle`'s screenshot at `path`, as its screenshots log names it.
    /// Blocks like a call.
    pub fn screenshot(&self, handle: &Handle, path: &str) -> Result<Vec<u8>, ClientError> {
        self.connection_now()?.read_screenshot(handle, path)
    }

    /// Keeps `theme` for the daemon to tell every terminal's program, in every session from
    /// now on; whether it changed, when `send_theme` tells the daemon connected now.
    pub fn keep_theme(&self, theme: Theme) -> bool {
        self.theme.lock().replace(theme) != Some(theme)
    }

    /// Tells the daemon connected now `theme`; one connected later is told the theme kept as
    /// it connects. Blocks like a call.
    pub fn send_theme(&self, theme: Theme) {
        if let Some(connection) = self.connection() {
            tell_theme(&connection, theme);
        }
    }

    /// The session with the daemon, while it's open.
    pub fn connection(&self) -> Option<Arc<Connection>> {
        (self.live.lock().as_ref())
            .filter(|live| !live.connection.is_closed())
            .map(|live| Arc::clone(&live.connection))
    }

    /// The session with the daemon, opened now if none is open: every call of the daemon's is
    /// made on it, and blocks, so off the UI thread.
    pub fn connection_now(&self) -> Result<Arc<Connection>, ClientError> {
        self.with_live(|live| Ok(Arc::clone(&live.connection)))
    }

    /// Attaches `handle` for a view of `size`, on a stream of the view's own: it starts with a
    /// snapshot, or with the output from `since` on when it's a view that showed the terminal
    /// up to there and the daemon still holds it. An observer, which never sizes the terminal,
    /// says no size. Blocks like a call.
    pub fn attach(
        &self,
        handle: &Handle,
        size: Option<Size>,
        mode: AttachMode,
        since: Option<u64>,
    ) -> Result<Attachment, ClientError> {
        let (connection, routes) = self.with_live(|live| {
            Ok((Arc::clone(&live.connection), Arc::clone(&live.routes)))
        })?;
        let attached = connection.attach(handle, size, mode, since)?;
        let (tx, events) = crossbeam_channel::unbounded();
        let view = self.next_view.fetch_add(1, Ordering::Relaxed);
        routes.lock().show(handle, view, tx);
        Ok(Attachment {
            record: attached.record,
            view,
            offset: attached.offset,
            stream: Feed {
                frames: attached.frames,
                events,
                _reading: attached.reading,
                history: crate::vt::history(self.hello.kind),
            },
            typist: attached.typist,
        })
    }

    /// Tells view `view` of `handle` no more of what the session hears of it, as it goes. Its
    /// stream goes with its [`Feed`]; the terminal keeps running.
    pub fn detach(&self, handle: &Handle, view: u64) {
        if let Some(live) = self.live.lock().as_ref() {
            live.routes.lock().release(handle, view);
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
        let (connection, heard) = (self.connect)(&self.hello)?;
        let welcome = connection.welcome();
        log::info!(
            "connected to the terminal daemon {} of Koyo {}",
            welcome.daemon_version,
            welcome.release
        );
        let routes = Arc::new(Mutex::new(Routes::default()));
        let (for_thread, subscribers) = (Arc::clone(&routes), Arc::clone(&self.subscribers));
        std::thread::Builder::new()
            .name("term-dispatch".into())
            .spawn(move || dispatch(&heard, &for_thread, &subscribers))?;
        if let Some(theme) = *self.theme.lock() {
            tell_theme(&connection, theme);
        }
        Ok(Live { connection, routes })
    }
}

/// Hands the session's events to the views of their terminals and to every subscriber, until
/// the session ends, then tells them all.
fn dispatch(
    events: &Receiver<Event>,
    routes: &Mutex<Routes>,
    subscribers: &Mutex<Vec<UnboundedSender<Notice>>>,
) {
    while let Ok(event) = events.recv() {
        let kind = Stream::Event(Box::new(event.kind.clone()));
        routes.lock().route(&event.handle, &kind);
        subscribers.lock().retain(|tx| {
            tx.unbounded_send(Notice::Event(Box::new(event.clone())))
                .is_ok()
        });
    }
    log::warn!("the terminal daemon's session ended");
    routes.lock().disconnected();
    subscribers
        .lock()
        .retain(|tx| tx.unbounded_send(Notice::Disconnected).is_ok());
}

fn tell_theme(connection: &Connection, theme: Theme) {
    if let Err(error) = connection.set_theme(theme) {
        log::warn!("couldn't tell the terminal daemon the theme: {error}");
    }
}

#[cfg(test)]
mod tests;
