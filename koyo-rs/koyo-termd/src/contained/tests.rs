use std::fs;
use std::io::Write as _;
use std::time::Instant;

use crossbeam_channel::Receiver;
use koyo_incus::testing::Standin;
use koyo_place::Layout;
use koyo_term_control::{
    AttachMode, ClientError, ClientKind, Connection, ErrorCode, Event, EventKind, Handle, Hello,
    LogFrom, LogKind, Naming, OpenRequest, Place, Program, Selector, SendRequest, Signal, Size,
    TerminalRecord, Theme, Welcome,
};
use tokio::sync::oneshot;
use tonic::service::Routes;

use super::*;
use crate::host::Host;
use crate::host::tests::stub_shell;
use crate::registry::Registry;

mod environment;
mod moved;
mod named;
mod planted;
mod typed;

const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// A server for a test: a stand-in Incus whose containers `web` and `api` are folders of a
/// layout in the test's scratch, `web`'s checkout a worktree of its container's repository, as a
/// server's are, `api`'s a repository's own; a checkout of the server's
/// own, outside every container; and a daemon of it in this process, whose shell runs a line
/// here as a login shell would, whose `koyo` notes in `ran` how it was started each time, in `seen` the environment
/// it started with and the file of its program's it took, runs here what `koyo container exec` is
/// asked to run, and runs a chat's CLI as a program that waits.
struct Server {
    _standin: Standin,
    daemon: Arc<Daemon>,
    served: Served,
    web: PathBuf,
    api: PathBuf,
    plain: PathBuf,
    ran: PathBuf,
    seen: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.daemon.stop();
        self.daemon.finish();
    }
}

fn server(name: &str) -> Server {
    let standin = Standin::here(name).unwrap();
    let root = standin.socket.with_file_name("layout");
    fs::create_dir(&root).unwrap();
    let root = fs::canonicalize(root).unwrap();
    let folder = |name: &str| {
        let folder = root.join(name);
        fs::create_dir_all(&folder).unwrap();
        folder
    };
    let text = |folder: PathBuf| folder.into_os_string().into_string().unwrap();
    let layout = Layout {
        work: text(folder("work")),
        home: text(folder("home")),
    };
    let (api, plain, web) = (folder("work/api"), folder("plain"), folder("work/web/src"));
    let web = web.parent().unwrap().to_path_buf();
    for checkout in [&api, &plain] {
        fs::create_dir_all(checkout.join(".git")).unwrap();
        fs::write(checkout.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    }
    let repository = folder("repository.git/worktrees/web");
    fs::write(repository.join("HEAD"), "ref: refs/heads/fix-login\n").unwrap();
    let linked = format!("gitdir: {}\n", repository.display());
    fs::write(web.join(".git"), linked).unwrap();
    let (ran, seen) = (root.join("ran"), folder("seen"));
    let notes = format!(
        "printf '%s\\n' \"$*\" >> '{ran}'; /usr/bin/env > '{seen}/.helper' && mv '{seen}/.helper' '{seen}/helper'",
        ran = ran.display(),
        seen = seen.display()
    );
    let chats = r#"[ "$1" != cli-chat ] || exec /bin/sleep 60"#;
    let takes = format!(r#"[ "$1" != --environment ] || {{ cp "$2" '{seen}/.given' && mv '{seen}/.given' '{seen}/given' && rm -f "$2"; }}"#, seen = seen.display());
    let runs = format!(r#"while [ "$#" -gt 0 ] && [ "$1" != "--" ]; do {takes}; shift; done; [ "$#" -gt 0 ] || exit 3; shift; exec "$@""#);
    let koyo = stub_shell(&format!("koyo-{name}"), &format!("{notes}\n{chats}\n{runs}"));
    let shell = stub_shell("held-login", "[ \"$1\" != -lc ] || exec /bin/sh -c \"$2\"\nprintf 'PATH=/usr/bin:/bin\\0'");
    let places = Places::new(standin.client(), layout);
    let host = Host::new("0", koyo, (folder("data"), folder("term")), shell, places);
    let dir = TermDir::at(root.join("term"));
    let registry = Registry::load(dir.registry());
    let (stopper, _stopping) = koyo_daemon::stopper().unwrap();
    let daemon = Arc::new(Daemon::new(dir, registry, stopper, host));
    Server {
        _standin: standin,
        served: Served::start(&daemon),
        daemon,
        web,
        api,
        plain,
        ran,
        seen,
    }
}

/// A daemon of this process served as its listeners serve it: each connection handed to its gRPC
/// server tagged with the socket it would have come on. The server ends as this is dropped.
pub(crate) struct Served {
    accepted: Accepted<Origin>,
    _serving: oneshot::Sender<()>,
}

impl Served {
    pub(crate) fn start(daemon: &Arc<Daemon>) -> Served {
        let (accepted, incoming) = koyo_rpc::serve::accepted();
        let (serving, stopped) = oneshot::channel::<()>();
        let daemon = Arc::clone(daemon);
        let routes = move |origin: &Origin| {
            Routes::new(crate::service::service(Arc::clone(&daemon), origin.clone()))
        };
        koyo_rpc::runtime().unwrap().spawn(koyo_rpc::serve::serve(incoming, routes, async {
            let _ = stopped.await;
        }));
        Served {
            accepted,
            _serving: serving,
        }
    }

    /// A connection to the daemon's own socket.
    pub(crate) fn here(&self) -> UnixStream {
        let (ours, theirs) = UnixStream::pair().unwrap();
        self.accepted.hand(theirs, Origin::Here).unwrap();
        ours
    }

    /// A connection to `contained.sock` whose agent host's line is `line`, taken as the daemon
    /// takes one, on a thread of its own.
    fn contained(&self, daemon: &Arc<Daemon>, line: &str) -> UnixStream {
        let (mut ours, theirs) = UnixStream::pair().unwrap();
        let (daemon, accepted) = (Arc::clone(daemon), self.accepted.clone());
        std::thread::spawn(move || accept(&daemon, &accepted, theirs));
        ours.write_all(line.as_bytes()).unwrap();
        ours
    }
}

/// A session over `stream`, as `hello` says: it, the daemon's welcome, and its events.
pub(crate) fn session(
    stream: UnixStream,
    hello: &Hello,
) -> Result<(Arc<Connection>, Welcome, Receiver<Event>), ClientError> {
    let (connection, events) = Connection::on(stream, hello)?;
    let welcome = connection.welcome().clone();
    Ok((connection, welcome, events))
}

struct Client {
    connection: Arc<Connection>,
    events: Receiver<Event>,
    welcome: Welcome,
}

/// A client of `contained.sock` whose agent host's line is `line`, saying hello as `kind` from
/// `api`'s folder.
fn behind_line(server: &Server, line: &str, kind: ClientKind) -> Result<Client, ClientError> {
    over(server, server.served.contained(&server.daemon, line), kind)
}

/// A client held to `web`, whose hello says it's `kind` in `api`'s folder.
fn held(server: &Server, kind: ClientKind) -> Client {
    let line = format!("{{\"worktree\":{:?}}}\n", server.web.display().to_string());
    behind_line(server, &line, kind).unwrap()
}

/// A client of the daemon's own socket: the person's app.
fn person(server: &Server) -> Client {
    over(server, server.served.here(), ClientKind::App).unwrap()
}

fn over(server: &Server, stream: UnixStream, kind: ClientKind) -> Result<Client, ClientError> {
    let hello = Hello {
        cwd: Some(server.api.clone()),
        ..Hello::new(kind, "test", "0")
    };
    let (connection, welcome, events) = session(stream, &hello)?;
    Ok(Client {
        connection,
        events,
        welcome,
    })
}

/// A call of a session about a terminal, and what it's called, for a test that makes them all.
type Call = (&'static str, fn(&Connection, &Handle) -> Result<(), ClientError>);

impl Client {
    /// What `call` answers, or the code of the error it was answered with.
    fn ask<T>(&self, call: impl FnOnce(&Connection) -> Result<T, ClientError>) -> Result<T, ErrorCode> {
        match call(&self.connection) {
            Ok(answer) => Ok(answer),
            Err(ClientError::Protocol(error)) => Err(error.code),
            Err(other) => panic!("{other}"),
        }
    }

    fn open(&self, request: &OpenRequest) -> Result<TerminalRecord, ErrorCode> {
        self.ask(|connection| connection.open(request)).map(|(terminal, _)| terminal)
    }

    fn list(&self) -> Vec<Handle> {
        let terminals = self.ask(|connection| connection.list_terminals(None, &[])).unwrap();
        (terminals.into_iter()).map(|summary| summary.record.handle).collect()
    }

    /// The handles of the events heard until one about `handle` matches `until`.
    fn heard_until(&self, handle: &Handle, until: impl Fn(&EventKind) -> bool) -> Vec<Handle> {
        let deadline = Instant::now() + WAIT;
        let mut heard = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(event) => {
                    let done = event.handle == *handle && until(&event.kind);
                    heard.push(event.handle);
                    if done {
                        return heard;
                    }
                }
                Err(timeout) => panic!("no such event within {WAIT:?} ({timeout})"),
            }
        }
    }
}

/// A terminal called `name` at `place`, running a program that waits.
fn waiting(name: &str, place: Place) -> OpenRequest {
    let waits = ["/bin/sh", "-c", "printf 'ready\\n'; exec /bin/sleep 60"];
    OpenRequest {
        size: Some(Size::cells(60, 12)),
        ..OpenRequest::new(place, Naming::Exactly(name.into()), Program::argv(waits.map(Into::into).to_vec()))
    }
}

fn of(selector: Selector) -> Place {
    Place::worktree(selector)
}

/// Every call about one terminal, each with its name.
fn about() -> [Call; 13] {
    [
        ("attach", |c, h| c.attach(h, Some(Size::cells(60, 12)), AttachMode::Control, None).map(drop)),
        ("pin", |c, h| c.pin(h, Some((60, 12))).map(drop)),
        ("rename", |c, h| c.rename(h, Some("mine".into()), None, None)),
        ("signal", |c, h| c.signal(h, Signal::Term)),
        ("claim", |c, h| c.claim(h, true, None).map(drop)),
        ("release", |c, h| c.release(h).map(drop)),
        ("renew", |c, h| c.renew(h).map(drop)),
        ("send", |c, h| c.send(&SendRequest { handle: h.clone(), text: Some("x".into()), paste: None, keys: Vec::new(), enter: true, interrupt: false }).map(drop)),
        ("read_screen", |c, h| c.read_screen(h).map(drop)),
        ("read_stream", |c, h| c.read_stream(h, None, None).map(drop)),
        ("read_log", |c, h| c.read_log(h, LogKind::Activity, LogFrom::Tail(1024), 1024).map(drop)),
        ("read_screenshot", |c, h| c.read_screenshot(h, "screenshot.png").map(drop)),
        ("close", |c, h| c.close_terminal(h)),
    ]
}

/// A held client is an agent in its worktree whatever its hello says: it opens terminals there,
/// as an agent, `current` its worktree though its hello names another folder, and can't take a
/// terminal the person holds.
#[test]
fn a_held_client_opens_its_worktrees_terminals_as_an_agent_whatever_it_says() {
    let server = server("termd-held-agent");
    let held = held(&server, ClientKind::App);
    assert_eq!(held.welcome.actor.kind, ActorKind::Agent);
    let terminal = held.open(&waiting("agents", of(Selector::Current))).unwrap();
    assert_eq!(terminal.worktree.map(|worktree| worktree.path), Some(server.web.clone()));
    assert_eq!(terminal.created_by.kind, ActorKind::Agent);
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(server.web.join("src")),
    };
    let in_src = held.open(&waiting("in-src", place)).unwrap();
    assert_eq!(in_src.cwd, server.web.join("src"));

    let person = person(&server);
    let take = |c: &Connection| c.claim(&terminal.handle, true, None);
    person.ask(take).unwrap();
    assert_eq!(held.ask(take).map(drop), Err(ErrorCode::PersonHasControl));
    let typed = SendRequest {
        handle: terminal.handle.clone(),
        text: Some("mine".into()),
        paste: None,
        keys: Vec::new(),
        enter: true,
        interrupt: false,
    };
    assert_eq!(held.ask(|c| c.send(&typed)).map(drop), Err(ErrorCode::PersonHasControl));
}

/// Every other place a held client names is refused: another worktree by path, branch and
/// name, a checkout outside every container, no worktree, and a folder outside its own. Its own
/// it opens by a path in it, its branch, its name and `main`, as a container's checkout is its
/// repository's one.
#[test]
fn a_held_client_opens_nothing_outside_its_worktree() {
    let server = server("termd-held-places");
    let held = held(&server, ClientKind::Relay);
    let outside = |cwd: PathBuf| Place::Worktree {
        selector: Selector::Current,
        cwd: Some(cwd),
    };
    let places = [
        of(Selector::Path(server.api.clone())),
        of(Selector::Branch("main".into())),
        of(Selector::Name("api".into())),
        of(Selector::Path(server.plain.clone())),
        Place::NoWorktree { cwd: server.web.clone() },
        outside(server.api.clone()),
        outside(server.web.join("../api")),
        outside(PathBuf::from("src")),
    ];
    for place in places {
        let refused = held.open(&waiting("elsewhere", place.clone()));
        assert_eq!(refused.map(|_| ()), Err(ErrorCode::ScopeDenied), "{place:?}");
    }
    let api = Selector::Name("api".into());
    let listed = held.ask(|c| c.list_terminals(Some(&api), &[]));
    assert_eq!(listed.map(drop), Err(ErrorCode::ScopeDenied));
    for selector in [Selector::Path(server.web.join("src")), Selector::Branch("fix-login".into()), Selector::Name("web".into()), Selector::Main] {
        let opened = held.open(&waiting("here", of(selector.clone())));
        assert_eq!(opened.map(|terminal| terminal.worktree.map(|worktree| worktree.path)), Ok(Some(server.web.clone())), "{selector:?}");
    }
}

/// A terminal of another worktree is no terminal to a held client: every request naming it is
/// answered as of one that doesn't exist, and it runs on, named as it was.
#[test]
fn a_held_client_reaches_no_terminal_of_another_worktree() {
    let server = server("termd-held-handles");
    let person = person(&server);
    let theirs = person.open(&waiting("theirs", of(Selector::Path(server.api.clone())))).unwrap();
    let held = held(&server, ClientKind::Relay);
    for (name, call) in about() {
        let answer = held.ask(|c| call(c, &theirs.handle));
        assert_eq!(answer, Err(ErrorCode::TerminalNotFound), "{name}");
    }
    let record = server.daemon.record(&theirs.handle).unwrap();
    assert_eq!((record.name.as_str(), record.pid.is_some()), ("theirs", true));
}

/// A held client lists and hears its own worktree's terminals alone while another's run.
#[test]
fn a_held_client_lists_and_hears_its_worktrees_terminals_alone() {
    let server = server("termd-held-lists");
    let person = person(&server);
    let held = held(&server, ClientKind::Relay);
    let mine = held.open(&waiting("mine", of(Selector::Current))).unwrap();
    let theirs = person.open(&waiting("theirs", of(Selector::Path(server.api.clone())))).unwrap();
    person.ask(|c| c.rename(&theirs.handle, Some("renamed".into()), None, None)).unwrap();
    let last = held.open(&waiting("last", of(Selector::Current))).unwrap();
    let heard = held.heard_until(&last.handle, |kind| matches!(kind, EventKind::Opened { .. }));
    assert!(heard.iter().all(|handle| *handle != theirs.handle), "{heard:?}");
    let mut listed = held.list();
    listed.sort_by(|one, other| one.as_str().cmp(other.as_str()));
    let mut own = [mine.handle, last.handle];
    own.sort_by(|one, other| one.as_str().cmp(other.as_str()));
    assert_eq!(listed, own);
    let worktrees = held.ask(Connection::list_worktrees).unwrap();
    let paths: Vec<_> = worktrees.into_iter().map(|summary| summary.worktree.path).collect();
    assert_eq!(paths, std::slice::from_ref(&server.web));
    assert_eq!(person.list().len(), 3);
}

/// A chat's program is the agent host's to start, and runs on the host: a held client neither
/// opens one nor sees, acts on or runs again a chat's terminal of its worktree.
#[test]
fn a_held_client_starts_and_reaches_no_chats_program() {
    let server = server("termd-held-chats");
    let chat = Program::Chat(koyo_term_control::CliChat {
        provider: "claude".into(),
        id: "0b5e6f0a-6a3c-4c58-9d0e-0d3a3f0f7a11".into(),
    });
    let held = held(&server, ClientKind::Relay);
    let asked = OpenRequest::new(of(Selector::Current), Naming::Exactly("chat".into()), chat.clone());
    assert_eq!(held.open(&asked).map(|_| ()), Err(ErrorCode::ScopeDenied));

    let person = person(&server);
    let opened = OpenRequest::new(of(Selector::Path(server.web.clone())), Naming::Exactly("cli".into()), chat);
    let terminal = person.open(&opened).unwrap();
    for (name, call) in about() {
        let answer = held.ask(|c| call(c, &terminal.handle));
        assert_eq!(answer, Err(ErrorCode::TerminalNotFound), "{name}");
    }
    let mine = held.open(&waiting("mine", of(Selector::Current))).unwrap();
    assert_eq!(held.list(), std::slice::from_ref(&mine.handle));
    let worktrees = held.ask(Connection::list_worktrees).unwrap();
    let counted: Vec<_> = worktrees.into_iter().map(|summary| summary.terminals).collect();
    assert_eq!(counted, [1]);
    let heard = held.heard_until(&mine.handle, |kind| matches!(kind, EventKind::Opened { .. }));
    assert!(heard.iter().all(|handle| *handle != terminal.handle), "{heard:?}");

    person.ask(|c| c.signal(&terminal.handle, Signal::Kill)).unwrap();
    person.heard_until(&terminal.handle, |kind| matches!(kind, EventKind::Exited { .. }));
    let again = OpenRequest {
        program: None,
        respawn: true,
        ..waiting("cli", of(Selector::Current))
    };
    assert_eq!(held.open(&again).map(|_| ()), Err(ErrorCode::ScopeDenied));
    let own = OpenRequest {
        respawn: true,
        ..waiting("cli", of(Selector::Current))
    };
    assert_eq!(held.open(&own).map(|_| ()), Err(ErrorCode::ScopeDenied));
    assert!(server.daemon.record(&terminal.handle).unwrap().chat.is_some());
}

/// The daemon as a whole is not a held client's: its theme, its diagnostics and its stop are
/// refused, and it runs on.
#[test]
fn a_held_client_has_nothing_of_the_daemons_own() {
    let server = server("termd-held-daemon");
    let held = held(&server, ClientKind::App);
    let theme = Theme {
        foreground: [0; 3],
        background: [255; 3],
        dark: false,
    };
    assert_eq!(held.ask(|c| c.set_theme(theme)), Err(ErrorCode::ScopeDenied), "theme");
    let diagnostics = held.ask(|c| c.diagnostics(1024));
    assert_eq!(diagnostics.map(drop), Err(ErrorCode::ScopeDenied), "diagnostics");
    assert_eq!(held.ask(Connection::shutdown), Err(ErrorCode::ScopeDenied), "shutdown");
    assert!(!server.daemon.is_stopping());
    assert!(held.open(&waiting("still", of(Selector::Current))).is_ok());
}

/// A terminal's size is held to `PIN_CELLS` for a held client as for any other.
#[test]
fn a_held_clients_size_out_of_range_is_refused() {
    let server = server("termd-held-size");
    let held = held(&server, ClientKind::Relay);
    let huge = OpenRequest {
        size: Some(Size::cells(65535, 65535)),
        ..waiting("huge", of(Selector::Current))
    };
    assert_eq!(held.open(&huge).map(|_| ()), Err(ErrorCode::InvalidArgument));
}

/// The agent host's line must name a container's worktree, plainly; else the connection is
/// ended before anything of the client's is read, and no session is made: the client's channel
/// fails to connect, or its `Watch` finds it closed, as the end comes before or after its
/// handshake.
#[test]
fn a_line_that_names_no_containers_worktree_is_refused() {
    let server = server("termd-held-lines");
    let web = server.web.display().to_string();
    let lines = [
        format!("{{\"worktree\":{:?}}}\n", server.plain.display().to_string()),
        format!("{{\"worktree\":{:?}}}\n", format!("{web}/src")),
        format!("{{\"worktree\":{:?}}}\n", format!("{web}/../api/../web")),
        format!("{{\"worktree\":{web:?},\"chat\":\"x\"}}\n"),
        "web\n".to_owned(),
    ];
    for line in lines {
        match behind_line(&server, &line, ClientKind::Relay) {
            Err(ClientError::Offline(_) | ClientError::Closed) => {}
            Err(other) => panic!("{line}: {other:?}"),
            Ok(_) => panic!("{line} was taken"),
        }
    }
    assert!(server.daemon.clients().is_empty(), "no session was made");
}
