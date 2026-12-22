//! A Linux host's update (`docs/remote.md` 7.6): what it does when a client that is ahead asks
//! it to. The host has no updater and no key of its own: what vouches for the release is the
//! hash and the size the client read off its own verified release. The update fetches the
//! artifact for this host's processor from the folder the request names, over HTTPS alone,
//! checks it weighs what the request says and hashes to its SHA-256, unpacks it beside the
//! versions (`install`), and has the new version's own `koyo install` put it in place. Then it
//! restarts the daemons whose jobs are registered, the gateway last, as it forwards to the
//! others: on Linux every one runs from `current`, so each runs the new version once restarted.
//!
//! A restart of the terminal daemon ends every terminal, and one of the agent host ends the
//! chats at work. So an update holds while either runs and names them ([`hold`]), unless the
//! request says to go ahead. An update is a value: [`Update::update`] tells each [`Step`] as it
//! goes and ends with an [`Outcome`]; `koyo update` says the same on the terminal (`command`).
//! Carried out in the gateway's own process, as when a member asks ([`Update::in_gateway`],
//! [`LinuxUpdater`]), an update can't wait for the gateway's restart, which ends that process:
//! it restarts the other three and hands back the gateway's own job ([`OwnJob`]), to restart
//! once the device that asked heard the outcome ([`InGateway`]). [`restart_from_gateway`] does
//! that alone, for a Mac's updater once the app's installer ran.

mod command;
mod request;
mod restart;
#[cfg(test)]
mod tests;

pub use command::{FAILED, HELD, Halt, UPDATE, UPDATED, USAGE, main, parse};
pub use request::{Request, artifact};
pub use restart::{restart, restart_from_gateway};

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use koyo_agent::client::{self, ClientError};
use koyo_agent::methods::ClientKind;
use koyo_agent::model::ThreadSummary;
use koyo_daemon::DaemonDir;
use koyo_daemon::service::{Manager, OwnJob, System};
use koyo_gateway_control::update::{Outcome, Step, Terminal};
use sha2::{Digest as _, Sha256};

use crate::Report;
use crate::blocking::Blocking;
use crate::daemons::All;
use crate::fetch::{Counting, Curl, Fetch};
use crate::install::{INSTALL, Root};
use crate::remote::Remote;
#[cfg(target_os = "linux")]
use crate::{Updater, blocking};
#[cfg(target_os = "linux")]
use koyo_gateway_control::update::Request as Asked;

/// The artifact's file in the folder it's unpacked into, until it is.
const DOWNLOAD: &str = "download.tar.gz";

/// How an update carried out in the gateway's own process ended: its outcome, and, once
/// updated, the gateway's own job, which restarts after the device that asked heard it.
#[derive(Debug, PartialEq, Eq)]
pub struct InGateway {
    pub outcome: Outcome,
    pub then: Option<OwnJob>,
}

impl From<Outcome> for InGateway {
    /// An update that ended with nothing of the gateway's to restart.
    fn from(outcome: Outcome) -> InGateway {
        InGateway {
            outcome,
            then: None,
        }
    }
}

impl InGateway {
    /// Tells `report` how the update ended, in the request's own frames, then, once it's
    /// updated, restarts the gateway's own job: this process's last act, so the member that
    /// asked hears the truth first, and then sees this host go and come back.
    pub fn tell(self, report: Report, _: Blocking<'_>) {
        report.end(self.outcome);
        let Some(own) = self.then else {
            return;
        };
        if let Err(error) = System::of_this_user().and_then(|manager| own.restart(&manager)) {
            log::error!("the gateway's job didn't restart into the update: {error}");
        }
    }
}

/// Has `act` work this install's update, as Koyo's `release`: its folder, its data folder's
/// daemons, this user's service manager and the system's curl. An error is why they can't be
/// found, a sentence.
pub fn of_this_install<T>(
    release: &str,
    may: Blocking<'_>,
    act: impl FnOnce(&Update<'_, System>) -> T,
) -> Result<T, String> {
    let executable = std::env::current_exe()
        .map_err(|error| format!("Koyo can't tell where its own program is: {error}."))?;
    let (root, _) = Root::of(&executable).ok_or_else(|| {
        format!(
            "This Koyo, at {}, isn't a version of an install, so it can't update itself.",
            executable.display()
        )
    })?;
    let (daemons, manager) = All::of_this_user(may)?;
    Ok(act(&Update::new(&root, &daemons, &manager, &Curl, release)))
}

/// A Linux install's updater, in its gateway's process when a member of its pool asks: the
/// install this program is, run as Koyo's `release`, updated with the artifact the member's
/// request names for this processor. A Mac host's is the app's, which hands its own in.
#[cfg(target_os = "linux")]
pub struct LinuxUpdater {
    release: &'static str,
}

#[cfg(target_os = "linux")]
impl LinuxUpdater {
    pub fn new(release: &'static str) -> LinuxUpdater {
        LinuxUpdater { release }
    }
}

#[cfg(target_os = "linux")]
impl Updater for LinuxUpdater {
    fn start(&self, asked: Asked, mut report: Report) {
        let release = self.release;
        let started = blocking::thread("koyo-update", move |may| {
            let ended = linux(release, &asked, &mut |taken| report.step(taken), may);
            ended.tell(report, may);
        });
        if let Err(error) = started {
            log::error!("the update didn't start: {error}");
        }
    }
}

/// The update of this install, Koyo `release` built from [`crate::COMMIT`], that a member
/// `asked` for, with the artifact it names for this processor, carried out in the gateway's own
/// process, telling `told` each step. The build that runs needs none.
#[cfg(target_os = "linux")]
fn linux(release: &str, asked: &Asked, told: &mut dyn FnMut(Step), may: Blocking<'_>) -> InGateway {
    let version = asked.build.release.as_str();
    if version == release && asked.build.commit.as_str() == crate::COMMIT {
        return Outcome::Current.into();
    }
    let target = format!("{}-unknown-linux-gnu", std::env::consts::ARCH);
    let Some(artifact) = asked.artifact(&target) else {
        return Outcome::Failed(format!(
            "The device that asked has no Koyo {version} for {target} to send."
        ))
        .into();
    };
    let request = Request::new(
        (version, asked.build.commit.as_str()),
        &artifact.address,
        &artifact.sha256,
        artifact.bytes,
        asked.end_terminals,
    );
    let request = match request {
        Ok(request) => request,
        Err(why) => return Outcome::Failed(why).into(),
    };
    let ended = of_this_install(release, may, |update| {
        update.in_gateway(&request, told, may)
    });
    ended.unwrap_or_else(|why| Outcome::Failed(why).into())
}

/// An update of the install in `root`, whose data folder's daemons are `daemons`, kept by
/// `manager`, fetching through `fetch`, run by Koyo's `release`.
pub struct Update<'a, M> {
    root: &'a Root,
    daemons: &'a All,
    manager: &'a M,
    fetch: &'a dyn Fetch,
    release: &'a str,
}

impl<'a, M: Manager> Update<'a, M> {
    pub fn new(
        root: &'a Root,
        daemons: &'a All,
        manager: &'a M,
        fetch: &'a dyn Fetch,
        release: &'a str,
    ) -> Update<'a, M> {
        Update {
            root,
            daemons,
            manager,
            fetch,
            release,
        }
    }

    /// Updates as `request` asks, from a process none of the daemons is, as `koyo update` is,
    /// telling `step` how it goes: each daemon restarted is waited for, the gateway too.
    pub fn update(
        &self,
        request: &Request,
        step: &mut dyn FnMut(Step),
        may: Blocking<'_>,
    ) -> Outcome {
        if let Err(ended) = self.put(request, step, may) {
            return ended;
        }
        match restart(self.daemons, self.manager, step, may) {
            Ok(()) => Outcome::Updated,
            Err(why) => Outcome::Failed(why),
        }
    }

    /// Updates as `request` asks from inside the gateway's own process, telling `step` how it
    /// goes: the other daemons restarted are waited for, and the gateway's own job, when it's
    /// updated, is handed back with the outcome ([`restart_from_gateway`]).
    pub fn in_gateway(
        &self,
        request: &Request,
        step: &mut dyn FnMut(Step),
        may: Blocking<'_>,
    ) -> InGateway {
        if let Err(outcome) = self.put(request, step, may) {
            return outcome.into();
        }
        match restart_from_gateway(self.daemons, self.manager, step, may) {
            Ok(then) => InGateway {
                outcome: Outcome::Updated,
                then,
            },
            Err(why) => Outcome::Failed(why).into(),
        }
    }

    /// Puts the version `request` asks in place, telling `step` how it goes, for its daemons to
    /// restart into; how the update ended when it ends before.
    fn put(
        &self,
        request: &Request,
        step: &mut dyn FnMut(Step),
        may: Blocking<'_>,
    ) -> Result<(), Outcome> {
        let version = request.version();
        let cant = |error: io::Error| {
            Outcome::Failed(format!("Koyo {version} couldn't be put in place: {error}."))
        };
        let build = request.folder();
        if self.root.running(may).map_err(cant)?.as_deref() == Some(build.as_str()) {
            return Err(Outcome::Current);
        }
        let end_terminals = request.end_terminals();
        let holds = || hold(self.daemons, self.manager, self.release, end_terminals, may);
        holds()?;
        self.root.remove_partials(may).map_err(cant)?;
        let folder = if self.root.version(&build).is_dir() {
            self.root.version(&build)
        } else {
            let fetched = self.fetch_into(request, step, may);
            if fetched.is_err() {
                let _ = self.root.remove_partials(may);
            }
            fetched.map_err(Outcome::Failed)?
        };
        if let Err(held) = holds() {
            let _ = self.root.remove_partials(may);
            return Err(held);
        }
        step(Step::Installing);
        put_in_place(&folder, version, may).map_err(Outcome::Failed)?;
        step(Step::Installed);
        Ok(())
    }

    /// Fetches this host's artifact of what `request` asks into the folder its version is
    /// unpacked into, checks it, and unpacks it there. The folder.
    fn fetch_into(
        &self,
        request: &Request,
        step: &mut dyn FnMut(Step),
        may: Blocking<'_>,
    ) -> Result<PathBuf, String> {
        let partial = self.root.partial(&request.folder());
        let kept = |error: io::Error| format!("The download couldn't be kept: {error}.");
        fs::create_dir_all(&partial).map_err(kept)?;
        let download = partial.join(DOWNLOAD);
        let mut into = File::create(&download).map_err(kept)?;
        let name = artifact(request.version(), std::env::consts::ARCH);
        let address = format!("{}/{name}", request.address());
        let of = request.bytes();
        step(Step::Downloading { received: 0, of });
        let mut came = |received| {
            step(Step::Downloading { received, of });
            Ok(())
        };
        let mut counting = Counting::new(&mut into, of, &mut came);
        (self.fetch.stream(&address, of, &mut counting, may))
            .map_err(|why| format!("Can't reach the release: {why}."))?;
        step(Step::Checking);
        let mut hash = Sha256::new();
        let received = File::open(&download)
            .and_then(|mut file| io::copy(&mut file, &mut hash))
            .map_err(kept)?;
        if received != of {
            return Err(format!(
                "The download isn't Koyo's: it weighs {received} bytes, and the release's {of}."
            ));
        }
        if format!("{:x}", hash.finalize()) != request.sha256() {
            return Err("The download isn't Koyo's: its SHA-256 isn't the release's.".to_owned());
        }
        step(Step::Unpacking);
        unpack(&download, &partial, may)?;
        fs::remove_file(&download).map_err(kept)?;
        Ok(partial)
    }
}

/// Nothing, when restarting the daemons of `daemons`, kept by `manager`, ends no terminal and no
/// chat at work, or `end_terminals` lets it; else the update held for what it would end, asked as
/// Koyo's `release`: the terminals whose process runs, and the chats at work or waiting for their
/// person, as a quit asks of them. A Linux host's update and a Mac host's alike.
pub fn hold<M: Manager>(
    daemons: &All,
    manager: &M,
    release: &str,
    end_terminals: bool,
    may: Blocking<'_>,
) -> Result<(), Outcome> {
    if end_terminals {
        return Ok(());
    }
    let running =
        (Remote::new(daemons, manager, release).running_terminals(may)).map_err(Outcome::Failed)?;
    let chats = chats_at_work(daemons.agent_host().dir(), release, may).map_err(Outcome::Failed)?;
    if running.is_empty() && chats.is_empty() {
        return Ok(());
    }
    let terminals = (running.into_iter())
        .map(|running| Terminal {
            title: running.title,
            folder: running.cwd.display().to_string(),
        })
        .collect();
    Err(Outcome::Held { terminals, chats })
}

/// Unpacks the artifact `download` into `folder`.
fn unpack(download: &Path, folder: &Path, _: Blocking<'_>) -> Result<(), String> {
    let ran = Command::new("tar")
        .args(["-x", "-z", "--no-same-owner", "-f"])
        .arg(download)
        .arg("-C")
        .arg(folder)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Koyo couldn't run tar to unpack the download: {error}."))?;
    if ran.status.success() {
        Ok(())
    } else {
        Err(format!(
            "The download didn't unpack: {}",
            String::from_utf8_lossy(&ran.stderr).trim()
        ))
    }
}

/// Has the program `koyo` in `folder`, of `version`, put its version in place. Why it didn't,
/// as it says.
fn put_in_place(folder: &Path, version: &str, _: Blocking<'_>) -> Result<(), String> {
    let ran = Command::new(folder.join("koyo"))
        .arg(INSTALL)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("Koyo {version} doesn't run here: {error}."))?;
    if ran.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&ran.stderr);
    Err(match said.trim() {
        "" => format!("Koyo {version} doesn't run here."),
        said => said.to_owned(),
    })
}

/// The titles of the chats at work, or waiting for their person, in the agent host in `dir`,
/// if one runs there: those a restart of it ends.
fn chats_at_work(dir: &DaemonDir, release: &str, _: Blocking<'_>) -> Result<Vec<String>, String> {
    let unread = |error: ClientError| format!("Koyo can't tell which chats are at work here: {error}.");
    let threads = match client::connect_if_running(dir, ClientKind::Cli, release).map_err(unread)? {
        Some(host) => host.follow_threads(|_| false).map_err(unread)?.0.summaries,
        None => Vec::new(),
    };
    Ok((threads.into_iter())
        .filter(ThreadSummary::at_work)
        .map(|thread| thread.title)
        .collect())
}
