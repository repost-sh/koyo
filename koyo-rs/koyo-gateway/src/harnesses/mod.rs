//! The harnesses on this machine and their files, one way from a host's main machine
//! (`docs/hosts.md` 5.2). Each listed file (`list`) is a record of kind `file`, named
//! `<device>/<harness>/<path under its folder>` after the main machine it's on, whose value is its
//! contents, by their hash, with whether it runs as a program, or that it's removed; a listed key
//! of a file a harness shares, as the `mcpServers` of Claude Code's global config, is one record,
//! its JSON. On a main machine, one some host of the pool follows (`crate::follows`), the gateway
//! watches the list on its own machine and records what changed there (`recording`), and writes
//! nothing; on a host it writes its main machine's records into Koyo's copies' folders and
//! records nothing (`taking`); on a device that is neither it reads, records and writes nothing.
//! One thread does it all, so the records taken and a change here are decided one after the
//! other; it switches from one to the other as the pool's records of whom each host follows
//! change. The harnesses themselves, each device's version of each, and a host's copies of its
//! main machine's at its versions, are `versions'`.
//!
//! It runs in the login environment of its user's shell, read once (`koyo_daemon::login`): the
//! home it names, and the `PATH` the harnesses and their installers are found on.
//!
//! On a server, the workspace service takes what it wrote into Koyo's copies into each worktree's
//! container, and has the listed keys spliced in there (`copy`).

pub mod copy;
mod install;
mod list;
mod recording;
mod scan;
mod taking;
mod versions;
mod write;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt::Display;
use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, select};
use koyo_gateway_control::kinds::{FILE, FOLLOWS};
use koyo_gateway_control::{DeviceId, Followed, Record};

use self::recording::Recording;
use self::taking::Taking;
use crate::follows;
use crate::following::HeldRecords;
use crate::gateway::Gateway;
use crate::watch::{Changed, Watch, settle};

/// Keeps the harnesses of the user this process runs as, and their files, as the pool's records
/// of whom each host follows say, in the user's login environment `login`, on threads of their
/// own, for as long as the daemon runs: one keeps the files, another the harnesses' versions.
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

/// The name of `device`'s record of the listed file `name`; with `""`, the start of the names of
/// all of them.
fn named(device: &impl Display, name: &str) -> String {
    format!("{device}/{name}")
}

/// What both ways of keeping the files share: the gateway, this device, the pool's records of the
/// files and of whom each host follows as the gateway holds them, and a watch of the files.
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

/// How the files are kept, as the pool's records of whom each host follows say.
enum Keeping {
    /// No host follows this device and it follows none: no file is read, recorded or written.
    Nothing,
    /// A main machine, which a host follows.
    Main(Recording),
    /// A host.
    Host(Taking),
}

/// The thread that keeps the files.
struct Files {
    shared: Shared,
    /// The data folder.
    data: PathBuf,
    login: Vec<(OsString, OsString)>,
    keeping: Keeping,
    /// The machine's changes to what a watch watches.
    seen: Receiver<Changed>,
}

impl Files {
    /// The files as the pool's records and the login environment `login` say, and the records
    /// followed and each change to them.
    fn start(
        gateway: Arc<Gateway>,
        login: &[(OsString, OsString)],
    ) -> Result<(Files, Receiver<Followed>), String> {
        let root = gateway.config.dir.root().to_owned();
        let data = root.parent().unwrap_or(&root).to_owned();
        let (changes, seen) = crossbeam_channel::unbounded();
        let watch = Watch::new(changes).map_err(|error| format!("couldn't watch: {error}"))?;
        let (held, heard) = HeldRecords::follow(&gateway, &[FILE, FOLLOWS]);
        let shared = Shared {
            device: gateway.device(),
            gateway,
            held,
            watch,
        };
        let mut files = Files {
            shared,
            data,
            login: login.to_vec(),
            keeping: Keeping::Nothing,
            seen,
        };
        files.keeping = files.followed()?.unwrap_or(Keeping::Nothing);
        Ok((files, heard))
    }

    fn run(mut self, heard: &Receiver<Followed>) {
        self.everything();
        let seen = self.seen.clone();
        loop {
            select! {
                recv(heard) -> change => {
                    let Ok(change) = change else {
                        break;
                    };
                    if let Err(error) = self.heard(change, heard) {
                        log::error!("couldn't keep the harnesses' files: {error}");
                        break;
                    }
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
            }
        }
        log::warn!("stopped keeping the harnesses' files");
    }

    /// Takes in `change`, and every other change heard meanwhile on `heard`: keeps the files
    /// another way, every one decided, when whom this device follows, or whether one follows it,
    /// changed; else decides the files' records it changed.
    fn heard(&mut self, change: Followed, heard: &Receiver<Followed>) -> Result<(), String> {
        let changed = self.shared.held.take(change, heard);
        if changed.iter().any(|key| key.kind == FOLLOWS)
            && let Some(keeping) = self.followed()?
        {
            self.keeping = keeping;
            self.everything();
            return Ok(());
        }
        let names = (changed.into_iter())
            .filter(|key| key.kind == FILE)
            .map(|key| key.name.as_str().to_owned());
        self.decide(names.collect());
        Ok(())
    }

    /// How the files are to be kept, as the records held say whom this device follows and
    /// whether a host follows it, where that isn't how they're kept now.
    fn followed(&self) -> Result<Option<Keeping>, String> {
        let shared = &self.shared;
        let main = follows::main_of(&shared.held, shared.device);
        let followed = follows::is_followed(&shared.held, shared.device);
        let kept = match (&self.keeping, main) {
            (Keeping::Host(taking), Some(main)) => taking.main == main,
            (Keeping::Main(_), None) => followed,
            (Keeping::Nothing, None) => !followed,
            (Keeping::Nothing | Keeping::Main(_), Some(_)) | (Keeping::Host(_), None) => false,
        };
        if kept {
            return Ok(None);
        }
        let dir = &shared.gateway.config.dir;
        let keeping = match main {
            Some(main) => Keeping::Host(Taking::new(main, &self.data, dir, &self.login)?),
            None if followed => Keeping::Main(Recording::new(&self.data, &self.login)?),
            None => Keeping::Nothing,
        };
        Ok(Some(keeping))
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
