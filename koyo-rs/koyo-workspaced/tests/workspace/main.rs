//! The workspace service end to end: the daemon's binary in a folder of its own under the
//! checkout's `target/`, started as the app starts its own (`OwnWorkspace`) and worked through the
//! client, on real repositories made fresh for each test. The daemon
//! gets a home folder of its own there too, so nothing of the person's is read or written, and
//! is told the terminal daemon and the agent host listen there, where a test that needs one has
//! a stand-in listen (`terminals`, `agents`); that Incus listens there too, where a test that
//! prepares the host for Cloud has a stand-in Incus listen and none listens otherwise (`cloud`);
//! and that its gateway is in its data folder, where none runs: a move from it can't reach
//! another host (`moves`; two hosts that reach each other are `koyo-host`'s tests).

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

mod agents;
mod branches;
mod checkout;
mod cloud;
mod create;
mod facts;
mod follow;
mod forwarded;
mod hello;
mod ids;
mod moves;
mod own;
mod projects;
mod remove;
mod terminals;

use std::fmt::Debug;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use koyo_workspace_control::{
    Client, ClientError, Code, Notice, OwnWorkspace, Ref, Session, WorkspaceDir,
};

/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(20);
/// The shell the daemon is told it has.
const SHELL: &str = "/bin/test-shell";

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A host: the service in a folder of its own, its home and data folders, and the
/// repositories a test makes, stopped and all removed when dropped. A Unix socket's path holds
/// about a hundred bytes and the checkout's takes most of them, so the folder goes by a few
/// digits of a hash.
struct Host {
    root: PathBuf,
    own: OwnWorkspace,
    /// The host's session with the service, connected at its first use, which starts the
    /// service, and again at the first after a restart.
    session: Session,
    /// Where the service is told the host's terminal daemon listens.
    terminals: PathBuf,
    /// Where the service is told the host's agent host listens.
    agents: PathBuf,
    /// Where the service is told Incus listens.
    incus: PathBuf,
}

impl Host {
    fn new() -> Host {
        Host::on_path(None)
    }

    /// A host whose service looks for programs in its root's `bin`, empty, and where it always
    /// looks besides (`/opt/homebrew/bin`, `/usr/local/bin`): a host without git where neither
    /// has one, until a test puts one in `bin`.
    fn without_git() -> Host {
        Host::on_path(Some("bin"))
    }

    /// A host whose service looks for programs in the folder `bin` under its root, made empty,
    /// or on the test's own `PATH` with none.
    fn on_path(bin: Option<&str>) -> Host {
        let mut hasher = DefaultHasher::new();
        (std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)).hash(&mut hasher);
        let root = Path::new(env!("KOYO_TARGET_DIR"))
            .join("tw")
            .join(format!("{:06x}", hasher.finish() & 0xff_ffff));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("data")).unwrap();
        let root = std::fs::canonicalize(&root).unwrap();
        let (data, home) = (root.join("data"), root.join("home"));
        let path = bin.map(|bin| root.join(bin));
        if let Some(path) = &path {
            std::fs::create_dir_all(path).unwrap();
        }
        let terminals = root.join("t.sock");
        let agents = root.join("a.sock");
        let incus = root.join("i.sock");
        let dir = WorkspaceDir::at(data.join("workspace"));
        let told = (terminals.clone(), agents.clone(), incus.clone());
        let own = OwnWorkspace::new(dir, move || {
            let mut command = Command::new(env!("CARGO_BIN_EXE_koyo-workspaced"));
            command
                .arg("--terminals")
                .arg(&told.0)
                .arg("--agents")
                .arg(&told.1)
                .arg("--gateway")
                .arg(data.join("gateway"))
                .arg("--incus")
                .arg(&told.2)
                .env("KOYO_DATA_DIR", &data)
                .env("HOME", &home)
                .env("XDG_CONFIG_HOME", home.join(".config"))
                .env("GH_CONFIG_DIR", home.join(".config").join("gh"))
                .env("SHELL", SHELL);
            if let Some(path) = &path {
                command.env("PATH", path);
            }
            command
        });
        let starts = own.clone();
        Host {
            root,
            own,
            session: Session::new(move || starts.client("1.0.0")),
            terminals,
            agents,
            incus,
        }
    }

    /// A stand-in terminal daemon, listening where the service is told the host's does.
    fn terminal_daemon(&self) -> terminals::StandIn {
        terminals::StandIn::start(&self.terminals)
    }

    /// A stand-in agent host, listening where the service is told the host's does.
    fn agent_host(&self) -> koyo_chat_api::stand_in::StandIn {
        agents::start(&self.agents)
    }

    /// The client of the host's session, connected now if it isn't, which starts the service
    /// when it isn't running.
    fn client(&self) -> Client {
        self.session.client().unwrap()
    }

    /// Another client of the same service, over a connection of its own, which starts the
    /// service when it isn't running.
    fn another(&self) -> Client {
        self.own.client("1.0.0").unwrap()
    }

    /// Stops the service, connected to the host's session, and waits until the session has seen
    /// the connection end: its next use starts the service again. The service is gone once its
    /// socket is, while its connections close as its process exits.
    fn restart(&self) {
        let notices = self.session.subscribe();
        self.client();
        self.own.stop().unwrap();
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match notices.recv_timeout(left) {
                Ok(Notice::Disconnected) => break,
                Ok(_) => {}
                Err(error) => panic!("the session never saw its connection end: {error}"),
            }
        }
    }

    /// A repository with one commit on `main`, at `name` in the host's root.
    fn repo(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        std::fs::create_dir_all(&path).unwrap();
        git(&path, &["init", "-b", "main"]);
        commit(&path, "README.md", "hello");
        path
    }

    /// A bare origin with `main` and `shared`, and a clone of it at `name`, whose default base
    /// is `origin/main`.
    fn clone(&self, name: &str) -> PathBuf {
        let seed = self.repo(&format!("{name}-seed"));
        git(
            &self.root,
            &["init", "--bare", "-b", "main", &format!("{name}.git")],
        );
        let origin = self.root.join(format!("{name}.git"));
        git(
            &seed,
            &["remote", "add", "origin", origin.to_str().unwrap()],
        );
        git(&seed, &["push", "origin", "main"]);
        git(&seed, &["switch", "-c", "shared"]);
        commit(&seed, "shared.txt", "shared");
        git(&seed, &["push", "origin", "shared"]);
        git(&self.root, &["clone", origin.to_str().unwrap(), name]);
        self.root.join(name)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.own.stop();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Runs git in `dir` for a test's own setup, without the person's signing or hooks getting in,
/// and returns what it printed.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn commit(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", file]);
    git(dir, &["commit", "-m", file]);
}

fn failure(error: ClientError) -> Code {
    match error {
        ClientError::Failed(failure) => failure.code,
        other => panic!("not the service's failure: {other:?}"),
    }
}

fn origin(branch: &str) -> Ref {
    Ref::Remote {
        remote: "origin".into(),
        branch: branch.into(),
    }
}

/// The first state a follow hears that `wanted` takes, the ones before it skipped: a git command
/// may be seen halfway. Fails on a follow that ended, or none within [`WAIT`].
fn until<T: Debug>(states: &Receiver<T>, wanted: impl Fn(&T) -> bool) -> T {
    let deadline = Instant::now() + WAIT;
    let mut last = None;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match states.recv_timeout(left) {
            Ok(state) if wanted(&state) => return state,
            Ok(state) => last = Some(state),
            Err(error) => panic!("no such state came: {error}, after {last:?}"),
        }
    }
}
