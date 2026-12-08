//! Adding a server over SSH (`docs/remote.md` 8, 10.2; `docs/cloud.md` 6.6), as Settings → Remote
//! access does it: what this Koyo can add, the command that enrols a host, and where an
//! enrolment stands. The command is the enrolment script with this release's facts and a code
//! of this Mac's made for it (`koyo_host::enrol`), run as `ssh -t -- <destination> <command>` by
//! the system's `ssh` in a terminal of this Mac's daemon of no worktree, so SSH's questions and
//! the script's are the person's to answer there; Koyo passes no option of its own. The same
//! command without SSH is Copy Command's.
//!
//! An enrolment waits from the command on until a host joins the pool, which the gateway's feed
//! says: the script says the rest in the terminal, and Koyo reads nothing from it. The first
//! host to join meanwhile is the one added; then the host is asked whether its daemons wait for
//! a login after a restart, and each harness this Mac has, the host's main machine, is shown as
//! Koyo's copy of it stands there ([`agents`]): never put on a host, as the harness says
//! (`koyo_daemon::harnesses::NotOnHosts`); else as the pool's records of the harnesses say,
//! installed at this Mac's version, being installed, or why it can't be, which the host's gateway
//! records as it installs them (`koyo_daemon::harnesses::record`); and Cloud on it, as the app
//! follows it: being prepared and at what, ready, or why not, in the wire's words
//! (`koyo_workspace_control::words`). It's done once Cloud is ready there and no harness is under
//! way. No agent is signed in here: Claude Code runs on the account's token for hosts, which
//! reaches the host by itself (`docs/hosts.md` 5.2). Nothing here draws.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Duration;

use koyo_daemon::harnesses::record::{self, Bringing, Had};
use koyo_daemon::harnesses::{Harness, NotOnHosts};
use koyo_gateway_control::{DeviceId, JoinCode};
use koyo_host::enrol::{self, Facts};
use koyo_term_control::{Naming, OpenRequest, Place, Program};
use koyo_workspace_control::{Readiness, Step, Unready};

use crate::updates::ForHosts;

/// How long the code an enrolment carries works: as long as the person may take with SSH's
/// questions and the script's, and the host to fetch Koyo, a Mac's image on a slow line among
/// it. Nothing revokes it; it's spent as the host joins.
pub const CODE_LIFETIME: Duration = Duration::from_hours(1);

/// The system's `ssh`, with the person's config, agents, jump hosts and keys.
const SSH: &str = "/usr/bin/ssh";

/// What the daemon labels an enrolment's terminals with.
pub const LABEL: &str = "koyo-enrolment";

/// What adding a server over SSH can add, as this Koyo's build says: a Linux server, never a
/// Mac, where the enrolment stops (`docs/cloud.md` C2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Adds {
    /// Not read yet.
    Reading,
    /// A Linux server.
    Servers,
    /// None: the build carries no Koyo for Linux.
    None,
}

impl Adds {
    /// What `for_hosts`, this Koyo's word on what it gives a host, lets it add.
    pub fn of(for_hosts: &ForHosts) -> Adds {
        if for_hosts.linux.is_some() {
            Adds::Servers
        } else {
            Adds::None
        }
    }

    /// What Settings says of it (`docs/cloud.md` 6.5).
    pub fn said(&self) -> &'static str {
        match self {
            Adds::Reading => "Checking…",
            Adds::Servers => "A Linux server for Koyo's cloud.",
            Adds::None => "This build carries no Koyo for Linux, so it can't add a server.",
        }
    }

    /// Whether there is a server it can add.
    pub fn adds_any(&self) -> bool {
        matches!(self, Adds::Servers)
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

/// A harness this Mac has, as Koyo's copy of it stands on the host added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub harness: Harness,
    /// This Mac's version of it, which the host brings its copy to.
    pub version: String,
    pub stands: Stands,
}

/// Where Koyo's copy of a harness stands on the host added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// It's installed there at this Mac's version.
    Installed,
    /// Its installer runs there.
    Installing,
    /// The host hasn't said yet.
    Checking,
    /// Koyo never puts it on a host, for this reason.
    NotOnHosts(NotOnHosts),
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
            Stands::Installed => format!("{harness} {version} is installed on {host}."),
            Stands::Installing => format!("Installing {harness} {version} on {host}…"),
            Stands::Checking => format!("Checking {harness} on {host}…"),
            Stands::NotOnHosts(NotOnHosts::NoVersion) => format!(
                "{harness} isn't installed on {host}: its installer can't install {version}, only \
                 the latest."
            ),
            Stands::NotOnHosts(NotOnHosts::UpdatesItself) => format!(
                "{harness} isn't installed on {host}: Koyo can't keep it from updating itself."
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

/// Each harness this Mac, `this_mac`, records it has at a version, of the pool's records of the
/// harnesses, `harnesses` by name, as Koyo's copy of it stands on `host`: never put there, for
/// the harness's reason; else as the host's own record of it says for that version, else yet to be
/// said.
pub fn agents(harnesses: &BTreeMap<String, Had>, this_mac: DeviceId, host: DeviceId) -> Vec<Agent> {
    (Harness::ALL.into_iter())
        .filter_map(|harness| {
            let version = harnesses.get(&record::name(&this_mac, harness))?.version()?;
            let there = harnesses.get(&record::name(&host, harness));
            let bringing = there.and_then(|had| had.bringing.as_ref());
            let stands = match (harness.copy(), bringing) {
                (Err(why), _) => Stands::NotOnHosts(why),
                (Ok(_), Some(bringing)) if bringing.to() == version => bringing_stands(bringing),
                (Ok(_), _) if there.and_then(Had::version) == Some(version) => Stands::Installed,
                (Ok(_), _) => Stands::Checking,
            };
            Some(Agent {
                harness,
                version: version.to_owned(),
                stands,
            })
        })
        .collect()
}

/// Where a copy stands on a host that's `bringing` it to a version.
fn bringing_stands(bringing: &Bringing) -> Stands {
    match bringing {
        Bringing::Installing { .. } => Stands::Installing,
        Bringing::Needs { program, .. } => Stands::Needs(program.clone()),
        Bringing::Failed { error, .. } => Stands::Failed(error.clone()),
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
    /// This Mac's harnesses, `agents`, are being brought to it.
    Agents {
        device: DeviceId,
        name: String,
        agents: Vec<Agent>,
        waits_for_login: bool,
    },
    /// No harness is under way there: Koyo's copy of each harness this Mac has is installed
    /// there, or it's said why not. It's done once Cloud is ready there too ([`Stage::done`]).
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

    /// The host that joined, which this Mac's harnesses stand on as `agents` say, says whether
    /// its daemons wait for a login after a restart.
    pub fn heard(&mut self, waits_for_login: bool, agents: Vec<Agent>) {
        if let Stage::Joined { device, name } = self {
            *self = Stage::settled(*device, name.clone(), agents, waits_for_login);
        }
    }

    /// This Mac's harnesses stand on the host that joined as `agents` say now: once none is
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

    /// The host that joined, with this Mac's harnesses as `agents` say: ready once none is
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

    /// Whether the enrolment is done: no harness is under way on the host that joined, and
    /// it's ready for Cloud, as `cloud` says of it.
    pub fn done(&self, cloud: Option<&Readiness>) -> bool {
        matches!(self, Stage::Ready { .. }) && cloud == Some(&Readiness::Ready)
    }

    /// What the stage says, a line each (`docs/remote.md` 10.2, `docs/cloud.md` 6.6), Cloud on
    /// the host that joined being `cloud` once it's heard: what's waited for, how each harness
    /// this Mac has stands on the host, and how Cloud stands there; once it's done, that it's
    /// ready for Cloud, with why any harness isn't installed. For a Mac with nobody at its
    /// screen, that it's offline after a restart until someone logs in to it over SSH.
    pub fn said(&self, cloud: Option<&Readiness>) -> Vec<String> {
        let waits = |name: &str, waits: bool| {
            waits.then(|| {
                format!("After a restart, {name} stays offline until you log in to it over SSH.")
            })
        };
        match self {
            Stage::Ask | Stage::Waiting { running: false, .. } => Vec::new(),
            Stage::Waiting { host, running: true } => vec![format!("Waiting for {host} to join…")],
            Stage::Joined { name, .. } => std::iter::once(format!("{name} joined your devices."))
                .chain(of_cloud(name, cloud))
                .collect(),
            Stage::Agents {
                name,
                agents,
                waits_for_login,
                ..
            } => (agents.iter())
                .map(|agent| agent.said(name))
                .chain(waits(name, *waits_for_login))
                .chain(of_cloud(name, cloud))
                .collect(),
            Stage::Ready {
                name,
                agents,
                waits_for_login,
                ..
            } => {
                let left = (agents.iter())
                    .filter(|agent| agent.stands != Stands::Installed)
                    .map(|agent| agent.said(name))
                    .chain(waits(name, *waits_for_login));
                if self.done(cloud) {
                    of_cloud(name, cloud).into_iter().chain(left).collect()
                } else {
                    left.chain(of_cloud(name, cloud)).collect()
                }
            }
        }
    }
}

/// What the sheet says of Cloud on the host `name`, as `cloud` says once it's heard: that it's
/// being prepared, with the step it's at; that it's ready; or why it isn't.
fn of_cloud(name: &str, cloud: Option<&Readiness>) -> Vec<String> {
    let Some(cloud) = cloud else {
        return Vec::new();
    };
    let step = match cloud {
        Readiness::Preparing { step } => step.as_ref().map(Step::sentence),
        Readiness::Ready | Readiness::NotReady { .. } => None,
    };
    std::iter::once(cloud.sentence(name)).chain(step).collect()
}

/// The lines for the host's nftables that let its containers through, while Cloud there wants
/// them (`docs/cloud.md` 6.6).
pub fn rules(cloud: &Readiness) -> Option<[String; 2]> {
    match cloud {
        Readiness::NotReady { reason } => reason.nftables(),
        Readiness::Ready | Readiness::Preparing { .. } => None,
    }
}

/// Whether Try Again is offered: Cloud isn't ready on the host, a Linux server, where preparing
/// it again from its start may make it so.
pub fn tries_again(cloud: &Readiness) -> bool {
    matches!(cloud, Readiness::NotReady { reason } if *reason != Unready::NotLinux)
}

#[cfg(test)]
mod tests;
