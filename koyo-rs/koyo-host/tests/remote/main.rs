//! `koyo remote` end to end (`docs/remote.md` 10.4): each command as the program runs it, on a
//! data folder of its own under the checkout's `target/`, its jobs registered with a service
//! manager of the tests' own (`koyo_daemon::service::fake`). That one runs the terminal daemon
//! and the gateway as this crate's program runs them, the gateway on loopback, and holds a
//! socket for the agent host and the workspace service, which the commands never talk to. No
//! Tailscale, and no network beyond 127.0.0.1. A Unix socket's path holds about a hundred bytes
//! and the checkout's takes most of them, so each folder goes by a few digits of a hash.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

mod accounts;
mod commands;
#[expect(dead_code, reason = "each test crate builds what it needs of these")]
#[path = "../support/daemons.rs"]
mod daemons;
mod in_terminal;
#[path = "../support/login.rs"]
mod login;
#[cfg(target_os = "linux")]
#[path = "../support/program.rs"]
mod program;
#[cfg(target_os = "linux")]
#[path = "../support/release.rs"]
mod release;
mod roles;
#[path = "../support/scratch.rs"]
mod scratch;
#[path = "../support/terminals.rs"]
mod terminals;
mod updating;
mod values;

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use koyo_daemon::service;
use koyo_daemon::service::fake::{Fake, Runs};
use koyo_gateway_control::local::{Client, Listening, Member};
use koyo_gateway_control::update::Daemon as Kept;
use koyo_gateway_control::{DeviceId, OwnGateway};
use koyo_host::blocking::Blocking;
use koyo_host::daemons::{All, Machine};
use koyo_place::Site;
use koyo_host::remote::{self, Done, Remote};

use scratch::scratch;

const PROGRAM: &str = env!("CARGO_BIN_EXE_koyo-host");
const RELEASE: &str = env!("CARGO_PKG_VERSION");
/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(20);
/// What this machine is called in a list of devices.
const THIS: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This computer"
};

/// A host: a data folder and a home, the daemons of the data folder, and the service manager
/// that keeps them. Its terminals are ended, its daemons stopped and its folder removed when it's
/// dropped.
struct Host {
    root: PathBuf,
    daemons: All,
    manager: Fake,
}

impl Host {
    /// A host whose gateway is called `name`, with remote access off, its home one whose login
    /// shell's `PATH` holds none of the machine's harnesses ([`login::login_home`]).
    fn new(name: &str) -> Host {
        let root = scratch(name);
        std::fs::create_dir_all(root.join("d")).unwrap();
        login::login_home(&root.join("h")).unwrap();
        let (daemons, manager) = parts(&root, name);
        let gateway = daemons.gateway_dir();
        std::fs::create_dir_all(gateway.root()).unwrap();
        std::fs::write(gateway.settings(), r#"{"port": 0}"#).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let systemctl = root.join("bin").join("systemctl");
        std::fs::write(&systemctl, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&systemctl, std::fs::Permissions::from_mode(0o755)).unwrap();
        Host {
            root,
            daemons,
            manager,
        }
    }

    /// Its remote access, as the app works it.
    fn access(&self) -> Remote<'_, Fake> {
        Remote::new(&self.daemons, &self.manager, RELEASE)
    }

    /// `koyo remote` given `words`: what it said, and how it left the host, or why it failed.
    fn remote(&self, words: &[&str]) -> (String, Result<Done, String>) {
        let asked = remote::parse(words.iter().map(|word| (*word).to_owned())).unwrap();
        let mut out = Vec::new();
        let ran = self.access().run(asked, &mut out, Blocking::lent());
        (String::from_utf8(out).unwrap(), ran)
    }

    /// What `koyo remote` given `words` said, which did as it was asked.
    fn said(&self, words: &[&str]) -> String {
        let (said, ran) = self.remote(words);
        match ran {
            Ok(Done::Kept) => said,
            other => panic!("koyo remote {words:?} ended {other:?}"),
        }
    }

    /// Why `koyo remote` given `words` failed, which it did, and what it said before.
    fn refused(&self, words: &[&str]) -> (String, String) {
        let (said, ran) = self.remote(words);
        (said, ran.unwrap_err())
    }

    /// Waits until `count` of the four daemons' jobs are registered.
    fn until_registered(&self, count: usize) {
        let until = Instant::now() + WAIT;
        while self.registered() != count {
            assert!(Instant::now() < until, "never {count} jobs registered");
            std::thread::park_timeout(Duration::from_millis(50));
        }
    }

    /// How many of the four daemons' jobs are registered.
    fn registered(&self) -> usize {
        let dirs = [
            self.daemons.terminal().dir(),
            self.daemons.agent_host().dir(),
            self.daemons.workspace().dir(),
            self.daemons.gateway().dir(),
        ];
        (dirs.into_iter())
            .filter(|dir| service::registered(dir, &self.manager).unwrap())
            .count()
    }

    fn gateway(&self) -> Client {
        koyo_gateway_control::connect(&self.daemons.gateway_dir()).unwrap()
    }

    /// Its gateway as the window reaches it, started with the command a client starts it with
    /// when none runs, on the host's data folder and home.
    fn own_gateway(&self) -> OwnGateway {
        let started = self.daemons.gateway().command();
        let root = self.root.clone();
        OwnGateway::new(self.daemons.gateway_dir(), move || {
            let words: Vec<&str> = started.args.iter().map(String::as_str).collect();
            program(&root, &words)
        })
    }

    fn gateway_listens(&self) -> bool {
        koyo_daemon::connect(&self.daemons.gateway_dir().socket()).is_ok()
    }

    fn device(&self) -> DeviceId {
        self.gateway().status().unwrap().device
    }

    /// Where its gateway listens on loopback.
    fn address(&self) -> SocketAddr {
        match self.gateway().status().unwrap().listening {
            Listening::At(addresses) => addresses[0],
            other => panic!("the gateway listens nowhere: {other:?}"),
        }
    }

    /// The code its `koyo remote code` writes, in the two parts a person reads off it.
    fn code(&self) -> (String, String) {
        let said = self.said(&["code"]);
        let written = said.lines().rev().nth(1).unwrap();
        let (address, secret) = written.split_once(" · ").unwrap();
        (address.to_owned(), secret.to_owned())
    }

    /// Joins `other`'s pool with a code `other` shows, as a person types it.
    fn join(&self, other: &Host) -> String {
        let (address, secret) = other.code();
        self.said(&["join", &address, &secret])
    }

    /// Waits until the pool as its gateway has it holds `what`.
    fn until(&self, what: &str, holds: impl Fn(&[Member]) -> bool) {
        let snapshots = self.gateway().follow().unwrap();
        let (sent, received) = channel();
        std::thread::spawn(move || {
            for snapshot in snapshots {
                if sent.send(snapshot).is_err() {
                    return;
                }
            }
        });
        let until = Instant::now() + WAIT;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match received.recv_timeout(left) {
                Ok(Ok(snapshot)) if holds(&snapshot.members) => return,
                Ok(Ok(_)) => {}
                other => panic!("never {what}: {other:?}"),
            }
        }
    }

    /// Its home, a folder outside every data folder.
    fn home(&self) -> PathBuf {
        self.root.join("h")
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        daemons::end_terminals(&self.daemons.terminals());
        self.manager.end_all();
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The daemons of the host in `root`, whose gateway is called `name`, and the service manager
/// that keeps them, which a process of its own over the same folder shares.
fn parts(root: &Path, name: &str) -> (All, Fake) {
    let agent_host = root.join("koyo-agent-host");
    let site = Site {
        incus: root.join("incus.sock"),
        ..Site::server()
    };
    let daemons =
        All::run_by(&root.join("d"), Path::new(PROGRAM), &agent_host, &site, Machine::THIS).unwrap();
    let gateway = [
        "gateway",
        "--network",
        "loopback",
        "--name",
        name,
    ];
    let manager = Fake::new(jobs_folder(&root.join("h")), root.join("l"), true)
        .running(
            daemons.terminal().dir(),
            Runs::Daemon(program(root, &["termd"])),
        )
        .running(
            daemons.agent_host().dir(),
            Runs::Socket(All::version(Kept::Chats)),
        )
        .running(
            daemons.workspace().dir(),
            Runs::Socket(All::version(Kept::Workspace)),
        )
        .running(
            daemons.gateway().dir(),
            Runs::Daemon(program(root, &gateway)),
        );
    (daemons, manager)
}

/// Where this user's service manager keeps its jobs for a home `home`, as `koyo_daemon::service`
/// finds it: the fake keeps the host's there, so a removed gateway, which takes its own job
/// away through this user's manager, takes it out of the fake's.
fn jobs_folder(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library").join("LaunchAgents")
    } else {
        home.join(".config").join("systemd").join("user")
    }
}

/// This crate's program run as `words`, on the data folder and home of the host in `root`. A
/// `systemctl` of the host's own comes first on its `PATH`, for the Linux these tests run on,
/// which has no user manager: it takes whatever it's told. launchd's is at a path of its own,
/// and has none of the host's jobs.
fn program(root: &Path, words: &[&str]) -> Command {
    let home = root.join("h");
    let path = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(root.join("bin")).chain(std::env::split_paths(&path)))
            .unwrap();
    let mut command = Command::new(PROGRAM);
    command
        .args(words)
        .env("KOYO_DATA_DIR", root.join("d"))
        .env("HOME", &home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("GEMINI_CLI_HOME", &home)
        .env("PATH", path)
        .env("SHELL", "/bin/sh");
    command
}
