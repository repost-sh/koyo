//! A worktree's Editor on this host, its server a stand-in for code-server's `lib/node` written
//! in Perl, as the repository's other stand-ins are: it reads its settings, listens on the
//! socket they name, answers `/healthz`, lets in only the pages that carry its secret,
//! echoes what follows an upgrade, and ends at `/exit`. Workbenches are the test's own
//! connections to the link. Each row a test: a follow starts the server once, and a browser's
//! connection reaches it; the last follow's end stops it after the idle wait; one that ends starts
//! again with a new secret; no tree, or one that can't start; a show waits for a workbench; a file
//! that isn't there.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_daemon::editor::wire::PROTOCOL;
use koyo_gateway_control::GatewayDir;
use koyo_place::Layout;
use koyo_rpc::Origin;
use koyo_workspace_control::{
    Client, Code, EditorDown, EditorShow, EditorState, WorkspaceDir, WorktreeId,
};
use tokio::sync::mpsc;

use super::{Install, Where};
use crate::agents::Agents;
use crate::config::Own;
use crate::host::Host;
use crate::rpc;
use crate::service::{Reach, Service};
use crate::store::Store;
use crate::terminals::Terminals;

/// How long a test waits for what it waits on.
const PATIENCE: Duration = Duration::from_secs(20);

/// The stand-in server, which listens where its settings' `socket:` says, by the socket's name in
/// its folder, so its path may be longer than a socket's address holds.
pub(crate) const NODE: &str = r#"#!/usr/bin/perl
use strict; use warnings; use IO::Socket::UNIX;
my $config; for (my $i = 0; $i < @ARGV; $i++) { $config = $ARGV[$i + 1] if $ARGV[$i] eq '--config'; }
open(my $file, '<', $config) or die "no settings: $!";
my ($secret, $socket) = ('', '');
while (<$file>) { $secret = $1 if /^hashed-password: "(.*)"$/; $socket = $1 if /^socket: "(.*)"$/; }
my ($folder, $name) = $socket =~ m{^(.*)/([^/]+)$}; chdir $folder or die "no folder: $!";
my $server = IO::Socket::UNIX->new(Type => SOCK_STREAM(), Local => $name, Listen => 16)
  or die "can't listen: $!";
$SIG{CHLD} = 'IGNORE';
print STDERR "listening\n";
while (my $c = $server->accept) {
  next if fork();
  my $head = ''; while ($head !~ /\r\n\r\n/) { last unless sysread($c, my $byte, 1); $head .= $byte; }
  my ($path) = $head =~ m{^GET (\S+)};
  $path //= '';
  if ($path eq '/healthz') { syswrite $c, "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"; exit 0; }
  if ($path eq '/exit') { syswrite $c, "HTTP/1.1 200 OK\r\n\r\n"; kill 'KILL', getppid(); exit 0; }
  if ($head !~ /code-server-session=\Q$secret\E/) { syswrite $c, "HTTP/1.1 401 Unauthorized\r\n\r\n"; exit 0; }
  if ($head =~ /^Upgrade:/mi) {
    syswrite $c, "HTTP/1.1 101 Switching Protocols\r\n\r\n";
    while (sysread($c, my $piece, 65536)) { syswrite $c, $piece; }
    exit 0;
  }
  syswrite $c, "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nworkbench"; exit 0;
}
"#;

/// A host for a test: its service, and the worktree of its one project.
struct Fixture {
    root: PathBuf,
    service: Arc<Service>,
    worktree: WorktreeId,
    place: Where,
}

/// A host in a scratch folder named `name`, whose install's server is `node` as its `lib/node`,
/// or none, its servers stopping `idle` after their last follow.
fn host(name: &str, node: Option<&str>, idle: Duration) -> Fixture {
    let root = Path::new(env!("KOYO_TARGET_DIR")).join("tmp").join(format!("ed-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    let project = root.join("app");
    std::fs::create_dir_all(&project).unwrap();
    for args in [&["init", "-q", "-b", "main"][..], &["commit", "-q", "--allow-empty", "-m", "first"]] {
        let ran = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(&project)
            .output()
            .unwrap();
        assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
    }
    std::fs::write(project.join("README.md"), "hello\n").unwrap();
    let tree = root.join("bin/editor-server");
    if let Some(node) = node {
        let lib = tree.join("lib");
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("node"), node).unwrap();
        std::fs::set_permissions(lib.join("node"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let dir = WorkspaceDir::at(root.join("workspace"));
    std::fs::create_dir_all(dir.root()).unwrap();
    let host = Host {
        name: "buildbox".to_owned(),
        home: root.clone(),
        shell: PathBuf::from("/bin/sh"),
        data_dir: root.clone(),
        waits_for_login: false,
    };
    let reach = Reach {
        terminals: Terminals::new(root.join("t.sock"), "1.0.0".into()),
        agents: Agents::new(root.join("a.sock"), "1.0.0".into()),
        gateway: GatewayDir::at(root.join("gateway")),
        incus: root.join("incus.sock"),
        meminfo: root.join("meminfo"),
        layout: Layout::server(),
        own: Own {
            program: root.join("bin/koyo"),
            words: Vec::new(),
        },
        editor: Install {
            tree: node.map(|_| tree),
            idle,
            listens: Duration::from_secs(10),
        },
    };
    let service = Service::new("1.0.0".into(), host, Store::load(&dir).unwrap(), reach).unwrap();
    let added = service.add_project(&project).unwrap();
    let worktree = added.worktrees[0].id.clone();
    let (place, _) = service.editor_place(&project, &worktree).unwrap();
    Fixture {
        root,
        service,
        worktree,
        place,
    }
}

impl Fixture {
    /// A follow of the worktree's Editor: its number, and where it stands as it's told.
    fn follow(&self) -> (u64, mpsc::Receiver<EditorState>) {
        let (follower, states) = mpsc::channel(64);
        let id = self.service.follow_editor(&self.worktree, (self.place.clone(), true), follower);
        (id, states)
    }

    /// A client of the service, as the app on another device is.
    fn client(&self) -> Client {
        let server = rpc::server(&self.service).unwrap();
        let stream = server.accepted().connect(Origin::Here).unwrap();
        std::mem::forget(server);
        Client::on(stream, "1.0.0").unwrap()
    }

    /// A workbench of the worktree's, linked: it said hello with the worktree's folder open.
    fn workbench(&self) -> BufReader<UnixStream> {
        let socket = self.service.editors.folder(&self.worktree).join("link.sock");
        let mut stream = koyo_daemon::connect(&socket).unwrap();
        let folder = self.place.path().display();
        writeln!(stream, "{{\"hello\":{{\"protocol\":{PROTOCOL},\"folder\":\"{folder}\"}}}}").unwrap();
        BufReader::new(stream)
    }
}

/// The next state `states` is told that isn't `Starting`.
fn settled(states: &mut mpsc::Receiver<EditorState>) -> EditorState {
    let asked = Instant::now();
    while asked.elapsed() < PATIENCE {
        match states.try_recv() {
            Ok(EditorState::Starting { .. }) => {}
            Ok(state) => return state,
            Err(_) => std::thread::park_timeout(Duration::from_millis(20)),
        }
    }
    panic!("the Editor didn't settle within {PATIENCE:?}");
}

/// What the server answers a request of `path` on a browser's connection through the service,
/// carrying `cookie`.
fn asked(client: &Client, worktree: &WorktreeId, path: &str, cookie: &str) -> String {
    let (mut incoming, mut outgoing) = client.connect_editor(worktree).unwrap();
    write!(outgoing, "GET {path} HTTP/1.1\r\nHost: x\r\nCookie: {cookie}\r\n\r\n").unwrap();
    drop(outgoing);
    let mut answer = String::new();
    incoming.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn a_follow_starts_the_server_once_and_a_browser_reaches_it_with_the_secret() {
    let fixture = host("once", Some(NODE), Duration::from_secs(60));
    let (_, mut first) = fixture.follow();
    let EditorState::Running { start, secret } = settled(&mut first) else {
        panic!("the Editor didn't run");
    };
    let (_, mut second) = fixture.follow();
    assert_eq!(settled(&mut second), EditorState::Running { start, secret: secret.clone() });

    let client = fixture.client();
    let cookie = format!("code-server-session={secret}");
    assert!(asked(&client, &fixture.worktree, "/", &cookie).ends_with("workbench"));
    assert!(asked(&client, &fixture.worktree, "/", "none=1").starts_with("HTTP/1.1 401"));

    let (mut incoming, mut outgoing) = client.connect_editor(&fixture.worktree).unwrap();
    write!(outgoing, "GET /socket HTTP/1.1\r\nUpgrade: websocket\r\nCookie: {cookie}\r\n\r\n").unwrap();
    let mut head = [0u8; 36];
    incoming.read_exact(&mut head).unwrap();
    assert!(head.starts_with(b"HTTP/1.1 101"));
    let sent: Vec<u8> = (0..10 << 20).map(|at: u32| at.to_le_bytes()[0]).collect();
    let writing = std::thread::spawn(move || outgoing.write_all(&sent).map(|()| sent));
    let mut echoed = vec![0u8; 10 << 20];
    incoming.read_exact(&mut echoed).unwrap();
    assert_eq!(writing.join().unwrap().unwrap(), echoed);
    fixture.service.end_editors();
}

#[test]
fn the_server_ends_once_unfollowed_for_the_idle_wait_unless_followed_again() {
    let fixture = host("idle", Some(NODE), Duration::from_millis(500));
    let (id, mut states) = fixture.follow();
    let running = settled(&mut states);
    fixture.service.unfollow_editor(&fixture.worktree, id);
    let (again, mut states) = fixture.follow();
    assert_eq!(settled(&mut states), running);
    fixture.service.unfollow_editor(&fixture.worktree, again);
    let asked = Instant::now();
    while fixture.service.editor_socket(&fixture.worktree).is_ok() {
        assert!(asked.elapsed() < PATIENCE, "the server ran on");
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

#[test]
fn a_server_that_ends_is_said_so_and_a_follow_starts_it_again_with_a_new_secret() {
    let fixture = host("ends", Some(NODE), Duration::from_secs(60));
    let (_, mut states) = fixture.follow();
    let EditorState::Running { start, secret } = settled(&mut states) else {
        panic!("the Editor didn't run");
    };
    let client = fixture.client();
    let _ = asked(&client, &fixture.worktree, "/exit", "");
    assert_eq!(settled(&mut states), EditorState::Down(EditorDown::Ended));
    let (_, mut again) = fixture.follow();
    let EditorState::Running { start: later, secret: other } = settled(&mut again) else {
        panic!("the Editor didn't run again");
    };
    assert_eq!((later, other == secret), (start + 1, false));
    fixture.service.end_editors();
}

#[test]
fn an_install_without_an_editor_and_a_server_that_cant_start_are_said_so() {
    let missing = host("missing", None, Duration::from_secs(60));
    let (_, mut states) = missing.follow();
    assert_eq!(settled(&mut states), EditorState::Down(EditorDown::Missing));

    let broken = host("broken", Some("#!/bin/sh\necho 'it broke' >&2\nexit 1\n"), Duration::from_secs(60));
    let (_, mut states) = broken.follow();
    assert_eq!(settled(&mut states), EditorState::Down(EditorDown::Failed("it broke".into())));
}

#[test]
fn a_show_waits_for_a_workbench_then_reaches_each_linked_and_a_missing_file_is_refused() {
    let fixture = host("show", Some(NODE), Duration::from_secs(60));
    let readme = fixture.place.path().join("README.md");
    let file = EditorShow::File {
        path: readme.display().to_string(),
        line: Some(2),
        column: None,
    };
    fixture.service.show_in_editor(&fixture.worktree, fixture.place.clone(), file);
    let (_, mut states) = fixture.follow();
    assert!(matches!(settled(&mut states), EditorState::Running { .. }));
    let mut first = fixture.workbench();
    let mut line = String::new();
    first.read_line(&mut line).unwrap();
    assert_eq!(line, format!("{{\"open\":{{\"path\":\"{}\",\"line\":2,\"column\":null}}}}\n", readme.display()));

    let mut second = fixture.workbench();
    let asked = Instant::now();
    while fixture.service.editors.entries.lock()[&fixture.worktree].links.count() < 2 {
        assert!(asked.elapsed() < PATIENCE, "the second workbench didn't link");
        std::thread::park_timeout(Duration::from_millis(20));
    }
    fixture.service.show_in_editor(&fixture.worktree, fixture.place.clone(), EditorShow::Changes);
    for workbench in [&mut first, &mut second] {
        let mut line = String::new();
        workbench.read_line(&mut line).unwrap();
        assert_eq!(line, "{\"changes\":{}}\n");
    }

    let missing = fixture.service.editor_file(&fixture.place, &fixture.root.join("app/nowhere.rs"));
    assert_eq!(missing.map_err(|failure| failure.code), Err(Code::NotFound));
    let project = fixture.root.join("app");
    let unknown = fixture.service.editor_place(&project, &WorktreeId("nowhere".into()));
    assert_eq!(unknown.map(|_| ()).map_err(|failure| failure.code), Err(Code::NotFound));
    fixture.service.end_editors();
}

#[test]
fn a_call_on_the_forwarded_socket_that_names_no_caller_is_refused() {
    let fixture = host("forwarded", Some(NODE), Duration::from_secs(60));
    let server = rpc::server(&fixture.service).unwrap();
    let stream = server.accepted().connect(Origin::Forwarded).unwrap();
    let client = Client::on(stream, "1.0.0").unwrap();
    let project = fixture.root.join("app");
    assert!(client.follow_editor(&project, &fixture.worktree).is_err());
    assert!(client.connect_editor(&fixture.worktree).is_err());
}
