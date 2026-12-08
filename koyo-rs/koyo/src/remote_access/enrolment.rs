//! Adding a host over SSH (`docs/remote.md` 8, 10.2), as Settings → Remote access does it: what
//! this Koyo can add, the command that enrols a host, and where an enrolment stands. The command
//! is the enrolment script with this release's facts and a code of this Mac's made for it
//! (`koyo_host::enrol`), run as `ssh -t -- <destination> <command>` by the system's `ssh` in a
//! terminal of this Mac's daemon of no worktree, so SSH's questions and the script's are the
//! person's to answer there; Koyo passes no option of its own. The same command
//! without SSH is Copy Command's.
//!
//! An enrolment waits from the command on until a host joins the pool, which the gateway's feed
//! says: the script says the rest in the terminal, and Koyo reads nothing from it. The first
//! host to join meanwhile is the one added; then the host is asked whether its daemons wait for
//! a login after a restart, and each harness the pool uses is shown as it stands there, as the
//! pool's records of the harnesses say ([`agents`]): installed, being installed at the pool's
//! version, or why it can't be, which the host's gateway records as it installs them
//! (`koyo_daemon::harnesses::record`). No agent is signed in here: Claude Code runs on the
//! account's token for hosts, which reaches the host by itself (`docs/hosts.md` 5.2). Nothing
//! here draws.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use koyo_daemon::harnesses::record::{self, Bringing, Had};
use koyo_daemon::harnesses::{Harness, compare, newest};
use koyo_gateway_control::{DeviceId, JoinCode};
use koyo_host::enrol::{self, Facts};
use koyo_term_control::{Naming, OpenRequest, Place, Program};

use crate::updates::{ForHosts, Unreleased};

/// How long the code an enrolment carries works: as long as the person may take with SSH's
/// questions and the script's, and the host to fetch Koyo, a Mac's image on a slow line among
/// it. Nothing revokes it; it's spent as the host joins.
pub const CODE_LIFETIME: Duration = Duration::from_hours(1);

/// The system's `ssh`, with the person's config, agents, jump hosts and keys.
const SSH: &str = "/usr/bin/ssh";

/// What the daemon labels an enrolment's terminals with.
pub const LABEL: &str = "koyo-enrolment";

/// What adding a host over SSH can add, as this Koyo's build says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Adds {
    /// Not read yet.
    Reading,
    /// A Mac or a Linux computer.
    Any,
    /// A Mac alone: the build carries no Linux artifacts.
    Macs,
    /// A Linux computer alone: the build wasn't released, and why.
    Linux(Unreleased),
    /// None: the build wasn't released, and why, and carries no Linux artifacts.
    None(Unreleased),
}

impl Adds {
    /// What `for_hosts`, this Koyo's word on what it gives a host, lets it add.
    pub fn of(for_hosts: &ForHosts) -> Adds {
        match (&for_hosts.mac, &for_hosts.linux) {
            (Ok(_), Some(_)) => Adds::Any,
            (Ok(_), None) => Adds::Macs,
            (Err(why), Some(_)) => Adds::Linux(why.clone()),
            (Err(why), None) => Adds::None(why.clone()),
        }
    }

    /// What Settings says of it.
    pub fn said(&self) -> String {
        match self {
            Adds::Reading => "Checking…".to_owned(),
            Adds::Any => "Installs Koyo on a Mac or a Linux computer you reach over SSH, and adds \
                          it to your devices."
                .to_owned(),
            Adds::Macs => "Installs Koyo on a Mac you reach over SSH, and adds it to your \
                           devices. This build carries no Koyo for Linux, so it can't add a \
                           Linux computer."
                .to_owned(),
            Adds::Linux(why) => format!(
                "Installs Koyo on a Linux computer you reach over SSH, and adds it to your \
                 devices. This build can't add a Mac: {}",
                why.why()
            ),
            Adds::None(why) => format!("This build can't add hosts: {}", why.why()),
        }
    }

    /// Whether there is a host it can add.
    pub fn adds_any(&self) -> bool {
        matches!(self, Adds::Any | Adds::Macs | Adds::Linux(_))
    }
}

/// The command a host runs to enrol in this Mac's pool: the enrolment script of Koyo `release`
/// with what `for_hosts` gives a host and the code `join`, made for this enrolment. Why there's
/// none, a sentence.
pub fn command(release: &str, for_hosts: &ForHosts, join: JoinCode) -> Result<String, String> {
    let facts = Facts {
        version: release.to_owned(),
        linux: for_hosts.linux.clone(),
        mac: for_hosts.mac.clone().ok(),
        join,
    };
    let script = enrol::script(&facts).map_err(|unfit| unfit.to_string())?;
    Ok(enrol::command(&script))
}

/// `destination` as typed, if it's one `ssh` takes: a word with no spaces.
pub fn destination(typed: &str) -> Option<&str> {
    let typed = typed.trim();
    (!typed.is_empty() && !typed.contains(char::is_whitespace)).then_some(typed)
}

/// What runs `command` on the host at `destination`: the system's `ssh`, given a terminal for the
/// script's questions, the destination after `--` so it's never taken for an option, and the
/// command. Nothing else: no option of Koyo's own, none that weakens a check.
pub fn over_ssh(destination: &str, command: String) -> Program {
    Program::Argv {
        program: SSH.to_owned(),
        args: vec![
            "-t".to_owned(),
            "--".to_owned(),
            destination.to_owned(),
            command,
        ],
    }
}

/// What the daemon names an enrolment's terminal after: its own kind of name, never the
/// destination's, as a host called `build.box` isn't one.
const TERMINAL_NAME: &str = "add-host";

/// What opens an enrolment's terminal, running `program` in `cwd` on this Mac: of no worktree,
/// whichever checkout `cwd` is in, so no tab adopts it, and labelled as the enrolment's.
pub fn terminal(program: Program, cwd: PathBuf) -> OpenRequest {
    let place = Place::NoWorktree { cwd };
    let mut request = OpenRequest::new(place, Naming::After(TERMINAL_NAME.to_owned()), program);
    request.labels = BTreeSet::from([LABEL.to_owned()]);
    request
}

/// The host `destination` names, as the enrolment calls it until it joins and says its own
/// name: `buildbox` of `felipe@buildbox`.
pub fn host_of(destination: &str) -> &str {
    destination.rsplit_once('@').map_or(destination, |(_, host)| host)
}

/// A harness the pool uses, as it stands on the host added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub harness: Harness,
    /// The version it's brought to: the pool's, or the one the host is bringing it to.
    pub version: String,
    pub stands: Stands,
}

/// Where a harness stands on the host added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// It's installed there at the pool's version or a later one, this one, `None` when it
    /// prints none.
    Installed(Option<String>),
    /// Its installer runs there.
    Installing,
    /// The host hasn't said yet.
    Checking,
    /// Its installer can't be given a version.
    NoVersion,
    /// Its installer needs this program, which the host hasn't.
    Needs(String),
    /// Its installer failed, saying this; the host tries again.
    Failed(String),
}

impl Agent {
    /// Whether the host is still at it: installing it, or yet to say.
    fn under_way(&self) -> bool {
        matches!(self.stands, Stands::Installing | Stands::Checking)
    }

    /// What the sheet says of it on `host`.
    fn said(&self, host: &str) -> String {
        let Agent {
            harness, version, ..
        } = self;
        match &self.stands {
            Stands::Installed(Some(installed)) => {
                format!("{harness} {installed} is installed on {host}.")
            }
            Stands::Installed(None) => format!("{harness} is installed on {host}."),
            Stands::Installing => format!("Installing {harness} {version} on {host}…"),
            Stands::Checking => format!("Checking {harness} on {host}…"),
            Stands::NoVersion => format!(
                "{harness} isn't installed on {host}: its installer can't install {version}, only \
                 the latest."
            ),
            Stands::Needs(program) => format!(
                "{harness} isn't installed on {host}: its installer needs {program}, which {host} \
                 doesn't have."
            ),
            Stands::Failed(error) => {
                format!("{harness} {version} didn't install on {host}: {error}. Koyo tries again.")
            }
        }
    }
}

/// Each harness the pool's records of the harnesses, `harnesses` by name, say the pool uses, as
/// it stands on `device`: its version the newest any device records, and where the device is
/// with it as its own record says.
pub fn agents(harnesses: &BTreeMap<String, Had>, device: DeviceId) -> Vec<Agent> {
    let device = device.to_string();
    (Harness::ALL.into_iter())
        .filter_map(|harness| {
            let versions = (harnesses.iter())
                .filter(|(name, _)| record::named(name).is_some_and(|(_, of)| of == harness))
                .filter_map(|(_, had)| had.version());
            let pool = newest(versions)?.to_owned();
            let had = harnesses.get(&record::name(&device, harness));
            Some(match had.and_then(|had| had.bringing.as_ref()) {
                Some(bringing) => Agent {
                    harness,
                    version: bringing.to().to_owned(),
                    stands: bringing_stands(bringing),
                },
                None => Agent {
                    harness,
                    stands: had.map_or(Stands::Checking, |had| installed(had, &pool)),
                    version: pool,
                },
            })
        })
        .collect()
}

/// Where a harness stands on a device that's `bringing` it to a version.
fn bringing_stands(bringing: &Bringing) -> Stands {
    match bringing {
        Bringing::Installing { .. } => Stands::Installing,
        Bringing::NoVersion { .. } => Stands::NoVersion,
        Bringing::Needs { program, .. } => Stands::Needs(program.clone()),
        Bringing::Failed { error, .. } => Stands::Failed(error.clone()),
    }
}

/// Where a harness stands on a device that `had` it, bringing it nowhere, against the pool's
/// version `pool`: installed, unless it's older, which the device is yet to bring up.
fn installed(had: &Had, pool: &str) -> Stands {
    let behind = had
        .version()
        .is_some_and(|version| compare(version, pool) == Some(Ordering::Less));
    if had.installed.is_none() || behind {
        Stands::Checking
    } else {
        Stands::Installed(had.version().map(str::to_owned))
    }
}

/// Where an enrolment stands (`docs/remote.md` 10.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The destination is asked for.
    Ask,
    /// The command was started, or copied, and no host has joined since: `host` is how the
    /// destination names it. `running` while its terminal's program is.
    Waiting { host: String, running: bool },
    /// The host `device`, called `name`, joined, and is asked about itself.
    Joined { device: DeviceId, name: String },
    /// The harnesses the pool uses, `agents`, are being brought to it.
    Agents {
        device: DeviceId,
        name: String,
        agents: Vec<Agent>,
        waits_for_login: bool,
    },
    /// It's ready: each harness the pool uses is installed there, or it's said why not.
    Ready {
        device: DeviceId,
        name: String,
        agents: Vec<Agent>,
        waits_for_login: bool,
    },
}

impl Stage {
    /// The command for the host `destination` names started, or was copied.
    pub fn started(destination: &str, running: bool) -> Stage {
        Stage::Waiting {
            host: host_of(destination).to_owned(),
            running,
        }
    }

    /// The enrolment's terminal's program ended.
    pub fn ended(&mut self) {
        if let Stage::Waiting { running, .. } = self {
            *running = false;
        }
    }

    /// The device `device`, called `name`, joined the pool: the host waited for, if it's a host,
    /// one with an address, and one is waited for.
    pub fn joined(&mut self, device: DeviceId, name: &str, is_host: bool) {
        if is_host && matches!(self, Stage::Waiting { .. }) {
            *self = Stage::Joined {
                device,
                name: name.to_owned(),
            };
        }
    }

    /// The host that joined, which the pool's harnesses stand on as `agents` say, says whether
    /// its daemons wait for a login after a restart.
    pub fn heard(&mut self, waits_for_login: bool, agents: Vec<Agent>) {
        if let Stage::Joined { device, name } = self {
            *self = Stage::settled(*device, name.clone(), agents, waits_for_login);
        }
    }

    /// The pool's harnesses stand on the host that joined as `agents` say now: once none is
    /// under way, it's ready, and stays so.
    pub fn agents(&mut self, agents: Vec<Agent>) {
        match self {
            Stage::Agents {
                device,
                name,
                waits_for_login,
                ..
            } => *self = Stage::settled(*device, name.clone(), agents, *waits_for_login),
            Stage::Ready { agents: shown, .. } => *shown = agents,
            Stage::Ask | Stage::Waiting { .. } | Stage::Joined { .. } => {}
        }
    }

    /// The host that joined, with the pool's harnesses as `agents` say: ready once none is
    /// under way.
    fn settled(device: DeviceId, name: String, agents: Vec<Agent>, waits_for_login: bool) -> Stage {
        if agents.iter().any(Agent::under_way) {
            Stage::Agents {
                device,
                name,
                agents,
                waits_for_login,
            }
        } else {
            Stage::Ready {
                device,
                name,
                agents,
                waits_for_login,
            }
        }
    }

    /// The host that joined, once one has.
    pub fn host(&self) -> Option<DeviceId> {
        match self {
            Stage::Joined { device, .. }
            | Stage::Agents { device, .. }
            | Stage::Ready { device, .. } => Some(*device),
            Stage::Ask | Stage::Waiting { .. } => None,
        }
    }

    /// What the stage says, a line each (`docs/remote.md` 10.2): what's waited for, how each
    /// harness the pool uses stands on the host, that it's ready with why any of them isn't
    /// installed, and, for a Mac with nobody at its screen, that it's offline after a restart
    /// until someone logs in to it over SSH.
    pub fn said(&self) -> Vec<String> {
        let waits = |name: &str, waits: bool| {
            waits.then(|| {
                format!("After a restart, {name} stays offline until you log in to it over SSH.")
            })
        };
        match self {
            Stage::Ask | Stage::Waiting { running: false, .. } => Vec::new(),
            Stage::Waiting { host, running: true } => vec![format!("Waiting for {host} to join…")],
            Stage::Joined { name, .. } => vec![format!("{name} joined your devices.")],
            Stage::Agents {
                name,
                agents,
                waits_for_login,
                ..
            } => (agents.iter())
                .map(|agent| agent.said(name))
                .chain(waits(name, *waits_for_login))
                .collect(),
            Stage::Ready {
                name,
                agents,
                waits_for_login,
                ..
            } => std::iter::once(format!("{name} is ready."))
                .chain(
                    (agents.iter())
                        .filter(|agent| !matches!(agent.stands, Stands::Installed(_)))
                        .map(|agent| agent.said(name)),
                )
                .chain(waits(name, *waits_for_login))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests;
