//! The clients the tests make of the app's kind: this machine's host, real or one that never
//! starts any for a stand-in host, and a session with a host it only connects to.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use koyo_agent::client;
use koyo_agent::methods::ClientKind;
use koyo_agent::own::OwnHost;
use koyo_agent::session::Session;
use koyo_daemon::DaemonDir;

use crate::support::RELEASE;

/// The executable `script/agent-host` builds, which `script/check` runs before these tests.
pub fn compiled_host() -> PathBuf {
    let host =
        PathBuf::from(env!("KOYO_CHECKOUT")).join("koyo-js/koyo-agent-host/dist/koyo-agent-host");
    assert!(
        host.is_file(),
        "{} isn't there: run script/agent-host first",
        host.display()
    );
    host
}

/// The Koyo the tests' hosts are started for, which none of them runs.
pub const KOYO: &str = "/Applications/Koyo.app/Contents/MacOS/koyo";

/// A real host in `dir`, on the fake provider.
pub fn real(dir: &DaemonDir) -> OwnHost {
    let (program, folder) = (compiled_host(), dir.clone());
    OwnHost::new(dir.clone(), RELEASE, move || {
        let mut command = client::host_command(&program, Path::new(KOYO), &[], &folder);
        command.env("KOYO_AGENT_PROVIDER", "fake");
        command
    })
    .unwrap()
}

/// This machine's host as a stand-in plays it, which fails loudly should it have to be started.
pub fn never_starting(dir: &DaemonDir) -> OwnHost {
    OwnHost::new(dir.clone(), RELEASE, || {
        Command::new("/nonexistent/koyo-agent-host")
    })
    .unwrap()
}

/// A session with the host listening in `dir`, which only connects to it, as one with another
/// machine's host does.
pub fn connecting(dir: &DaemonDir) -> Arc<Session> {
    let socket = dir.socket();
    Session::over(
        move || koyo_daemon::connect(&socket),
        ClientKind::App,
        RELEASE,
    )
    .unwrap()
}
