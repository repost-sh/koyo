use std::fs;
use std::io::Write as _;
use std::time::Instant;

use crossbeam_channel::Receiver;
use koyo_incus::testing::Standin;
use koyo_place::Layout;
use koyo_term_control::{
    AttachMode, ClientError, ClientKind, Connection, ErrorCode, EventKind, HELD_TERMINALS, Handle,
    Hello, LogFrom, LogKind, Message, Naming, OpenRequest, Place, Program, RequestBody,
    ResponseBody, Selector, SendRequest, Signal, Size, TerminalRecord, Theme, Welcome,
};

use super::*;
use crate::host::Host;
use crate::host::tests::stub_shell;
use crate::registry::Registry;

mod environment;
mod moved;
mod named;
mod planted;

const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// A server for a test: a stand-in Incus whose containers `web` and `api` are folders of a
/// layout in the test's scratch, `web`'s checkout a worktree of its container's repository, as a
/// server's are (`docs/cloud.md` 3.2), `api`'s a repository's own; a checkout of the server's
/// own, outside every container; and a daemon of it in this process, whose shell runs a line
/// here as a login shell would, whose `koyo` notes in `ran` how it was started each time, in `seen` the environment
/// it started with and the file of its program's it took, runs here what `koyo container exec` is
/// asked to run, and runs a chat's CLI as a program that waits.
struct Server {
    _standin: Standin,
    daemon: Arc<Daemon>,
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
        doors: None,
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
    let daemon = Arc::new(Daemon::new(dir, registry, stopper, host).unwrap());
    Server {
        _standin: standin,
        daemon,
        web,
        api,
        plain,
        ran,
        seen,
    }
}

struct Client {
    connection: Arc<Connection>,
    inbox: Receiver<Message>,
    welcome: Welcome,
}

/// A client of `contained.sock` whose agent host's line is `line`, saying hello as `kind` from
/// `api`'s folder.
fn behind_line(server: &Server, line: &str, kind: ClientKind) -> Result<Client, ClientError> {
    let (mut ours, theirs) = UnixStream::pair().unwrap();
    let (daemon, id) = (Arc::clone(&server.daemon), server.daemon.next_client_id());
    std::thread::spawn(move || serve(&daemon, theirs, id));
    ours.write_all(line.as_bytes()).unwrap();
    over(server, ours, kind)
}

/// A client held to `web`, whose hello says it's `kind` in `api`'s folder.
fn held(server: &Server, kind: ClientKind) -> Client {
    let line = format!("{{\"worktree\":{:?}}}\n", server.web.display().to_string());
    behind_line(server, &line, kind).unwrap()
}

/// A client of the daemon's own socket: the person's app.
fn person(server: &Server) -> Client {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let (daemon, id) = (Arc::clone(&server.daemon), server.daemon.next_client_id());
    std::thread::spawn(move || connection::serve(&daemon, theirs, id, TermReach::Daemon));
    over(server, ours, ClientKind::App).unwrap()
}

fn over(server: &Server, stream: UnixStream, kind: ClientKind) -> Result<Client, ClientError> {
    let (tx, inbox) = koyo_term_control::client::inbox();
    let hello = Hello {
        cwd: Some(server.api.clone()),
        ..Hello::new(kind, "test", "0")
    };
    let (connection, welcome) = Connection::over(stream, &hello, tx)?;
    Ok(Client {
        connection,
        inbox,
        welcome,
    })
}

impl Client {
    /// The answer to `body`, or the code of the error it was answered with.
    fn ask(&self, body: RequestBody) -> Result<ResponseBody, ErrorCode> {
        match self.connection.request(body) {
            Ok(body) => Ok(body),
            Err(ClientError::Protocol(error)) => Err(error.code),
            Err(other) => panic!("{other}"),
        }
    }

    fn open(&self, request: OpenRequest) -> Result<TerminalRecord, ErrorCode> {
        self.ask(RequestBody::Open(request)).map(|body| match body {
            ResponseBody::Opened { terminal, .. } => *terminal,
            other => panic!("{other:?}"),
        })
    }

    fn list(&self) -> Vec<Handle> {
        let list = RequestBody::ListTerminals {
            worktree: None,
            status: None,
        };
        match self.ask(list).unwrap() {
            ResponseBody::Terminals { terminals } => {
                (terminals.into_iter()).map(|summary| summary.record.handle).collect()
            }
            other => panic!("{other:?}"),
        }
    }

    /// The handles of the events heard until one about `handle` matches `until`.
    fn heard_until(&self, handle: &Handle, until: impl Fn(&EventKind) -> bool) -> Vec<Handle> {
        let deadline = Instant::now() + WAIT;
        let mut heard = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.inbox.recv_timeout(left) {
                Ok(Message::Event(event)) => {
                    let done = event.handle == *handle && until(&event.kind);
                    heard.push(event.handle);
                    if done {
                        return heard;
                    }
                }
                Ok(_) => {}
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

/// Every request about one terminal, of `handle`.
fn about(handle: &Handle) -> Vec<RequestBody> {
    let handle = handle.clone();
    let size = Size::cells(60, 12);
    vec![
        RequestBody::Attach { handle: handle.clone(), size: Some(size), mode: AttachMode::Control, since_offset: None },
        RequestBody::Detach { handle: handle.clone() },
        RequestBody::Resize { handle: handle.clone(), size },
        RequestBody::Pin { handle: handle.clone(), cells: Some((60, 12)) },
        RequestBody::Rename { handle: handle.clone(), name: Some("mine".into()), title: None, labels: None },
        RequestBody::Signal { handle: handle.clone(), signal: Signal::Term },
        RequestBody::Claim { handle: handle.clone(), takeover: true, reason: None },
        RequestBody::Release { handle: handle.clone() },
        RequestBody::Renew { handle: handle.clone() },
        RequestBody::Send(SendRequest { handle: handle.clone(), text: Some("x".into()), paste: None, keys: Vec::new(), enter: true, interrupt: false }),
        RequestBody::ReadScreen { handle: handle.clone() },
        RequestBody::ReadStream { handle: handle.clone(), since: None, max_bytes: None },
        RequestBody::ReadLog { handle: handle.clone(), kind: LogKind::Activity, from: LogFrom::Tail(1024), max_bytes: 1024 },
        RequestBody::ReadScreenshot { handle: handle.clone(), path: "screenshot.png".into() },
        RequestBody::Close { handle, force: true },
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
    let terminal = held.open(waiting("agents", of(Selector::Current))).unwrap();
    assert_eq!(terminal.worktree.map(|worktree| worktree.path), Some(server.web.clone()));
    assert_eq!(terminal.created_by.kind, ActorKind::Agent);
    let place = Place::Worktree {
        selector: Selector::Current,
        cwd: Some(server.web.join("src")),
    };
    let in_src = held.open(waiting("in-src", place)).unwrap();
    assert_eq!(in_src.cwd, server.web.join("src"));

    let person = person(&server);
    let take = RequestBody::Claim {
        handle: terminal.handle.clone(),
        takeover: true,
        reason: None,
    };
    person.ask(take.clone()).unwrap();
    assert_eq!(held.ask(take), Err(ErrorCode::PersonHasControl));
    let typed = RequestBody::Send(SendRequest {
        handle: terminal.handle,
        text: Some("mine".into()),
        paste: None,
        keys: Vec::new(),
        enter: true,
        interrupt: false,
    });
    assert_eq!(held.ask(typed), Err(ErrorCode::PersonHasControl));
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
        let refused = held.open(waiting("elsewhere", place.clone()));
        assert_eq!(refused.map(|_| ()), Err(ErrorCode::ScopeDenied), "{place:?}");
    }
    let listed = RequestBody::ListTerminals {
        worktree: Some(Selector::Name("api".into())),
        status: None,
    };
    assert_eq!(held.ask(listed).map(|_| ()), Err(ErrorCode::ScopeDenied));
    for selector in [Selector::Path(server.web.join("src")), Selector::Branch("fix-login".into()), Selector::Name("web".into()), Selector::Main] {
        let opened = held.open(waiting("here", of(selector.clone())));
        assert_eq!(opened.map(|terminal| terminal.worktree.map(|worktree| worktree.path)), Ok(Some(server.web.clone())), "{selector:?}");
    }
}

/// A terminal of another worktree is no terminal to a held client: every request naming it is
/// answered as of one that doesn't exist, and it runs on, named as it was.
#[test]
fn a_held_client_reaches_no_terminal_of_another_worktree() {
    let server = server("termd-held-handles");
    let person = person(&server);
    let theirs = person.open(waiting("theirs", of(Selector::Path(server.api.clone())))).unwrap();
    let held = held(&server, ClientKind::Relay);
    for request in about(&theirs.handle) {
        let answer = held.ask(request.clone());
        assert_eq!(answer.map(|_| ()), Err(ErrorCode::TerminalNotFound), "{request:?}");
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
    let mine = held.open(waiting("mine", of(Selector::Current))).unwrap();
    let theirs = person.open(waiting("theirs", of(Selector::Path(server.api.clone())))).unwrap();
    let rename = RequestBody::Rename {
        handle: theirs.handle.clone(),
        name: Some("renamed".into()),
        title: None,
        labels: None,
    };
    person.ask(rename).unwrap();
    let last = held.open(waiting("last", of(Selector::Current))).unwrap();
    let heard = held.heard_until(&last.handle, |kind| matches!(kind, EventKind::Opened { .. }));
    assert!(heard.iter().all(|handle| *handle != theirs.handle), "{heard:?}");
    let mut listed = held.list();
    listed.sort_by(|one, other| one.as_str().cmp(other.as_str()));
    let mut own = [mine.handle, last.handle];
    own.sort_by(|one, other| one.as_str().cmp(other.as_str()));
    assert_eq!(listed, own);
    match held.ask(RequestBody::ListWorktrees).unwrap() {
        ResponseBody::Worktrees { worktrees } => {
            let paths: Vec<_> = worktrees.into_iter().map(|summary| summary.worktree.path).collect();
            assert_eq!(paths, std::slice::from_ref(&server.web));
        }
        other => panic!("{other:?}"),
    }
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
    assert_eq!(held.open(asked).map(|_| ()), Err(ErrorCode::ScopeDenied));

    let person = person(&server);
    let opened = OpenRequest::new(of(Selector::Path(server.web.clone())), Naming::Exactly("cli".into()), chat);
    let terminal = person.open(opened).unwrap();
    for request in about(&terminal.handle) {
        let answer = held.ask(request.clone());
        assert_eq!(answer.map(|_| ()), Err(ErrorCode::TerminalNotFound), "{request:?}");
    }
    let mine = held.open(waiting("mine", of(Selector::Current))).unwrap();
    assert_eq!(held.list(), std::slice::from_ref(&mine.handle));
    match held.ask(RequestBody::ListWorktrees).unwrap() {
        ResponseBody::Worktrees { worktrees } => {
            let counted: Vec<_> = worktrees.into_iter().map(|summary| summary.terminals).collect();
            assert_eq!(counted, [1]);
        }
        other => panic!("{other:?}"),
    }
    let heard = held.heard_until(&mine.handle, |kind| matches!(kind, EventKind::Opened { .. }));
    assert!(heard.iter().all(|handle| *handle != terminal.handle), "{heard:?}");

    let kill = RequestBody::Signal { handle: terminal.handle.clone(), signal: Signal::Kill };
    person.ask(kill).unwrap();
    person.heard_until(&terminal.handle, |kind| matches!(kind, EventKind::Exited { .. }));
    let again = OpenRequest {
        program: None,
        respawn: true,
        ..waiting("cli", of(Selector::Current))
    };
    assert_eq!(held.open(again).map(|_| ()), Err(ErrorCode::ScopeDenied));
    let own = OpenRequest {
        respawn: true,
        ..waiting("cli", of(Selector::Current))
    };
    assert_eq!(held.open(own).map(|_| ()), Err(ErrorCode::ScopeDenied));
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
    for request in [RequestBody::Theme(theme), RequestBody::Diagnostics { log_bytes: 1024 }, RequestBody::Shutdown] {
        assert_eq!(held.ask(request.clone()).map(|_| ()), Err(ErrorCode::ScopeDenied), "{request:?}");
    }
    assert!(!server.daemon.is_stopping());
    assert!(held.open(waiting("still", of(Selector::Current))).is_ok());
}

/// A held worktree keeps at most `HELD_TERMINALS` terminals its held clients opened: past them
/// an open is refused until one is closed; the person's own aren't counted.
#[test]
fn past_held_terminals_a_held_client_opens_none_until_one_closes() {
    let server = server("termd-held-bound");
    let held = held(&server, ClientKind::Relay);
    let person = person(&server);
    let opened: Vec<TerminalRecord> = (0..HELD_TERMINALS)
        .map(|n| held.open(waiting(&format!("t{n}"), of(Selector::Current))).unwrap())
        .collect();
    assert_eq!(held.open(waiting("one-more", of(Selector::Current))).map(|_| ()), Err(ErrorCode::ScopeDenied));
    assert!(person.open(waiting("persons", of(Selector::Path(server.web.clone())))).is_ok());
    let first = &opened[0].handle;
    held.ask(RequestBody::Claim { handle: first.clone(), takeover: false, reason: None }).unwrap();
    held.ask(RequestBody::Close { handle: first.clone(), force: true }).unwrap();
    held.heard_until(first, |kind| matches!(kind, EventKind::Closed));
    assert!(held.open(waiting("one-more", of(Selector::Current))).is_ok());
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
    assert_eq!(held.open(huge).map(|_| ()), Err(ErrorCode::InvalidArgument));
}

/// The agent host's line must name a container's worktree, plainly; else the connection is
/// answered why and closed.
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
            Err(ClientError::Protocol(error)) => assert_eq!(error.code, ErrorCode::InvalidArgument, "{line}"),
            Err(other) => panic!("{line}: {other}"),
            Ok(_) => panic!("{line} was taken"),
        }
    }
}
