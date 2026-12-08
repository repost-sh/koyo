//! A worktree's move between two hosts on this Mac (`docs/hosts.md` 4), each as this crate's
//! program runs one: a folder of its own with its data folder, its home and its own clone of the
//! test repository, its terminal daemon, its agent host on its fake provider, its workspace
//! service and its gateway on loopback, the two gateways joined in one pool. The source's
//! service reaches the destination's, and its agent host, through its gateway, as a host on
//! Tailscale does. A cut is held by something real the test controls: a git filter set in a
//! host's home that waits on a pipe, the lock on a checkout's record, a stand-in for a host's
//! terminal daemon, or one in front of its agent host (`agents`); and made by stopping a host's
//! service. A new worktree's base and a removed worktree's parked copies reach the pool's other
//! hosts the same way (`pool`).

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

mod agents;
mod asking;
mod chats;
mod cuts;
mod fix;
mod pool;
#[path = "../support/scratch.rs"]
mod scratch;
#[path = "../../../koyo-workspaced/tests/workspace/terminals.rs"]
mod terminals;
mod undo;
mod whole;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use koyo_daemon::DaemonDir;
use koyo_gateway_control::{DeviceId, GatewayDir};
use koyo_host::daemons::All;
use koyo_workspace_control::{
    Client, MoveState, Notice, Ref, Start, Unmovable, Worktree, WorktreeId,
};

use scratch::scratch;

const PROGRAM: &str = env!("CARGO_BIN_EXE_koyo-host");
const RELEASE: &str = env!("CARGO_PKG_VERSION");
/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(60);
/// The gateways' heartbeat.
const HEARTBEAT: Duration = Duration::from_millis(250);
/// The remote both hosts' clones fetch from, which gives the project one key on both.
const REMOTE: &str = "https://example.test/team/app.git";

/// A host: its folder, its daemons, and a client of its workspace service. Its daemons are
/// stopped and its folder removed when it's dropped.
struct Host {
    name: String,
    root: PathBuf,
    daemons: All,
    client: Client,
    /// Where its agent host listens: where its gateway and its workspace service reach it,
    /// unless a stand-in listens there in front of it.
    agents: DaemonDir,
}

impl Host {
    /// The host called `name`, its terminal daemon, workspace service and gateway running, its
    /// new worktrees going in its own folder.
    fn start(name: &str) -> Host {
        Host::with_terminals(name, true)
    }

    /// The host called `name`, as [`Host::start`] starts it, with its own terminal daemon
    /// running when `terminals`: a test that has a stand-in listen in its place starts none.
    fn with_terminals(name: &str, terminals: bool) -> Host {
        Host::with(name, terminals, false)
    }

    /// The host called `name`, as [`Host::start`] starts it, with its agent host listening in a
    /// folder of its own, `d/behind`, for a test that has a stand-in listen in front of it.
    fn with_agents_behind(name: &str) -> Host {
        Host::with(name, true, true)
    }

    fn with(name: &str, terminals: bool, agents_behind: bool) -> Host {
        let root = scratch(name);
        std::fs::create_dir_all(root.join("h")).unwrap();
        let daemons = All::run_by(&root.join("d"), Path::new(PROGRAM), &agents::program()).unwrap();
        let socket = daemons.workspace().dir().socket();
        let client = Client::over(move || koyo_daemon::connect(&socket), RELEASE);
        let agents = if agents_behind {
            DaemonDir::new(root.join("d/behind"), "host")
        } else {
            daemons.agent_host().dir().clone()
        };
        let host = Host {
            name: name.to_owned(),
            root,
            daemons,
            client,
            agents,
        };
        host.configure_git(&[
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("init.defaultBranch", "main"),
        ]);
        let terminal = host.daemons.terminal();
        std::fs::create_dir_all(terminal.dir().root()).unwrap();
        if terminals {
            host.run(terminal.dir(), terminal.command().command());
        }
        host.start_agents();
        host.start_workspace();
        host.start_gateway();
        let worktrees = host.root.join("w");
        host.client.set_worktrees_dir(Some(&worktrees)).unwrap();
        host
    }

    /// Sets `settings` in the host's own git config, in its home, which its daemons read.
    fn configure_git(&self, settings: &[(&str, &str)]) {
        for (name, value) in settings {
            let config = self.home().join(".gitconfig");
            let file = config.to_str().unwrap();
            run_git(&self.root, &["config", "--file", file, name, value], &[]);
        }
    }

    fn home(&self) -> PathBuf {
        self.root.join("h")
    }

    /// The socket the host's terminal daemon listens on.
    fn terminal_socket(&self) -> PathBuf {
        self.daemons.terminal().dir().socket()
    }

    fn start_workspace(&self) {
        let workspace = self.daemons.workspace();
        self.run(workspace.dir(), workspace.command().command());
    }

    /// Stops the host's workspace service at once, wherever it is.
    fn stop_workspace(&self) {
        koyo_daemon::stop(self.daemons.workspace().dir(), |_| false).unwrap();
        self.client.disconnect();
    }

    fn start_gateway(&self) {
        self.start_gateway_on(0);
    }

    /// Starts the host's gateway listening on `port`, or one the system picks for 0.
    fn start_gateway_on(&self, port: u16) {
        let gateway = self.gateway_dir();
        std::fs::create_dir_all(gateway.root()).unwrap();
        std::fs::write(gateway.settings(), format!(r#"{{"port": {port}}}"#)).unwrap();
        let mut command = self.daemons.gateway().command().command();
        command.args(["--network", "loopback", "--name", &self.name, "--heartbeat"]);
        command.arg(HEARTBEAT.as_millis().to_string());
        let home = self.home();
        command
            .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .env("GEMINI_CLI_HOME", &home)
            .env("SHELL", "/bin/sh");
        self.run(self.daemons.gateway().dir(), command);
    }

    /// Stops the host's gateway: no other host reaches it until it starts again.
    fn stop_gateway(&self) {
        koyo_daemon::stop(self.daemons.gateway().dir(), |_| false).unwrap();
    }

    /// The port the host's gateway listens on, which it listens on again when it's started on
    /// it, the pool's other gateways reaching it where they did.
    fn gateway_port(&self) -> u16 {
        let mut gateway = koyo_gateway_control::Client::connect(&self.gateway_dir()).unwrap();
        match gateway.status().unwrap().listening {
            koyo_gateway_control::Listening::At(addresses) => addresses[0].port(),
            other => panic!("the gateway listens nowhere: {other:?}"),
        }
    }

    fn run(&self, dir: &DaemonDir, mut command: Command) {
        std::fs::create_dir_all(dir.root()).unwrap();
        command
            .env("KOYO_DATA_DIR", self.root.join("d"))
            .env("HOME", self.home())
            .env("XDG_CONFIG_HOME", self.home().join(".config"))
            .env("GIT_CONFIG_NOSYSTEM", "1");
        koyo_daemon::start(dir, command).unwrap();
    }

    fn gateway_dir(&self) -> GatewayDir {
        self.daemons.gateway_dir()
    }

    fn device(&self) -> DeviceId {
        let mut gateway = koyo_gateway_control::Client::connect(&self.gateway_dir()).unwrap();
        gateway.status().unwrap().device
    }

    /// A clone of `origin` in the host's folder, fetching from [`REMOTE`], added to its
    /// workspace service as the window adds one.
    fn clone_of(&self, origin: &Path) -> PathBuf {
        let app = self.root.join("app");
        self.git(
            &self.root,
            &["clone", "-q", origin.to_str().unwrap(), "app"],
        );
        self.git(&app, &["remote", "set-url", "origin", REMOTE]);
        self.client.add_project(&app).unwrap();
        app
    }

    /// A worktree called `name` of `project`, on a new branch of that name from `main`.
    fn worktree(&self, project: &Path, name: &str) -> Worktree {
        let start = Start::NewBranch {
            base: Ref::Local {
                branch: "main".into(),
            },
            prefix: None,
        };
        self.client.create_worktree(project, name, start).unwrap()
    }

    /// Runs git in `dir` as the person on this host does, and returns what it printed.
    fn git(&self, dir: &Path, words: &[&str]) -> String {
        run_git(dir, words, &[("HOME", self.home().as_os_str())])
    }

    /// `git status` of the checkout at `dir`, as the person reads it on this host.
    fn status(&self, dir: &Path) -> String {
        self.git(dir, &["status", "--porcelain=v1", "--untracked-files=all"])
    }

    /// The refs Koyo keeps in the repository of `project`.
    fn koyo_refs(&self, project: &Path) -> String {
        self.git(
            project,
            &["for-each-ref", "--format=%(refname)", "refs/koyo"],
        )
    }

    /// Follows `project`'s worktrees: what's listed now, and each list after.
    fn follow(&self, project: &Path) -> Watch {
        let notices = self.client.subscribe();
        let now = self.client.follow(project).unwrap().worktrees;
        Watch {
            project: project.to_owned(),
            notices,
            now: RefCell::new(Some(now)),
        }
    }

    /// The worktree `id` of `project`, as listed now, if it is.
    fn listed(&self, project: &Path, id: &WorktreeId) -> Option<Worktree> {
        let listing = self.client.worktrees(project).unwrap();
        listing
            .worktrees
            .into_iter()
            .find(|worktree| worktree.id == *id)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        for daemon in [
            self.daemons.gateway().dir(),
            self.daemons.workspace().dir(),
            &self.agents,
            self.daemons.terminal().dir(),
        ] {
            let _ = koyo_daemon::stop(daemon, |_| false);
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Two hosts, `a` and `b`, in one pool: `b`'s gateway joins `a`'s with a code `a`'s mints.
fn pair() -> (Host, Host) {
    joined(Host::start("a"), Host::start("b"))
}

/// `a` and `b`, `b`'s gateway joined to `a`'s pool.
fn joined(a: Host, b: Host) -> (Host, Host) {
    let code = koyo_gateway_control::Client::connect(&a.gateway_dir())
        .and_then(|mut gateway| gateway.mint_code(WAIT))
        .unwrap();
    koyo_gateway_control::Client::connect(&b.gateway_dir())
        .and_then(|mut gateway| gateway.join(code.address, code.secret))
        .unwrap();
    (a, b)
}

/// The test repository, in `host`'s folder, which goes with it: on `main`, a README, and a
/// `.gitignore` that ignores `.env` files and the `build` folder.
fn origin(host: &Host) -> PathBuf {
    let seed = host.root.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    let git = |words: &[&str]| run_git(&seed, words, &[("HOME", host.home().as_os_str())]);
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(seed.join("README.md"), "hello\n").unwrap();
    std::fs::write(seed.join(".gitignore"), ".env\nbuild/\n").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "start"]);
    seed
}

/// Runs git in `dir` with `words`, its hooks off and the system's config not read, in the
/// environment `env` adds, and returns what it printed.
fn run_git(dir: &Path, words: &[&str], env: &[(&str, &std::ffi::OsStr)]) -> String {
    let mut command = Command::new("git");
    command
        .args(["-c", "core.hooksPath=/dev/null"])
        .args(words)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1");
    for (name, value) in env {
        command.env(name, value);
    }
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "git {words:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

/// A project's worktrees, followed: the list when it was followed, until a wait reads it, then
/// each list after.
struct Watch {
    project: PathBuf,
    notices: Receiver<Notice>,
    now: RefCell<Option<Vec<Worktree>>>,
}

/// The first list `watch` reads that `wanted` takes something from, which it returns, the lists
/// before it skipped. Fails on a lost connection, or none within [`WAIT`].
fn until<T>(watch: &Watch, wanted: impl Fn(&[Worktree]) -> Option<T>) -> T {
    if let Some(found) = watch.now.take().and_then(|now| wanted(&now)) {
        return found;
    }
    let deadline = Instant::now() + WAIT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match watch.notices.recv_timeout(left) {
            Ok(Notice::Worktrees(followed)) if followed.project == watch.project => {
                if let Some(found) = wanted(&followed.worktrees) {
                    return found;
                }
            }
            Ok(Notice::Worktrees(_) | Notice::Projects(_)) => {}
            other => panic!("no such list came: {other:?}"),
        }
    }
}

/// The worktree `id` among `worktrees`, if it's listed.
fn worktree_in(worktrees: &[Worktree], id: &WorktreeId) -> Option<Worktree> {
    (worktrees.iter())
        .find(|worktree| worktree.id == *id)
        .cloned()
}

/// Waits on `watch` until the worktree `id` couldn't move, and says why.
fn failed(watch: &Watch, id: &WorktreeId) -> Unmovable {
    until(watch, |worktrees| {
        let moving = worktree_in(worktrees, id)?.moving?;
        match moving.state {
            MoveState::Failed(unmovable) => Some(unmovable),
            MoveState::Waiting { .. } | MoveState::Moving => None,
        }
    })
}

/// A named pipe at `path`, which a git filter set to read it waits on until the test writes to
/// it.
fn fifo(path: &Path) {
    let status = Command::new("mkfifo").arg(path).status().unwrap();
    assert!(status.success());
}

/// Moves the worktree `worktree` of `from`'s `project` to `to`, which lists it in `there`, and
/// waits until it's current there and gone from `from`: the checkout it's in on `to`.
fn moved(from: (&Host, &Path), to: (&Host, &Path), worktree: &Worktree) -> Worktree {
    let ((source, here), (destination, there)) = (from, to);
    let (gone, arriving) = (source.follow(here), destination.follow(there));
    source
        .client
        .start_move(here, &worktree.id, destination.device(), Vec::new())
        .unwrap();
    let arrived = until(&arriving, |listed| worktree_in(listed, &worktree.id));
    until(&gone, |listed| {
        worktree_in(listed, &worktree.id).is_none().then_some(())
    });
    arrived
}

/// The move `host`'s store keeps, as `moves.json` says it, both ways.
fn kept_moves(host: &Host) -> serde_json::Value {
    let file = host.root.join("d/workspace/moves.json");
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).unwrap(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(error) => panic!("{error}"),
    }
}

/// Whether `host`'s store keeps no move, either way.
fn settled(host: &Host) -> bool {
    let kept = kept_moves(host);
    let none = |side: &str| kept[side].as_array().is_none_or(Vec::is_empty);
    none("leaving") && none("arriving")
}

/// Waits until `holds` holds of `host`'s store, looking again every little while.
fn until_kept(host: &Host, holds: impl Fn(&serde_json::Value) -> bool) {
    let deadline = Instant::now() + WAIT;
    while !holds(&kept_moves(host)) {
        assert!(Instant::now() < deadline, "the store never came to it");
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

/// Has git on `host` run the filter `name` on what `attributes` names in the repository of
/// `project`, as `kind` (`clean` or `smudge`) says: it waits on the pipe `fifo` until the test
/// writes to it, then passes what it's given through. The filter is required, so one that
/// fails stops git.
fn held_filter(
    host: &Host,
    project: &Path,
    (name, kind): (&str, &str),
    attributes: &str,
) -> PathBuf {
    let fifo = host.root.join(format!("{name}.fifo"));
    self::fifo(&fifo);
    let waits = format!("sh -c 'read go < {}; cat'", fifo.display());
    let other = if kind == "clean" { "smudge" } else { "clean" };
    host.configure_git(&[
        (&format!("filter.{name}.{kind}"), &waits),
        (&format!("filter.{name}.{other}"), "cat"),
        (&format!("filter.{name}.required"), "true"),
    ]);
    write_attributes(project, &format!("{attributes} filter={name}\n"));
    fifo
}

/// Has git on `host` fail the filter `name` as `kind` (`clean` or `smudge`) on what
/// `attributes` names in the repository of `project`.
fn failing_filter(host: &Host, project: &Path, (name, kind): (&str, &str), attributes: &str) {
    let other = if kind == "clean" { "smudge" } else { "clean" };
    host.configure_git(&[
        (&format!("filter.{name}.{kind}"), "false"),
        (&format!("filter.{name}.{other}"), "cat"),
        (&format!("filter.{name}.required"), "true"),
    ]);
    write_attributes(project, &format!("{attributes} filter={name}\n"));
}

/// Gives the repository of `project` the attributes `lines`, its own, which no commit carries.
fn write_attributes(project: &Path, lines: &str) {
    let info = project.join(".git/info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("attributes"), lines).unwrap();
}

/// Waits until a filter reads the pipe `fifo`, then has it go on.
fn when_read(fifo: &Path) -> std::fs::File {
    std::fs::OpenOptions::new().write(true).open(fifo).unwrap()
}

/// Lets the filter that opened `pipe` go on.
fn go(mut pipe: std::fs::File) {
    use std::io::Write as _;
    pipe.write_all(b"go\n").unwrap();
}
