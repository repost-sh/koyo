//! `koyo remote` (`docs/remote.md` 10.4): a host's own commands for remote access, the same on a
//! machine with no app and from the app's executable. Remote access on is one fact, the four
//! daemons' jobs registered with this user's service manager (7.4): `on` registers them, `off`
//! removes them, and `code`, `join`, `devices` and `remove` work the gateway through its socket.
//! The gateway runs either way, keeping the pool's records: off, its clients start it on no
//! network; on, its job keeps it on Tailscale. Switching changes where it's reached, never what
//! it keeps.
//! Switching moves the daemons between a client's own start and the manager's, which ends the
//! terminals: a command that would end some names them and does nothing, unless it's told
//! `--end-terminals`. What a command says goes to the standard output; why it failed, to the
//! standard error, with a failing exit. A command that switched remote access on where Koyo
//! stops as this user logs out, an administrator alone able to let it run on, says so on the
//! standard error and exits [`UNTIL_LOGOUT`], remote access on (8.4). Each command does what
//! [`Remote`] does as a value, which the app's Settings page shows, so the two say the same. The
//! page alone has another host update ([`Remote::update`]); a host's gateway updates this one
//! when a member asks ([`crate::update`]).

mod command;
mod gateway;
mod qr;
mod switch;
#[cfg(test)]
mod tests;
mod updating;

pub use command::Done;
pub use gateway::{CODE_LIFETIME, CODE_NOTE, Listed, NotJoined, listed};
pub use qr::modules;
pub use switch::{On, Refused, Running, State, removed};
pub use updating::Held;

use std::fmt::{Display, Write as _};
use std::io::{self, Write as _};
use std::net::{IpAddr, SocketAddr};
use std::process::ExitCode;

use koyo_daemon::service::Manager;
use koyo_gateway_control::{DEFAULT_PORT, JoinCode};

use crate::blocking::Blocking;
use crate::daemons::All;

/// The command's word.
pub const REMOTE: &str = "remote";
/// The word that lets a command end the terminals running here.
pub(crate) const END_TERMINALS: &str = "--end-terminals";
/// The exit of a command that switched remote access on where Koyo stops as this user logs out:
/// only an administrator can let it run on (`docs/remote.md` 8.4).
pub const UNTIL_LOGOUT: u8 = 3;

/// What `koyo remote` is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Turn remote access on.
    On { end_terminals: bool },
    /// Turn remote access off.
    Off { end_terminals: bool },
    /// Show a code that lets a device join the pool.
    Code,
    /// Join the pool of the host that showed `code`, turning remote access on first.
    Join { code: JoinCode, end_terminals: bool },
    /// List the pool's devices.
    Devices,
    /// Remove the device `device` names from the pool for good.
    Remove { device: String, end_terminals: bool },
}

/// Reads the words after `remote`; an error is the usage.
pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Asked, String> {
    let mut words: Vec<String> = args.into_iter().collect();
    let end_terminals = words.iter().any(|word| word == END_TERMINALS);
    words.retain(|word| word != END_TERMINALS);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let asked = match words.as_slice() {
        ["on"] => Some(Asked::On { end_terminals }),
        ["off"] => Some(Asked::Off { end_terminals }),
        ["code"] if !end_terminals => Some(Asked::Code),
        ["join", code @ ..] => join_code(code).map(|code| Asked::Join {
            code,
            end_terminals,
        }),
        ["devices"] if !end_terminals => Some(Asked::Devices),
        ["remove", device @ ..] if !device.is_empty() => Some(Asked::Remove {
            device: device.join(" "),
            end_terminals,
        }),
        _ => None,
    };
    asked.ok_or_else(|| {
        format!(
            "usage: koyo {REMOTE} on [{END_TERMINALS}]\n       \
             koyo {REMOTE} off [{END_TERMINALS}]\n       \
             koyo {REMOTE} code\n       \
             koyo {REMOTE} join <address> <code> [{END_TERMINALS}]\n       \
             koyo {REMOTE} devices\n       \
             koyo {REMOTE} remove <device> [{END_TERMINALS}]"
        )
    })
}

/// The code `words` give, as a person reads it off another host: the address and the code's
/// eight digits, with or without the space between their halves, the address with or without
/// its port; or the code whole, as it's written or as a QR code carries it.
pub fn join_code(words: &[&str]) -> Option<JoinCode> {
    if let Ok(code) = words.join(" ").parse() {
        return Some(code);
    }
    let (address, secret) = words.split_first()?;
    if secret.is_empty() {
        return None;
    }
    let address = match address.parse::<SocketAddr>() {
        Ok(address) => address,
        Err(_) => SocketAddr::new(address.parse::<IpAddr>().ok()?, DEFAULT_PORT),
    };
    Some(JoinCode {
        address,
        secret: secret.join(" ").parse().ok()?,
    })
}

/// Runs `koyo remote` as Koyo's `release`, given the words after it, on this install's data
/// folder and this user's service manager.
pub fn main(args: impl Iterator<Item = String>, release: &str, may: Blocking<'_>) -> ExitCode {
    let mut out = io::stdout();
    let ran = parse(args).and_then(|asked| {
        let (daemons, manager) = All::of_this_user(may)?;
        Remote::new(&daemons, &manager, release).run(asked, &mut out, may)
    });
    match ran {
        Ok(Done::Kept) => ExitCode::SUCCESS,
        Ok(Done::UntilLogout(sentence)) => {
            let _ = writeln!(io::stderr(), "{sentence}");
            ExitCode::from(UNTIL_LOGOUT)
        }
        Err(sentence) => {
            let _ = writeln!(io::stderr(), "{sentence}");
            ExitCode::FAILURE
        }
    }
}

/// Remote access for a data folder's daemons, whose jobs `manager` keeps.
pub struct Remote<'a, M> {
    daemons: &'a All,
    manager: &'a M,
    release: &'a str,
}

impl<'a, M: Manager> Remote<'a, M> {
    /// Remote access for `daemons`, kept by `manager`, worked as Koyo's `release`.
    pub fn new(daemons: &'a All, manager: &'a M, release: &'a str) -> Remote<'a, M> {
        Remote {
            daemons,
            manager,
            release,
        }
    }
}

/// What `off` says, and what a command that needs remote access on says when it's off.
const OFF: &str = "Remote access is off.";

/// What's said when the gateway listens nowhere: Tailscale's interface isn't there.
const NO_TAILSCALE: &str = "Tailscale isn't running here.";

/// What's said when remote access is on and the gateway that answers is on no network: one a
/// client started holds its job's place.
const GATEWAY_OFF: &str = "Remote access is on, and Koyo's gateway isn't on the network.";

/// What this machine is called in a list of devices.
const THIS: &str = if cfg!(target_os = "macos") {
    "This Mac"
} else {
    "This computer"
};

/// `address` as a code writes it: the address alone on the default port, else with its port.
pub fn written(address: SocketAddr) -> String {
    if address.port() == DEFAULT_PORT {
        address.ip().to_string()
    } else {
        address.to_string()
    }
}

/// `rows` one a line after `indent`: each row's first cell padded to the widest's, two spaces,
/// and its second, so the first cells stand in a column.
pub(crate) fn columns<'a, D: Display>(
    indent: &str,
    rows: impl IntoIterator<Item = (&'a str, D)>,
) -> String {
    let rows: Vec<_> = rows.into_iter().collect();
    let width = (rows.iter())
        .map(|(first, _)| first.chars().count())
        .max()
        .unwrap_or(0);
    let mut said = String::new();
    for (first, second) in rows {
        let _ = writeln!(said, "{indent}{first:<width$}  {second}");
    }
    said
}
