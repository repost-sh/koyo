//! The clients the tests make of the app's kind: this machine's host, real or one that never
//! starts any for a stand-in host, and a client of a host it only connects to.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use koyo_agent::agent_client::AgentClient;
use koyo_agent::client::{self, Client};
use koyo_agent::own::OwnHost;
use koyo_agent::protocol::methods::ClientKind;
use koyo_daemon::DaemonDir;

use crate::support::hello;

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
    OwnHost::new(dir.clone(), hello(ClientKind::App), move || {
        let mut command = client::host_command(&program, Path::new(KOYO), &[], &folder);
        command.env("KOYO_AGENT_PROVIDER", "fake");
        command
    })
    .unwrap()
}

/// This machine's host as a stand-in plays it, which fails loudly should it have to be started.
pub fn never_starting(dir: &DaemonDir) -> OwnHost {
    OwnHost::new(dir.clone(), hello(ClientKind::App), || {
        Command::new("/nonexistent/koyo-agent-host")
    })
    .unwrap()
}

/// A client of the host listening in `dir`, which only connects to it, as one of another
/// machine's host does.
pub fn connecting(dir: &DaemonDir) -> Arc<AgentClient> {
    let socket = dir.socket();
    AgentClient::over(move || {
        Client::over(koyo_daemon::connect(&socket)?, &hello(ClientKind::App))
    })
    .unwrap()
}
