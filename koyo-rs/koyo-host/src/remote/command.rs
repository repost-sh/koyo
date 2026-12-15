//! What `koyo remote` says (`docs/remote.md` 10.4), each command doing as the app does
//! (`switch`, `gateway`) and saying what came of it: what it did on the standard output, why it
//! couldn't as the sentence for the standard error, and, when it switched remote access on and
//! Koyo here stops as this user logs out, that sentence ([`Done`]).

use std::io::Write;

use koyo_daemon::service::Manager;
use koyo_gateway_control::local::{JoinedPool, Listening, Member};

use super::gateway::{CODE_LIFETIME, CODE_NOTE, listed, named};
use super::switch::Refused;
use super::{Asked, END_TERMINALS, GATEWAY_OFF, NO_TAILSCALE, OFF, Remote, columns, qr, written};
use crate::blocking::Blocking;

/// What a command that may end terminals is doing, as a sentence names it.
const SWITCHING_ON: &str = "Switching remote access on";
const SWITCHING_OFF: &str = "Switching remote access off";
const REMOVING_THIS: &str = if cfg!(target_os = "macos") {
    "Removing this Mac"
} else {
    "Removing this computer"
};

/// How a command that did what it was asked left this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// As it was asked.
    Kept,
    /// Remote access is on, and Koyo stops here when this user logs out: only an administrator
    /// can let it run on (`docs/remote.md` 8.4). The sentence that says so and names the
    /// administrator's command, for the standard error.
    UntilLogout(String),
}

impl<M: Manager> Remote<'_, M> {
    /// Does what's `asked`, saying what it did on `out`, and how it left this host. An error is
    /// why it couldn't, a sentence for the standard error.
    pub fn run(
        &self,
        asked: Asked,
        out: &mut impl Write,
        may: Blocking<'_>,
    ) -> Result<Done, String> {
        match asked {
            Asked::On { end_terminals } => self.say_on(end_terminals, out, may),
            Asked::Off { end_terminals } => {
                (self.switch_off(end_terminals, may)).map_err(|why| refused(why, SWITCHING_OFF))?;
                let _ = writeln!(out, "{OFF}");
                Ok(Done::Kept)
            }
            Asked::Code => {
                let code = self.mint_code(CODE_LIFETIME, may)?;
                let modules = qr::modules(&code.join_code())
                    .map_err(|error| format!("Koyo couldn't draw the code: {error}."))?;
                let _ = writeln!(out, "{}", qr::drawn(&modules));
                let _ = writeln!(out, "{code}");
                let _ = writeln!(out, "{CODE_NOTE}");
                Ok(Done::Kept)
            }
            Asked::Join {
                code,
                end_terminals,
            } => {
                let done = if self.is_on(may)? {
                    Done::Kept
                } else {
                    self.say_on(end_terminals, out, may)?
                };
                let joined = self.join(code, true, may).map_err(|why| why.to_string())?;
                let _ = writeln!(out, "{}", joined_said(joined));
                Ok(done)
            }
            Asked::Devices => {
                let _ = write!(out, "{}", devices(self.devices(may)?));
                Ok(Done::Kept)
            }
            Asked::Remove {
                device,
                end_terminals,
            } => {
                self.say_removed(&device, end_terminals, out, may)?;
                Ok(Done::Kept)
            }
        }
    }

    /// Turns remote access on and says where the gateway listens; and how it left this host.
    fn say_on(
        &self,
        end_terminals: bool,
        out: &mut impl Write,
        may: Blocking<'_>,
    ) -> Result<Done, String> {
        let on = (self.switch_on(end_terminals, may)).map_err(|why| refused(why, SWITCHING_ON))?;
        let _ = writeln!(out, "{}", listening(on.status.listening)?);
        Ok(match on.until_logout {
            Some(user) => Done::UntilLogout(until_logout(&on.status.name, &user)),
            None => Done::Kept,
        })
    }

    /// Removes the device `given` names, and says so; and that remote access is off, when it
    /// was this one.
    fn say_removed(
        &self,
        given: &str,
        end_terminals: bool,
        out: &mut impl Write,
        may: Blocking<'_>,
    ) -> Result<(), String> {
        let members = self.devices(may)?;
        let member = named(&members, given)?;
        (self.remove(member, end_terminals, may)).map_err(|why| refused(why, REMOVING_THIS))?;
        let _ = writeln!(out, "Removed {} from your devices.", member.name);
        if member.this_device {
            let _ = writeln!(out, "{OFF}");
        }
        Ok(())
    }
}

/// What `join` says of how it `joined`: that this device joined the pool, or was in it already.
fn joined_said(joined: JoinedPool) -> String {
    let members = joined.members;
    if joined.joined {
        format!("Joined. {members} devices.")
    } else {
        format!("Already one of your {members} devices.")
    }
}

/// What `on` says when only an administrator can let `user`, this user, linger on `host`: what
/// follows, and the administrator's command. The enrolment script never meets it: it lingers the
/// user `koyo` as root before it runs `on` as `koyo`.
fn until_logout(host: &str, user: &str) -> String {
    format!(
        "Koyo can't keep running on {host} after you log out. An administrator can let it with: \
         sudo loginctl enable-linger {user}"
    )
}

/// Why `doing` wasn't done, as a sentence: the terminals it would end, one a line, and how to
/// go ahead; or why it couldn't.
fn refused(why: Refused, doing: &str) -> String {
    let running = match why {
        Refused::Failed(sentence) => return sentence,
        Refused::TerminalsRun(running) => running,
    };
    let rows = (running.iter()).map(|terminal| (terminal.name.as_str(), terminal.cwd.display()));
    format!(
        "{doing} ends the terminals running here:\n{}Add {END_TERMINALS} to go ahead.",
        columns("  ", rows)
    )
}

/// What `on` says of where the gateway listens: the first of its addresses, or that Tailscale's
/// interface isn't there, which the gateway waits for (`docs/remote.md` 5.2). An error when the
/// interface is there and the gateway can't listen on it, or when the gateway that answers is on
/// no network, one a client started in its job's place.
fn listening(listening: Listening) -> Result<String, String> {
    match listening {
        Listening::At(addresses) => Ok(addresses.first().map_or_else(
            || NO_TAILSCALE.to_owned(),
            |address| format!("On at {}.", written(*address)),
        )),
        Listening::Absent => Ok(NO_TAILSCALE.to_owned()),
        Listening::Failed(reason) => Err(format!(
            "Remote access is on, and Koyo can't listen on Tailscale here: {reason}."
        )),
        Listening::Off => Err(GATEWAY_OFF.to_owned()),
    }
}

/// The pool's devices, one a line: its label and its state, labels in a column.
pub(super) fn devices(members: Vec<Member>) -> String {
    let listed = listed(members);
    let rows = (listed.iter()).map(|device| (device.label.as_str(), &device.state));
    columns("", rows)
}
