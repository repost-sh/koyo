//! The harnesses on this machine and their files, one way from a host's main machine
//! (`docs/hosts.md` 5.2). Each listed file (`list`) is a record of kind `file`, named
//! `<device>/<harness>/<path under its folder>` after the main machine it's on, whose value is its
//! contents, by their hash, with whether it runs as a program, or that it's removed; a listed key
//! of a file a harness shares, as the `mcpServers` of Claude Code's global config, is one record,
//! its JSON. On a main machine, one whose window has shown a code, the gateway watches the list on
//! its own machine and records what changed there (`recording`), and writes nothing; on a host it
//! writes its main machine's records into Koyo's copies' folders and records nothing (`taking`);
//! on a device that is neither it reads, records and writes nothing. One thread does it all, so the
//! records taken and a change here are decided one after the other; it switches from one to the
//! other as the device's role (`crate::role`) changes. The harnesses themselves, each device's
//! version of each, and a host's copies of its main machine's at its versions, are `versions'`.
//!
//! It runs in the login environment of its user's shell, read once (`koyo_daemon::login`): the
//! home it names, and the `PATH` the harnesses and their installers are found on.

mod install;
mod list;
mod reconcile;
mod recording;
mod scan;
mod taking;
mod versions;
mod write;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::{Receiver, select};
use koyo_gateway_control::harness_role::HarnessRole;
use koyo_gateway_control::kinds::FILE;
use koyo_gateway_control::{DeviceId, Followed, Record};

use self::recording::Recording;
use self::taking::Taking;
use crate::following::HeldRecords;
use crate::gateway::Gateway;
use crate::watch::{Changed, Watch, settle};

/// Keeps the harnesses of the user this process runs as, and their files, as the device's role
/// says, in the user's login environment `login`, on threads of their own, for as long as the
/// daemon runs: one keeps the files, another the harnesses' versions.
pub fn start(gateway: &Arc<Gateway>, login: &[(OsString, OsString)]) {
    if let Err(error) = versions::start(Arc::clone(gateway), login.to_vec()) {
        log::error!("couldn't keep the harnesses' versions: {error}");
    }
    let files = Files::start(Arc::clone(gateway), login).and_then(|(files, heard)| {
        koyo_daemon::spawn("gateway-harness-files", move || files.run(&heard))
            .map_err(|error| error.to_string())
    });
    if let Err(error) = files {
        log::error!("couldn't keep the harnesses' files: {error}");
    }
}

/// The name of `device`'s record of the listed file `name`.
fn named(device: &impl Display, name: &str) -> String {
    format!("{device}/{name}")
}

/// What both ways of keeping the files share: the gateway, this device, the pool's records of the
/// files as the gateway holds them, and a watch of the files.
struct Shared {
    gateway: Arc<Gateway>,
    device: DeviceId,
    held: HeldRecords,
    watch: Watch,
}

impl Shared {
    /// This device's record of the listed file `name`.
    fn own(&self, name: &str) -> Option<&Record> {
        self.held.get(&FILE, &named(&self.device, name))
    }

    /// The listed names this device records.
    fn own_names(&self) -> impl Iterator<Item = &str> {
        let mine = named(&self.device, "");
        (self.held.of_kind(&FILE)).filter_map(move |(name, _)| name.strip_prefix(mine.as_str()))
    }
}

/// How the files are kept, as the device's role is.
enum Keeping {
    /// Neither a main machine nor a host: no file is read, recorded or written.
    Nothing,
    Main(Recording),
    Host(Taking),
}

/// The thread that keeps the files.
struct Files {
    shared: Shared,
    /// The data folder.
    data: PathBuf,
    login: Vec<(OsString, OsString)>,
    keeping: Keeping,
    /// The machine's changes to what a watch watches, and to the device's role.
    seen: Receiver<Changed>,
    roles: Receiver<HarnessRole>,
}

impl Files {
    /// The files as the device's role and the login environment `login` say, and the records
    /// followed and each change to them.
    fn start(
        gateway: Arc<Gateway>,
        login: &[(OsString, OsString)],
    ) -> Result<(Files, Receiver<Followed>), String> {
        let root = gateway.config.dir.root().to_owned();
        let data = root.parent().unwrap_or(&root).to_owned();
        let (changes, seen) = crossbeam_channel::unbounded();
        let watch = Watch::new(changes).map_err(|error| format!("couldn't watch: {error}"))?;
        let (held, heard) = HeldRecords::follow(&gateway, &[FILE]);
        let (role, roles) = gateway.role.hear();
        let shared = Shared {
            device: gateway.device(),
            gateway,
            held,
            watch,
        };
        let keeping = keeping(role, &data, &root, login)?;
        let files = Files {
            shared,
            data,
            login: login.to_vec(),
            keeping,
            seen,
            roles,
        };
        Ok((files, heard))
    }

    fn run(mut self, heard: &Receiver<Followed>) {
        self.everything();
        let (seen, roles) = (self.seen.clone(), self.roles.clone());
        loop {
            select! {
                recv(heard) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    let taken = self.shared.held.take(change, heard);
                    let names = taken.into_iter().map(|key| key.name.as_str().to_owned());
                    self.decide(names.collect());
                }
                recv(seen) -> first => {
                    let Ok(first) = first else {
                        break;
                    };
                    let burst = settle(first, &seen);
                    if let Keeping::Main(recording) = &mut self.keeping {
                        recording.changed(&mut self.shared, &burst);
                    }
                }
                recv(roles) -> role => {
                    let Ok(role) = role else {
                        break;
                    };
                    let root = self.shared.gateway.config.dir.root().to_owned();
                    match keeping(role, &self.data, &root, &self.login) {
                        Ok(keeping) => self.keeping = keeping,
                        Err(error) => {
                            log::error!("couldn't keep the harnesses' files: {error}");
                            break;
                        }
                    }
                    self.everything();
                }
            }
        }
        log::warn!("stopped keeping the harnesses' files");
    }

    /// Decides every listed file there is.
    fn everything(&mut self) {
        match &mut self.keeping {
            Keeping::Nothing => self.shared.watch.arm(&BTreeSet::new(), &BTreeSet::new()),
            Keeping::Main(recording) => recording.everything(&mut self.shared),
            Keeping::Host(taking) => taking.everything(&mut self.shared),
        }
    }

    /// Decides the records `names`, as they were taken.
    fn decide(&mut self, names: BTreeSet<String>) {
        match &mut self.keeping {
            Keeping::Nothing => {}
            Keeping::Main(recording) => {
                let mine = named(&self.shared.device, "");
                let own = names.iter().filter_map(|name| name.strip_prefix(&mine));
                let own: BTreeSet<String> = own.map(str::to_owned).collect();
                recording.decide_names(&mut self.shared, own);
            }
            Keeping::Host(taking) => taking.take_all(&self.shared, names),
        }
    }
}

/// How the files of the data folder `data`, whose gateway's folder is `root`, are kept on a
/// device of the role `role`, in the login environment `login`.
fn keeping(
    role: HarnessRole,
    data: &Path,
    root: &Path,
    login: &[(OsString, OsString)],
) -> Result<Keeping, String> {
    match role {
        HarnessRole::Neither => Ok(Keeping::Nothing),
        HarnessRole::Records => Recording::new(data, login).map(Keeping::Main),
        HarnessRole::Follows { main } => Taking::new(main, data, root, login).map(Keeping::Host),
    }
}
