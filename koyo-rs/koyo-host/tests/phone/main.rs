//! The phone's core (`koyo_phone`) against a host's real daemons: the terminal daemon, the
//! workspace service and the gateway as this crate's program runs them, the gateway on loopback,
//! and the compiled agent host on its fake provider. The phone joins by a code and reaches each
//! service through the gateway's front door, on its one connection to the host, as an iPhone
//! does over Tailscale (`pool`). No Tailscale, and no network beyond 127.0.0.1. Each host's
//! folder, and the phone's, is under the checkout's `target/`, by a few digits of a hash, for a
//! Unix socket's short path.

#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "a test fails loudly at the step that broke"
)]

#[path = "../../examples/phone_host/accounts.rs"]
mod accounts;
mod chats;
mod checkouts;
mod ffi;
#[path = "../../examples/phone_host/groups.rs"]
mod groups;
mod home;
#[path = "../../examples/phone_host/homes.rs"]
mod homes;
#[path = "../../examples/phone_host/host.rs"]
mod host;
mod layouts;
#[path = "../../examples/phone_host/look.rs"]
mod look;
#[path = "../../examples/phone_host/mac.rs"]
mod mac;
mod pool;
mod projects;
mod queue;
mod reconnect;
#[path = "../../examples/phone_host/running.rs"]
mod running;
#[path = "../support/scratch.rs"]
mod scratch;
mod set_up_again;
#[path = "../../examples/phone_host/settings.rs"]
mod settings;
mod switching;
mod terminals;
#[path = "../../examples/phone_host/tree.rs"]
mod tree;
mod unread;
mod worktrees;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use koyo_gateway_control::{Build, DeviceId};
use koyo_host::daemons::Machine;
use koyo_phone::packed::{Unpacked, unpack};
use koyo_phone::{Config, DeviceState, Phone, Service, ServiceState, State, Update};

use host::{Host, repository};
use scratch::scratch;

const PROGRAM: &str = env!("CARGO_BIN_EXE_koyo-host");
/// How long anything a test waits for may take.
const WAIT: Duration = Duration::from_secs(30);
/// The phone's heartbeat: how long it waits to dial a host again once its connection ended.
const HEARTBEAT: Duration = Duration::from_millis(250);

/// The agent host `script/agent-host` builds, which `script/check` runs before the tests.
fn agent_host() -> PathBuf {
    let host =
        PathBuf::from(env!("KOYO_CHECKOUT")).join("koyo-js/koyo-agent-host/dist/koyo-agent-host");
    assert!(
        host.is_file(),
        "{} isn't there: run script/agent-host first",
        host.display()
    );
    host
}

/// How `host`'s `service` stands in `state`.
fn stands(state: &State, host: DeviceId, service: Service) -> Option<ServiceState> {
    let State::Member { devices, .. } = state else {
        return None;
    };
    let device = devices.iter().find(|device| device.key == host)?;
    device.services.get(&service).cloned()
}

/// How `device` stands in `state`; none when it isn't listed.
fn standing(state: &State, device: DeviceId) -> Option<DeviceState> {
    let State::Member { devices, .. } = state else {
        return None;
    };
    (devices.iter())
        .find(|listed| listed.key == device)
        .map(|listed| listed.state.clone())
}

/// The Mac called `name`, in a folder of its own, with all four daemons running: its gateway
/// passes the phone's calls to its app, which runs once a test starts it (`mac`).
fn started(name: &str) -> Host {
    started_as(name, Machine::Mac)
}

/// The host called `name`, a `machine`, in a folder of its own, with all four daemons running.
fn started_as(name: &str, machine: Machine) -> Host {
    let programs = (Path::new(PROGRAM), agent_host());
    Host::start(&scratch(name), name, (programs.0, &programs.1), machine).unwrap()
}

/// koyo-phone's phone, its folder under the checkout, removed when dropped, and what it hands
/// the app read on a channel, so a test waits for each with a deadline.
struct TestPhone {
    phone: Option<Phone>,
    /// Its key's seed, which it starts again with.
    seed: [u8; 32],
    root: PathBuf,
    updates: Receiver<Update>,
    /// Each terminal's screen, by its handle: every frame read over the screen before it as
    /// it comes, as the app reads them, whatever a test waits for meanwhile.
    screens: Arc<Mutex<HashMap<String, Unpacked>>>,
}

impl TestPhone {
    fn new() -> TestPhone {
        TestPhone::start(koyo_gateway_control::random().unwrap(), scratch("phone"))
    }

    /// The phone whose key `seed` makes, its folder in `root`.
    fn start(seed: [u8; 32], root: PathBuf) -> TestPhone {
        TestPhone::beating(HEARTBEAT, seed, root)
    }

    /// The phone whose key `seed` makes, its folder in `root`, whose heartbeat is `heartbeat`.
    fn beating(heartbeat: Duration, seed: [u8; 32], root: PathBuf) -> TestPhone {
        let build = Build {
            release: "test".parse().unwrap(),
            commit: env!("KOYO_COMMIT").parse().unwrap(),
        };
        let mut config = Config::new(root.join("phone"), "phone".parse().unwrap(), build);
        config.heartbeat = heartbeat;
        let (sent, updates) = channel();
        let screens = Arc::new(Mutex::new(HashMap::new()));
        let shown = Arc::clone(&screens);
        let phone = Phone::start(&seed, config, move |update: &Update| {
            if let Update::Frame {
                terminal, packed, ..
            } = update
            {
                let mut screens = shown.lock().unwrap();
                let read = unpack(packed, screens.get(&terminal.0)).unwrap();
                screens.insert(terminal.0.clone(), read);
            }
            let _ = sent.send(update.clone());
        })
        .unwrap();
        TestPhone {
            phone: Some(phone),
            seed,
            root,
            updates,
            screens,
        }
    }

    /// Stops the phone: its key's seed and its folder, which it starts again with, and the updates it
    /// handed on that weren't read, to its last.
    fn stop(mut self) -> ([u8; 32], PathBuf, Vec<Update>) {
        drop(self.phone.take());
        (self.seed, std::mem::take(&mut self.root), self.updates.try_iter().collect())
    }

    fn phone(&self) -> &Phone {
        self.phone.as_ref().unwrap()
    }

    /// Joins `host`'s pool with a code it shows.
    fn join(&self, host: &Host) {
        self.phone().join(&host.code(WAIT).unwrap()).unwrap();
    }

    /// Updates until one where `holds` gives something, which it returns.
    fn until<T>(&self, what: &str, holds: impl Fn(&Update) -> Option<T>) -> T {
        loop {
            let update = self
                .updates
                .recv_timeout(WAIT)
                .unwrap_or_else(|error| panic!("{what} didn't happen within {WAIT:?}: {error}"));
            if let Some(found) = holds(&update) {
                return found;
            }
        }
    }

    /// States until one where `holds` holds.
    fn until_state(&self, what: &str, holds: impl Fn(&State) -> bool) {
        self.until(what, |update| match update {
            Update::State(state) if holds(state) => Some(()),
            _ => None,
        });
    }
}

impl Drop for TestPhone {
    fn drop(&mut self) {
        drop(self.phone.take());
        if !self.root.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}
