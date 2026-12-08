//! The harnesses' versions (`docs/hosts.md` 5.2): a main machine, one whose window has shown a
//! code, and a host each record each harness they have and its version, found by the one rule
//! (`koyo_daemon::harnesses`), a record of kind `harness` named `<device>/<harness>` (`record`),
//! and record it again when it changes: a main machine the person's own, where Koyo installs and
//! changes nothing; a host Koyo's copies. A device that is neither records, installs and watches
//! nothing (`koyo_gateway_control::harness_role`).
//!
//! A host keeps a copy of each harness its main machine records, at exactly that version, up or
//! down: one missing, or at another version, it installs with the harness's own installer at that
//! version, run in Koyo's folder (`install`); of one its main machine records it no longer has, it
//! removes the copy's programs and keeps its configuration folder; one Koyo never puts on a host,
//! or whose installer needs a program the login `PATH` lacks, it records why instead and goes on
//! with the others. With no record of a harness from its main machine, as when that machine left
//! the pool, it changes nothing of it.
//!
//! One thread does it all, so one installer runs at a time: at the gateway's start, as the main
//! machine or its records change, and as a harness, or a program an installer needs, comes, goes
//! or changes on this machine (`watch`). Every copy to bring is recorded as being brought to its
//! version, or why it can't be, before any installer runs. A failed install is tried again after
//! a wait that doubles from [`FIRST_WAIT`] to [`MOST_WAIT`] (`koyo_daemon::backoff`), and at once
//! when the main machine's version changes.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, select};
use koyo_daemon::agent_host;
use koyo_daemon::backoff::Backoff;
use koyo_daemon::harnesses::record::{self, Bringing, Had, Installed};
use koyo_daemon::harnesses::{Copies, Found, Harness, Installer, Role, Versions, on_path, path_dirs};
use koyo_gateway_control::harness_role::HarnessRole;
use koyo_gateway_control::kinds::HARNESS;
use koyo_gateway_control::{Bytes, Followed, Key, Record, Value};

use super::install;
use crate::following::HeldRecords;
use crate::gateway::{Gateway, Over, Writing};
use crate::watch::{Changed, Watch, settle};

/// How long after an install failed it's tried again the first time.
const FIRST_WAIT: Duration = Duration::from_secs(5);
/// The longest it waits to be tried again.
const MOST_WAIT: Duration = Duration::from_hours(1);

/// Each harness as this machine has it, `None` where it has none.
type Here = BTreeMap<Harness, Option<Found>>;

/// An install to run now: of `harness`, bringing it to `to`, by `installer`.
struct Next {
    harness: Harness,
    to: String,
    installer: Installer,
}

/// A failed install waiting to be tried again.
struct Retry {
    /// The version it installs.
    to: String,
    /// The waits after each failure in a row.
    backoff: Backoff,
    at: Instant,
}

/// What a main machine's record says of a harness, as a host keeps its copy.
enum Target {
    /// No record: the copy stays as it is.
    Unknown,
    /// It has none: the copy's programs go.
    None,
    /// It has it at this version, or of none it printed.
    At(Option<String>),
}

/// Keeps this device's harnesses as its role says and records them, on a thread of its own, in
/// the login environment `login`, for as long as the gateway runs.
pub fn start(gateway: Arc<Gateway>, login: Vec<(OsString, OsString)>) -> Result<(), String> {
    let root = gateway.config.dir.root().to_owned();
    let data = root.parent().unwrap_or(&root).to_owned();
    let (changes, seen) = crossbeam_channel::unbounded();
    let watch = Watch::new(changes).map_err(|error| format!("couldn't watch: {error}"))?;
    let (held, heard) = HeldRecords::follow(&gateway, &[HARNESS]);
    let (role, roles) = gateway.role.hear();
    let keeping = Keeping {
        device: gateway.device().to_string(),
        gateway,
        copies: Copies::in_data(&data),
        data,
        login,
        role,
        versions: Versions::default(),
        held,
        bringing: BTreeMap::new(),
        retries: BTreeMap::new(),
        watch,
    };
    koyo_daemon::spawn("gateway-harness-versions", move || {
        keeping.run(&heard, &seen, &roles);
    })
    .map_err(|error| error.to_string())
}

/// The thread that keeps the harnesses' versions.
struct Keeping {
    gateway: Arc<Gateway>,
    /// This device, as the names of its records start.
    device: String,
    /// The data folder, whose agent host's `machine.json` says where Koyo's settings put a
    /// harness on a main machine, and whose copies a host keeps.
    data: PathBuf,
    copies: Copies,
    login: Vec<(OsString, OsString)>,
    /// What the device is to the pool's harnesses: whether it records them, and the main
    /// machine a host follows.
    role: HarnessRole,
    versions: Versions,
    /// The pool's records of the harnesses, as the gateway holds them.
    held: HeldRecords,
    /// Bringing each copy to its main machine's version, under way or stopped.
    bringing: BTreeMap<Harness, Bringing>,
    retries: BTreeMap<Harness, Retry>,
    watch: Watch,
}

impl Keeping {
    fn run(
        mut self,
        heard: &Receiver<Followed>,
        seen: &Receiver<Changed>,
        roles: &Receiver<HarnessRole>,
    ) {
        self.step();
        loop {
            let retry = (self.retries.values().map(|retry| retry.at).min())
                .map_or_else(crossbeam_channel::never, crossbeam_channel::at);
            select! {
                recv(heard) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    self.held.take(change, heard);
                }
                recv(seen) -> first => {
                    let Ok(first) = first else {
                        break;
                    };
                    settle(first, seen);
                }
                recv(roles) -> role => {
                    let Ok(role) = role else {
                        break;
                    };
                    self.role = role;
                }
                recv(retry) -> _ => {}
            }
            self.step();
        }
        log::warn!("stopped keeping the harnesses' versions");
    }

    /// Removes the copies the main machine no longer has, looks at each harness here, records
    /// what changed, and installs each copy not at its main machine's version that can be
    /// installed now, one after another; then watches where they are. Nothing on a device that
    /// is neither a main machine nor a host.
    fn step(&mut self) {
        let Some(role) = self.role.keeps() else {
            self.watch.arm(&BTreeSet::new(), &BTreeSet::new());
            return;
        };
        let here = loop {
            self.remove_dropped();
            let here = self.look(role);
            let next = self.decide(&here);
            self.record(&here);
            let Some(next) = next else {
                break here;
            };
            self.install(next);
        };
        self.arm(role, &here);
    }

    fn look(&mut self, role: Role) -> Here {
        (Harness::ALL.into_iter())
            .map(|harness| {
                let found = harness.found(&self.data, role, &self.login, &mut self.versions);
                (harness, found)
            })
            .collect()
    }

    /// What the main machine's record says of `harness`; none on a main machine.
    fn target(&self, harness: Harness) -> Option<Target> {
        let main = self.role.main()?;
        let Some(held) = self.held.get(&HARNESS, &record::name(&main, harness)) else {
            return Some(Target::Unknown);
        };
        let had = held.value().bytes().and_then(Had::of).unwrap_or_default();
        Some(match had.installed {
            None => Target::None,
            Some(installed) => Target::At(installed.version),
        })
    }

    /// Removes the programs of each copy whose harness the main machine records it no longer
    /// has, its configuration folder kept.
    fn remove_dropped(&mut self) {
        for harness in Harness::ON_HOSTS {
            if !matches!(self.target(harness), Some(Target::None)) {
                continue;
            }
            for path in self.copies.programs(harness) {
                let removed = match std::fs::symlink_metadata(&path) {
                    Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&path),
                    Ok(_) => std::fs::remove_file(&path),
                    Err(_) => continue,
                };
                let path = path.display();
                match removed {
                    Ok(()) => log::info!("removed {path}: its main machine has no {harness}"),
                    Err(error) => log::warn!("couldn't remove {path}: {error}"),
                }
            }
        }
    }

    /// Where bringing each copy to its main machine's version stands now, for every one not at
    /// it: installing, why it can't be, or a failed install waiting to be tried again. The first
    /// install to run now. Nothing on a main machine.
    fn decide(&mut self, here: &Here) -> Option<Next> {
        let now = Instant::now();
        let mut next = None;
        for harness in Harness::ALL {
            let Some(Target::At(Some(to))) = self.target(harness) else {
                self.bringing.remove(&harness);
                self.retries.remove(&harness);
                continue;
            };
            let has = here.get(&harness).and_then(Option::as_ref);
            let at = has.and_then(|found| found.version.as_deref()) == Some(to.as_str());
            let installer = match self.installer(harness, &to) {
                Ok(_) if at => {
                    self.bringing.remove(&harness);
                    self.retries.remove(&harness);
                    continue;
                }
                Ok(installer) => installer,
                Err(why) => {
                    self.bringing.insert(harness, why);
                    self.retries.remove(&harness);
                    continue;
                }
            };
            let waits = (self.retries.get(&harness))
                .is_some_and(|retry| retry.to == to && retry.at > now);
            if waits {
                continue;
            }
            let installing = Bringing::Installing { to: to.clone() };
            self.bringing.insert(harness, installing);
            if next.is_none() {
                next = Some(Next {
                    harness,
                    to,
                    installer,
                });
            }
        }
        next
    }

    /// The installer that brings `harness`'s copy to `to`; else why it can't: Koyo never puts it
    /// on a host, or it needs a program the login `PATH` lacks.
    fn installer(&self, harness: Harness, to: &str) -> Result<Installer, Bringing> {
        let to = to.to_owned();
        let installer = (harness.installer(&to))
            .map_err(|why| Bringing::not_on_hosts(why, to.clone()))?;
        match (harness.needs().iter()).find(|program| on_path(program, &self.login).is_none()) {
            Some(lacks) => Err(Bringing::Needs {
                to,
                program: (*lacks).to_owned(),
            }),
            None => Ok(installer),
        }
    }

    /// Runs the install `next`, which was recorded as under way: then its copy is at the version
    /// it installs, or it failed, why recorded, and is tried again later.
    fn install(&mut self, next: Next) {
        let Next {
            harness,
            to,
            installer,
        } = next;
        log::info!("installing {harness} {to}");
        let ran = install::run(&installer, &self.login, &self.copies);
        let now = harness.found(&self.data, Role::Host, &self.login, &mut self.versions);
        let error = match (ran, &now) {
            (Err(error), _) => Some(error),
            (Ok(()), None) => Some(format!("it ran, but no {harness} is found")),
            (Ok(()), Some(found)) if found.version.as_deref() != Some(to.as_str()) => {
                Some(format!(
                    "it ran, but {} is {}",
                    found.executable.display(),
                    found.version.as_deref().unwrap_or("of no version"),
                ))
            }
            (Ok(()), Some(_)) => None,
        };
        let Some(error) = error else {
            log::info!("installed {harness} {to}");
            self.bringing.remove(&harness);
            self.retries.remove(&harness);
            return;
        };
        log::warn!("couldn't install {harness} {to}: {error}");
        let mut backoff = (self.retries.get(&harness))
            .filter(|retry| retry.to == to)
            .map_or(Backoff::new(FIRST_WAIT, MOST_WAIT), |retry| retry.backoff);
        let retry = Retry {
            to: to.clone(),
            at: Instant::now() + backoff.next_wait(),
            backoff,
        };
        self.retries.insert(harness, retry);
        self.bringing.insert(harness, Bringing::Failed { to, error });
    }

    /// Records each harness as this device has it `here`, and bringing it, where that isn't
    /// what the pool holds of it.
    fn record(&mut self, here: &Here) {
        let mut writings = Vec::new();
        for harness in Harness::ALL {
            let had = Had {
                installed: installed(here.get(&harness).and_then(Option::as_ref)),
                bringing: self.bringing.get(&harness).cloned(),
            };
            let name = record::name(&self.device, harness);
            let held = self.held.get(&HARNESS, &name).map(Record::value);
            let value = if had == Had::default() {
                Value::Removed
            } else {
                match Bytes::try_from(had.value()) {
                    Ok(bytes) => Value::Bytes(bytes),
                    Err(error) => {
                        log::warn!("{name} can't be recorded: {error}");
                        continue;
                    }
                }
            };
            let known = held.unwrap_or(&Value::Removed);
            if *known == value {
                continue;
            }
            match name.parse() {
                Ok(name) => writings.push(Writing {
                    key: Key {
                        kind: HARNESS,
                        name,
                    },
                    value,
                    contents: None,
                    changed: None,
                    over: Over::Held,
                }),
                Err(error) => log::warn!("{name} can't be recorded: {error}"),
            }
        }
        if writings.is_empty() {
            return;
        }
        match self.gateway.write_records(writings) {
            Ok(held_now) => self.held.hold(held_now),
            Err(failure) => log::warn!("couldn't record the harnesses' versions: {failure}"),
        }
    }

    /// Watches where each harness may be, the file each harness found `here` leads to, and on a
    /// main machine Koyo's settings of where, on a host each program an installer needs.
    fn arm(&mut self, role: Role, here: &Here) {
        let mut paths = BTreeSet::new();
        if role == Role::Main {
            paths.insert(agent_host::machine_file(&agent_host::dir(&self.data)));
        }
        for harness in Harness::ALL {
            paths.extend(harness.sought(&self.data, role, &self.login));
            if role == Role::Host {
                for program in harness.needs() {
                    paths.extend(path_dirs(&self.login).map(|dir| dir.join(program)));
                }
            }
        }
        for found in here.values().flatten() {
            paths.extend(std::fs::canonicalize(&found.executable));
        }
        self.watch.arm(&paths, &BTreeSet::new());
    }
}

/// A harness `found` here, as a record says it is installed.
fn installed(found: Option<&Found>) -> Option<Installed> {
    found.map(|found| Installed {
        version: found.version.clone(),
    })
}
