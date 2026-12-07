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
//! host to join meanwhile is the one added; then its agents are asked whether they're signed in,
//! and the host whether its daemons wait for a login after a restart. Nothing here draws.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

use koyo_agent::protocol::methods::{ProviderState, ProviderStatus};
use koyo_gateway_control::{DeviceId, JoinCode};
use koyo_host::enrol::{self, Facts};
use koyo_term_control::{Naming, OpenRequest, Place, Program};

use crate::providers;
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

/// What an enrolment's terminal is for, which names it in its daemon. The name is the
/// daemon's own kind of name, never the destination's or an agent's: a host called
/// `build.box` or an agent called "Claude Code" isn't one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Running {
    /// The enrolment command, over SSH, on this Mac.
    AddHost,
    /// An agent's sign-in, on the host.
    SignIn,
}

impl Running {
    fn name(self) -> &'static str {
        match self {
            Running::AddHost => "add-host",
            Running::SignIn => "sign-in",
        }
    }
}

/// What opens an enrolment's terminal, running `program` in `cwd` on its host: of no
/// worktree, whichever checkout `cwd` is in, so no tab adopts it, and labelled as the
/// enrolment's.
pub fn terminal(running: Running, program: Program, cwd: PathBuf) -> OpenRequest {
    let place = Place::NoWorktree { cwd };
    let mut request = OpenRequest::new(place, Naming::After(running.name().to_owned()), program);
    request.labels = BTreeSet::from([LABEL.to_owned()]);
    request
}

/// The host `destination` names, as the enrolment calls it until it joins and says its own
/// name: `buildbox` of `felipe@buildbox`.
pub fn host_of(destination: &str) -> &str {
    destination.rsplit_once('@').map_or(destination, |(_, host)| host)
}

/// An agent the host has that isn't signed in, and what signs it in there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignIn {
    pub agent: String,
    pub command: String,
}

/// Where an enrolment stands (`docs/remote.md` 10.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The destination is asked for.
    Ask,
    /// The command was started, or copied, and no host has joined since: `host` is how the
    /// destination names it. `running` while its terminal's program is.
    Waiting { host: String, running: bool },
    /// The host `device`, called `name`, joined, and is asked about its agents.
    Joined { device: DeviceId, name: String },
    /// These of its agents aren't signed in.
    Agents {
        device: DeviceId,
        name: String,
        sign_ins: Vec<SignIn>,
        waits_for_login: bool,
    },
    /// It's ready.
    Ready { name: String, waits_for_login: bool },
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

    /// The host that joined says how its agents stand, `statuses`, and whether its daemons wait
    /// for a login after a restart.
    pub fn heard(&mut self, statuses: &[ProviderStatus], waits_for_login: bool) {
        let (device, name) = match self {
            Stage::Joined { device, name } | Stage::Agents { device, name, .. } => {
                (*device, name.clone())
            }
            _ => return,
        };
        let sign_ins: Vec<SignIn> = (statuses.iter())
            .filter(|status| status.state == ProviderState::SignedOut)
            .filter_map(|status| {
                let agent = if status.name.is_empty() {
                    providers::display_name(&status.provider).to_owned()
                } else {
                    status.name.clone()
                };
                let command = status.sign_in_command.clone()?;
                Some(SignIn { agent, command })
            })
            .collect();
        *self = if sign_ins.is_empty() {
            Stage::Ready {
                name,
                waits_for_login,
            }
        } else {
            Stage::Agents {
                device,
                name,
                sign_ins,
                waits_for_login,
            }
        };
    }

    /// What the stage says, a line each (`docs/remote.md` 10.2): what's waited for, which agents
    /// aren't signed in, that it's ready, and, for a Mac with nobody at its screen, that it's
    /// offline after a restart until someone logs in to it over SSH.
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
                sign_ins,
                waits_for_login,
                ..
            } => (sign_ins.iter())
                .map(|sign_in| format!("{} isn't signed in on {name}.", sign_in.agent))
                .chain(waits(name, *waits_for_login))
                .collect(),
            Stage::Ready {
                name,
                waits_for_login,
            } => std::iter::once(format!("{name} is ready."))
                .chain(waits(name, *waits_for_login))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests;
