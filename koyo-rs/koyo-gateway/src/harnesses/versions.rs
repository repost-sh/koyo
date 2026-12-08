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
//! this machine (`sought`). What's under way is recorded as it starts. A failed install is tried
//! again after a wait that doubles from [`FIRST_WAIT`] to [`MOST_WAIT`], and at once when the
//! pool's version changes.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, select};
use koyo_daemon::harnesses::record::{self, Bringing, Had, Installed};
use koyo_daemon::harnesses::{
    Found, Harness, Installer, Versions, compare, home, machine_file, newest, on_path, path_dirs,
};
use koyo_gateway_control::{Bytes, Key, Kind, Record, Value};

use super::sought::Sought;
use super::{Heard, followed, install, settle, spawn};
use crate::gateway::{Gateway, Over, Writing};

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
    /// How many times in a row it failed.
    failed: u32,
    at: Instant,
}

/// Keeps this device's harnesses at the pool's versions and records them, on a thread of its
/// own, in the login environment `login`, for as long as the gateway runs.
pub fn start(gateway: Arc<Gateway>, login: Vec<(OsString, OsString)>) -> Result<(), String> {
    let kind: Kind = record::KIND.parse()?;
    let root = gateway.config.dir.root().to_owned();
    let data = root.parent().unwrap_or(&root).to_owned();
    let (nudging, nudged) = crossbeam_channel::unbounded();
    let sought = Sought::new(nudging).map_err(|error| format!("couldn't watch: {error}"))?;
    let hearing = followed(&gateway, &kind, "gateway-harness-versions-records")?;
    let keeping = Keeping {
        device: gateway.device().to_string(),
        gateway,
        kind,
        home: home(&login),
        data,
        login,
        versions: Versions::default(),
        held: BTreeMap::new(),
        bringing: BTreeMap::new(),
        retries: BTreeMap::new(),
        sought,
    };
    spawn("gateway-harness-versions", move || keeping.run(&hearing, &nudged))
        .map_err(|error| error.to_string())
}

/// The thread that keeps the harnesses' versions.
struct Keeping {
    gateway: Arc<Gateway>,
    kind: Kind,
    /// This device, as the names of its records start.
    device: String,
    /// The data folder, whose `machine.json` says where Koyo's settings put a harness.
    data: PathBuf,
    home: PathBuf,
    login: Vec<(OsString, OsString)>,
    versions: Versions,
    /// The pool's records of the harnesses, by name, as the gateway holds them.
    held: BTreeMap<String, Record>,
    /// Bringing each harness to the pool's version here, under way or stopped.
    bringing: BTreeMap<Harness, Bringing>,
    retries: BTreeMap<Harness, Retry>,
    sought: Sought,
}

impl Keeping {
    fn run(mut self, hearing: &Receiver<Heard>, nudged: &Receiver<()>) {
        let Ok(Heard::Began(records)) = hearing.recv() else {
            return log::warn!("the harnesses' records weren't sent");
        };
        self.hold(records);
        self.step();
        loop {
            let retry = (self.retries.values().map(|retry| retry.at).min())
                .map_or_else(crossbeam_channel::never, crossbeam_channel::at);
            select! {
                recv(hearing) -> heard => {
                    let Ok(heard) = heard else {
                        break;
                    };
                    if !self.hear(heard, hearing) {
                        break;
                    }
                }
                recv(nudged) -> nudge => {
                    if nudge.is_err() {
                        break;
                    }
                    settle(nudged);
                }
                recv(retry) -> _ => {}
            }
            self.step();
        }
        log::warn!("stopped keeping the harnesses' versions");
    }

    fn hold(&mut self, records: Vec<Record>) {
        for record in records {
            self.held.insert(record.key().name.as_str().to_owned(), record);
        }
    }

    /// Takes in `heard`, and all else the gateway said meanwhile: false once the gateway's
    /// following ended.
    fn hear(&mut self, heard: Heard, hearing: &Receiver<Heard>) -> bool {
        let mut next = Some(heard);
        while let Some(heard) = next {
            match heard {
                Heard::Taken(records) => self.hold(records),
                Heard::Dropped(keys) => {
                    for key in keys {
                        self.held.remove(key.name.as_str());
                    }
                }
                Heard::Began(_) => return false,
            }
            next = hearing.try_recv().ok();
        }
        true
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
            self.install(next, &here);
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
        let mut versions: BTreeMap<Harness, Vec<String>> = BTreeMap::new();
        for (name, held) in &self.held {
            let Some((device, harness)) = record::named(name) else {
                continue;
            };
            let Value::Bytes(bytes) = held.value() else {
                continue;
            };
            let version = Had::of(bytes.as_slice()).and_then(|had| had.version().map(str::to_owned));
            if let Some(version) = version.filter(|_| device != self.device) {
                versions.entry(harness).or_default().push(version);
            }
        }
        for (harness, found) in here {
            let version = found.as_ref().and_then(|found| found.version.clone());
            versions.entry(*harness).or_default().extend(version);
        }
        (versions.into_iter())
            .filter_map(|(harness, versions)| {
                let newest = newest(versions.iter().map(String::as_str))?.to_owned();
                Some((harness, newest))
            })
            .collect()
    }

    /// Where bringing each harness to the pool's version stands now: nothing to bring, why it
    /// can't be, or a failed install waiting to be tried again. The first install to run now.
    fn decide(&mut self, here: &Here) -> Option<Next> {
        let pool = self.pool(here);
        let now = Instant::now();
        let mut next = None;
        for harness in Harness::ALL {
            let has = here.get(&harness).and_then(Option::as_ref);
            let Some(to) = pool.get(&harness).filter(|to| behind(has, to)) else {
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
            if self.bringing.get(&harness).is_some_and(|bringing| bringing.to() != to) {
                self.bringing.remove(&harness);
            }
            let waits = (self.retries.get(&harness))
                .is_some_and(|retry| retry.to == *to && retry.at > now);
            if !waits && next.is_none() {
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

    /// Runs the install `next`, recording first that it does; then its harness is at the
    /// version it installs, or it failed, why recorded, and is tried again later.
    fn install(&mut self, next: Next, here: &Here) {
        let Next {
            harness,
            to,
            installer,
        } = next;
        let installing = Bringing::Installing { to: to.clone() };
        self.bringing.insert(harness, installing);
        self.record(here);
        log::info!("installing {harness} {to}");
        let ran = install::run(&installer, &self.login, &self.home);
        let now = harness.found(&self.data, &self.login, &mut self.versions);
        let error = match (ran, &now) {
            (Err(error), _) => Some(error),
            (Ok(()), None) => Some(format!("it ran, but no {harness} is found")),
            (Ok(()), Some(found)) if behind(Some(found), &to) => Some(format!(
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
        let failed = (self.retries.get(&harness))
            .filter(|retry| retry.to == to)
            .map_or(1, |retry| retry.failed.saturating_add(1));
        let retry = Retry {
            to: to.clone(),
            failed,
            at: Instant::now() + wait(failed),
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
                installed: (here.get(&harness).and_then(Option::as_ref)).map(|found| Installed {
                    version: found.version.clone(),
                }),
                bringing: self.bringing.get(&harness).cloned(),
            };
            let name = record::name(&self.device, harness);
            let held = self.held.get(&name).map(Record::value);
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
                        kind: self.kind.clone(),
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
            Ok(held_now) => self.hold(held_now),
            Err(failure) => log::warn!("couldn't record the harnesses' versions: {failure}"),
        }
    }

    /// Watches where each harness may be, Koyo's settings of where, each program an installer
    /// needs, and the file each harness found `here` leads to.
    fn arm(&mut self, here: &Here) {
        let mut paths = BTreeSet::from([machine_file(&self.data)]);
        for harness in Harness::ALL {
            paths.extend(harness.sought(&self.data, &self.login));
            for program in harness.needs() {
                paths.extend(path_dirs(&self.login).map(|dir| dir.join(program)));
            }
        }
        for found in here.values().flatten() {
            paths.extend(std::fs::canonicalize(&found.executable));
        }
        self.sought.arm(paths);
    }
}

/// Whether a harness as this device `has` it is behind `to`: missing, or of an older version.
/// One whose version can't be read, or isn't one of numbers, is never taken for behind.
fn behind(has: Option<&Found>, to: &str) -> bool {
    match has {
        None => true,
        Some(found) => (found.version.as_deref())
            .is_some_and(|version| compare(version, to) == Some(std::cmp::Ordering::Less)),
    }
}

/// How long an install that failed `failed` times in a row waits to be tried again.
fn wait(failed: u32) -> Duration {
    let doubled = FIRST_WAIT.saturating_mul(1 << failed.saturating_sub(1).min(16));
    doubled.min(MOST_WAIT)
}
