//! Adding a server over SSH (`docs/remote.md` 8, 10.2; `docs/cloud.md` 6.6), as Settings → Remote
//! access does it: what this Koyo can add, the command that enrols a host, and where an
//! enrolment stands. The command is the enrolment script with this release's facts, the name the
//! person gave the server and a code of this Mac's made for it (`koyo_host::enrol`), run as
//! `ssh -t -- <destination> <command>` by the system's `ssh` in a terminal of this Mac's daemon of
//! no worktree, so SSH's questions and the script's are the person's to answer there; Koyo
//! passes no option of its own. The same command without SSH is Copy Command's.
//!
//! An enrolment waits from the command on until a host joins the pool, which the gateway's feed
//! says: the script says the rest in the terminal, and Koyo reads nothing from it. The first
//! host to join meanwhile is the one added; then the host is asked whether its daemons wait for
//! a login after a restart, and Cloud on it is shown as the app follows it: being prepared and at
//! what, ready, or why not, in the wire's words (`koyo_workspace_control::words`). It's done once
//! Cloud is ready there. How Koyo's copy of each harness stands on the host isn't the
//! enrolment's to say: a chat on the host says it (`docs/hosts.md` 5.2). Nothing here draws.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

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

/// The command the host the person named `host` runs to enrol in this Mac's pool: the enrolment
/// script of Koyo `release`, calling the host `host`, with what `for_hosts` gives a host and the
/// code `join`, made for this enrolment. Why there's none, a sentence.
pub fn command(
    release: &str,
    host: &str,
    for_hosts: &ForHosts,
    join: JoinCode,
) -> Result<String, String> {
    let facts = Facts {
        host: host.to_owned(),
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
    /// The host answered: whether its daemons wait for a login after a restart. `looked` once
    /// Cloud there was looked at since ([`Stage::prepares_again`]). It's done once Cloud is ready
    /// there too ([`Stage::done`]).
    Heard {
        device: DeviceId,
        name: String,
        waits_for_login: bool,
        looked: bool,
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

    /// The host that joined says whether its daemons wait for a login after a restart.
    pub fn heard(&mut self, waits_for_login: bool) {
        if let Stage::Joined { device, name } = self {
            *self = Stage::Heard {
                device: *device,
                name: name.clone(),
                waits_for_login,
                looked: false,
            };
        }
    }

    /// The host that joined, once one has.
    pub fn host(&self) -> Option<DeviceId> {
        match self {
            Stage::Joined { device, .. } | Stage::Heard { device, .. } => Some(*device),
            Stage::Ask | Stage::Waiting { .. } => None,
        }
    }

    /// Whether the host that answered is to prepare for Cloud again from its start, as Try Again
    /// has it, Cloud there being `cloud` once it's heard: the first time Cloud is looked at since
    /// the host answered, where it isn't ready and isn't being prepared. What the script just did
    /// may have made it ready, as Incus restarted, and the workspace service of an earlier Add
    /// Server, running all along, prepared it before (`docs/cloud.md` 6.6). Looked at once.
    pub fn prepares_again(&mut self, cloud: Option<&Readiness>) -> bool {
        let (Stage::Heard { looked, .. }, Some(cloud)) = (self, cloud) else {
            return false;
        };
        let first = !*looked;
        *looked = true;
        first && tries_again(cloud)
    }

    /// Whether the enrolment is done: the host that joined answered, and it's ready for Cloud, as
    /// `cloud` says of it.
    pub fn done(&self, cloud: Option<&Readiness>) -> bool {
        matches!(self, Stage::Heard { .. }) && cloud == Some(&Readiness::Ready)
    }

    /// What the stage says, a line each (`docs/remote.md` 10.2, `docs/cloud.md` 6.6), Cloud on
    /// the host that joined being `cloud` once it's heard: what's waited for, and how Cloud
    /// stands there; once it's done, that it's ready for Cloud first. For a Mac with nobody at
    /// its screen, that it's offline after a restart until someone logs in to it over SSH.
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
            Stage::Heard {
                name,
                waits_for_login,
                ..
            } => {
                let waits = waits(name, *waits_for_login);
                if self.done(cloud) {
                    of_cloud(name, cloud).into_iter().chain(waits).collect()
                } else {
                    waits.into_iter().chain(of_cloud(name, cloud)).collect()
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
