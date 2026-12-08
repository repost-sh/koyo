//! The harnesses' versions across the pool (`docs/hosts.md` 5.2): each device records each
//! harness it has and its version, found by the one rule (`koyo_daemon::harnesses`), a record of
//! kind `harness` named `<device>/<harness>` (`record`), and records it again when it changes. The
//! pool's version of a harness is the newest any device records. A device that lacks a harness
//! the pool has, or has an older version, runs that harness's own installer at the pool's
//! version (`install`); where the installer can't take a version, or needs a program the login
//! `PATH` lacks, it records why instead and goes on with the others.
//!
//! One thread does it all, so one installer runs at a time: at the gateway's start, as the pool's
//! records change, and as a harness, or a program an installer needs, comes, goes or changes on
//! this machine (`watch`). Every harness behind the pool's version is recorded as being brought
//! to it, or why it can't be, before any installer runs. A failed install is tried again after a
//! wait that doubles from [`FIRST_WAIT`] to [`MOST_WAIT`] (`koyo_daemon::backoff`), and at once
//! when the pool's version changes.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, select};
use koyo_daemon::agent_host;
use koyo_daemon::backoff::Backoff;
use koyo_daemon::harnesses::record::{self, Bringing, Had, Installed, behind, pool_version};
use koyo_daemon::harnesses::{Found, Harness, Installer, Versions, home, on_path, path_dirs};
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

/// Keeps this device's harnesses at the pool's versions and records them, on a thread of its
/// own, in the login environment `login`, for as long as the gateway runs.
pub fn start(gateway: Arc<Gateway>, login: Vec<(OsString, OsString)>) -> Result<(), String> {
    let root = gateway.config.dir.root().to_owned();
    let data = root.parent().unwrap_or(&root).to_owned();
    let (changes, seen) = crossbeam_channel::unbounded();
    let watch = Watch::new(changes).map_err(|error| format!("couldn't watch: {error}"))?;
    let (held, heard) = HeldRecords::follow(&gateway, &[HARNESS]);
    let keeping = Keeping {
        device: gateway.device().to_string(),
        gateway,
        home: home(&login),
        data,
        login,
        versions: Versions::default(),
        held,
        bringing: BTreeMap::new(),
        retries: BTreeMap::new(),
        watch,
    };
    koyo_daemon::spawn("gateway-harness-versions", move || keeping.run(&heard, &seen))
        .map_err(|error| error.to_string())
}

/// The thread that keeps the harnesses' versions.
struct Keeping {
    gateway: Arc<Gateway>,
    /// This device, as the names of its records start.
    device: String,
    /// The data folder, whose agent host's `machine.json` says where Koyo's settings put a
    /// harness.
    data: PathBuf,
    home: PathBuf,
    login: Vec<(OsString, OsString)>,
    versions: Versions,
    /// The pool's records of the harnesses, as the gateway holds them.
    held: HeldRecords,
    /// Bringing each harness to the pool's version here, under way or stopped.
    bringing: BTreeMap<Harness, Bringing>,
    retries: BTreeMap<Harness, Retry>,
    watch: Watch,
}

impl Keeping {
    fn run(mut self, heard: &Receiver<Followed>, seen: &Receiver<Changed>) {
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
                recv(retry) -> _ => {}
            }
            self.step();
        }
        log::warn!("stopped keeping the harnesses' versions");
    }

    /// Looks at each harness here, records what changed, and installs each the pool has a newer
    /// version of that can be installed now, one after another; then watches where they are.
    fn step(&mut self) {
        let here = loop {
            let here = self.look();
            let next = self.decide(&here);
            self.record(&here);
            let Some(next) = next else {
                break here;
            };
            self.install(next);
        };
        self.arm(&here);
    }

    fn look(&mut self) -> Here {
        (Harness::ALL.into_iter())
            .map(|harness| {
                let found = harness.found(&self.data, &self.login, &mut self.versions);
                (harness, found)
            })
            .collect()
    }

    /// The pool's version of each harness: the newest its devices record, this one as it is
    /// `here`.
    fn pool(&self, here: &Here) -> BTreeMap<Harness, String> {
        let mine = format!("{}/", self.device);
        let theirs = (self.held.of_kind(&HARNESS))
            .filter(|(name, _)| !name.starts_with(&mine))
            .filter_map(|(name, held)| Some((name.to_owned(), Had::of(held.value().bytes()?)?)));
        let ours = here.iter().map(|(harness, found)| {
            let installed = installed(found.as_ref());
            let had = Had {
                installed,
                bringing: None,
            };
            (record::name(&self.device, *harness), had)
        });
        let records: Vec<(String, Had)> = theirs.chain(ours).collect();
        let records = || records.iter().map(|(name, had)| (name.as_str(), had));
        (Harness::ALL.into_iter())
            .filter_map(|harness| Some((harness, pool_version(records(), harness)?.to_owned())))
            .collect()
    }

    /// Where bringing each harness to the pool's version stands now, for every one behind it:
    /// installing, why it can't be, or a failed install waiting to be tried again. The first
    /// install to run now.
    fn decide(&mut self, here: &Here) -> Option<Next> {
        let pool = self.pool(here);
        let now = Instant::now();
        let mut next = None;
        for harness in Harness::ALL {
            let has = here.get(&harness).and_then(Option::as_ref);
            let Some(to) = pool.get(&harness).filter(|to| behind(installed(has).as_ref(), to))
            else {
                self.bringing.remove(&harness);
                self.retries.remove(&harness);
                continue;
            };
            let installer = match self.installer(harness, to) {
                Ok(installer) => installer,
                Err(why) => {
                    self.bringing.insert(harness, why);
                    self.retries.remove(&harness);
                    continue;
                }
            };
            let waits = (self.retries.get(&harness))
                .is_some_and(|retry| retry.to == *to && retry.at > now);
            if waits {
                continue;
            }
            let installing = Bringing::Installing { to: to.clone() };
            self.bringing.insert(harness, installing);
            if next.is_none() {
                next = Some(Next {
                    harness,
                    to: to.clone(),
                    installer,
                });
            }
        }
        next
    }

    /// The installer that brings `harness` to `to` here; else why it can't: it takes no
    /// version, or needs a program the login `PATH` lacks.
    fn installer(&self, harness: Harness, to: &str) -> Result<Installer, Bringing> {
        let to = to.to_owned();
        let Some(installer) = harness.installer(&to) else {
            return Err(Bringing::NoVersion { to });
        };
        match (harness.needs().iter()).find(|program| on_path(program, &self.login).is_none()) {
            Some(lacks) => Err(Bringing::Needs {
                to,
                program: (*lacks).to_owned(),
            }),
            None => Ok(installer),
        }
    }

    /// Runs the install `next`, which was recorded as under way: then its harness is at the
    /// version it installs, or it failed, why recorded, and is tried again later.
    fn install(&mut self, next: Next) {
        let Next {
            harness,
            to,
            installer,
        } = next;
        log::info!("installing {harness} {to}");
        let ran = install::run(&installer, &self.login, &self.home);
        let now = harness.found(&self.data, &self.login, &mut self.versions);
        let error = match (ran, &now) {
            (Err(error), _) => Some(error),
            (Ok(()), None) => Some(format!("it ran, but no {harness} is found")),
            (Ok(()), Some(found)) if behind(installed(Some(found)).as_ref(), &to) => Some(format!(
                "it ran, but the {harness} found first, {}, is {}",
                found.executable.display(),
                found.version.as_deref().unwrap_or("of no version"),
            )),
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

    /// Watches where each harness may be, Koyo's settings of where, each program an installer
    /// needs, and the file each harness found `here` leads to.
    fn arm(&mut self, here: &Here) {
        let machine = agent_host::machine_file(&agent_host::dir(&self.data));
        let mut paths = BTreeSet::from([machine]);
        for harness in Harness::ALL {
            paths.extend(harness.sought(&self.data, &self.login));
            for program in harness.needs() {
                paths.extend(path_dirs(&self.login).map(|dir| dir.join(program)));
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
