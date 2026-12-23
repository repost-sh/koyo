//! A host on this Mac's loopback for the iPhone app's tests (`script/phone test`), started as
//! koyo-host's phone tests start one (`tests/phone`): the terminal daemon, the agent host on its
//! fake provider, the workspace service, and the gateway on `--network loopback`, its front door
//! the phone's one way in, all in a scratch folder the caller names, never the person's own.
//!
//! - `phone_host serve <folder> <koyo-host> <agent-host>`: a Mac called koyo-macbook with two
//!   projects, for the app's UI tests to join and work, driven over a control line on loopback
//!   whose address it prints first (`serve`); it runs until its standard input closes, and stops
//!   its daemons.
//! - `phone_host quit <address>`: tells a running `phone_host serve` on `<address>` to stop.
//! - `phone_host fixtures <folder> <koyo-host> <agent-host> <out>`: what the phone's core says,
//!   captured in `<out>` from a phone of the core's own that joins such a host and works its
//!   projects, chats, terminals and its app's layout: each request, answer, error and update as the C boundary
//!   carries it, JSON as serde writes it, and each terminal screen packed, with the core's own
//!   reading of it. The app's unit tests decode these, so they never decode JSON written by hand.

mod fixtures;
mod groups;
mod homes;
#[expect(dead_code, reason = "tests/phone builds the rest of the host it shares")]
mod host;
mod accounts;
mod look;
#[expect(dead_code, reason = "tests/phone builds the rest of the Mac's app it shares")]
mod mac;
mod running;
mod serve;
mod settings;
mod tree;

use std::io::Write as _;
use std::path::Path;

use koyo_host::daemons::Machine;

use host::{Failed, Host};

/// The build its phones run: this release, made from the commit the checkout is at.
fn build() -> Result<koyo_gateway_control::Build, String> {
    Ok(koyo_gateway_control::Build {
        release: host::RELEASE.parse()?,
        commit: env!("KOYO_COMMIT").parse()?,
    })
}

/// What `host`'s workspace service warned of so far, a line each: a slow machine's file watching
/// among it.
fn warned(host: &Host) -> Vec<String> {
    let log = std::fs::read_to_string(host.workspace().log()).unwrap_or_default();
    let warns = |line: &&str| line.contains(" WARN ") || line.contains(" ERROR ");
    log.lines().filter(warns).map(str::to_owned).collect()
}

fn main() -> Result<(), Failed> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match words.as_slice() {
        [command, folder, program, agent_host] if command == "serve" => {
            serve::serve(Path::new(folder), Path::new(program), Path::new(agent_host))
        }
        [command, address] if command == "quit" => serve::quit(address),
        [command, folder, program, agent_host, out] if command == "fixtures" => {
            let host = Host::start(
                Path::new(folder),
                "koyo-macbook",
                (Path::new(program), Path::new(agent_host)),
                Machine::Mac,
            )?;
            let captured = fixtures::capture(&host, Path::new(out));
            for line in warned(&host) {
                writeln!(std::io::stderr(), "the host's workspace service: {line}")?;
            }
            captured
        }
        _ => Err(
            "usage: phone_host serve <folder> <koyo-host> <agent-host>\n       \
                  phone_host quit <address>\n       \
                  phone_host fixtures <folder> <koyo-host> <agent-host> <out>"
                .into(),
        ),
    }
}
