//! Two hosts on loopback for proving the lane check without a tailnet
//! (`--visual-check-lane-hosts <command> <folder>`), registering nothing with the service manager:
//! their daemons started as the hosts check starts them (`loopback`), in `<folder>/one`, the data
//! folder the lane check runs on as this Mac, and `<folder>/two`, the other host, "Second Mac".
//!
//! - `up`: the second host's daemons and its gateway; the first's gateway stays on no network, as
//!   the lane check's app starts it, so remote access reads as off there. Its repository,
//!   `<folder>/projects/on-second`, made and added there as a project, as a person on the second
//!   host adds one (`docs/hosts.md` H1).
//! - `start-first`: the first's gateway on loopback, in place of that one.
//! - `join`: the second joins the first's pool with a code the first mints.
//! - `stop-second`, `start-second`: the second's gateway, stopped and started again.
//! - `close-chat <thread>`: the second's chat `thread` closed as another device closes one.
//! - `down`: both gateways, and each folder's daemons, stopped.
//!
//! Each gateway's loopback port is kept in `<folder>/ports`, so a later command reaches it.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use koyo_agent::client::{Client, Connected};
use koyo_daemon::agent_host;
use koyo_agent::protocol::ids::ThreadId;
use koyo_agent::protocol::methods::{ClientKind, HelloParams, TabParams, ThreadsTab};

use super::super::repository_at;
use super::loopback::{
    Folder, add_project, emptied, join, start_daemons, start_gateway, stop_daemons, stop_gateway,
};
use crate::blocking;
use crate::visual::Result;

/// What the two gateways are called in the pool.
const NAMES: (&str, &str) = ("First Mac", "Second Mac");

pub fn run() -> ExitCode {
    let mut args = std::env::args().skip_while(|arg| arg != "--visual-check-lane-hosts").skip(1);
    let (Some(command), Some(root)) = (args.next(), args.next()) else {
        return crate::visual::run(|| Err("usage: --visual-check-lane-hosts <command> <folder>".into()));
    };
    let root = PathBuf::from(root);
    let given: Vec<String> = args.collect();
    crate::visual::run(move || act(&command, &root, &given))
}

fn act(command: &str, root: &Path, given: &[String]) -> Result<Vec<String>> {
    let mut said = Vec::new();
    match command {
        "up" => up(root, &mut said)?,
        "start-first" => start_gateway(&first(root)?)?,
        "join" => join(&first(root)?, &second(root)?, &mut said)?,
        "stop-second" => stop_gateway(&second(root)?)?,
        "start-second" => start_gateway(&second(root)?)?,
        "close-chat" => {
            let thread = given.first().ok_or("usage: close-chat <folder> <thread>")?;
            close_chat(&root.join("two"), thread, &mut said)?;
        }
        "down" => down(root, &mut said),
        other => return Err(format!("no such command: {other}")),
    }
    said.push(format!("{command}: done"));
    Ok(said)
}

/// Closes the chat `thread` of the agent host of the data folder `data` as another device closes
/// one, the phone's way: a client of that host of its own tells it no tab shows the chat any more
/// (`threads.tab`), which closes it on every device.
fn close_chat(data: &Path, thread: &str, said: &mut Vec<String>) -> Result<()> {
    let hello = HelloParams::new(ClientKind::Test, env!("CARGO_PKG_VERSION"));
    let socket = agent_host::dir(data).socket();
    let params = TabParams {
        thread_id: ThreadId(thread.to_owned()),
        open: false,
    };
    blocking::in_test(|_may| {
        let stream = koyo_daemon::connect(&socket).map_err(|error| error.to_string())?;
        let connected = Client::over(stream, &hello).and_then(Connected::agreed);
        let connected = connected.map_err(|error| error.to_string())?;
        (connected.client.request::<ThreadsTab>(&params)).map_err(|error| error.to_string())
    })?;
    said.push(format!(
        "chat {thread} closed on {} by a client of its agent host of its own: threads.tab, open false",
        NAMES.1
    ));
    Ok(())
}

/// The second host's daemons and gateway, and its repository, a project there; the first's port
/// chosen.
fn up(root: &Path, said: &mut Vec<String>) -> Result<()> {
    std::fs::create_dir_all(root.join("one")).map_err(|error| error.to_string())?;
    let two = emptied(&root.join("two"))?;
    let one = Folder::at(&root.join("one"), NAMES.0, None)?;
    let two = Folder::at(&two, NAMES.1, None)?;
    let ports = format!("{} {}\n", one.port, two.port);
    std::fs::write(root.join("ports"), ports).map_err(|error| error.to_string())?;
    start_daemons(&two.data)?;
    start_gateway(&two)?;
    let project = repository_at(&root.join("projects").join("on-second"), "The second's.\n")?;
    add_project(&two.data, &project)?;
    said.push(format!("project={}", project.display()));
    said.push(format!("data={}", one.data.display()));
    Ok(())
}

/// The ports `up` kept.
fn ports(root: &Path) -> Result<(u16, u16)> {
    let kept = std::fs::read_to_string(root.join("ports")).map_err(|error| error.to_string())?;
    let mut ports = kept.split_whitespace().map(str::parse::<u16>);
    match (ports.next(), ports.next()) {
        (Some(Ok(one)), Some(Ok(two))) => Ok((one, two)),
        _ => Err(format!("{} doesn't hold two ports", root.join("ports").display())),
    }
}

fn first(root: &Path) -> Result<Folder> {
    Folder::at(&root.join("one"), NAMES.0, Some(ports(root)?.0))
}

fn second(root: &Path) -> Result<Folder> {
    Folder::at(&root.join("two"), NAMES.1, Some(ports(root)?.1))
}

/// Stops both gateways and each folder's daemons, saying what couldn't be.
fn down(root: &Path, said: &mut Vec<String>) {
    for folder in [second(root), first(root)] {
        match folder.and_then(|folder| stop_gateway(&folder)) {
            Ok(()) => {}
            Err(error) => said.push(error),
        }
    }
    for data in [root.join("two"), root.join("one")] {
        stop_daemons(&data, said);
    }
}
