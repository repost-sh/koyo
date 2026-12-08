//! What works the gateway, with remote access on (`docs/remote.md` 4, 10.1, 10.4): a code for a
//! device to join with, joining another host's pool, the pool's devices, a device removed for
//! good, and staying awake while plugged in. A host removed, this one, turns its remote access
//! off. Each answers a value; the commands say it (`command`) and the app shows it.

use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use koyo_daemon::service::Manager;
use koyo_gateway_control::{Behind, ClientError, Code, Failure, JoinCode, Joined, Member, Refusal};

use super::switch::Refused;
use super::{Remote, THIS, written};
use crate::blocking::Blocking;

/// How long a code shown works (`docs/remote.md` 10.1).
pub const CODE_LIFETIME: Duration = Duration::from_mins(5);
/// What's said under a code.
pub const CODE_NOTE: &str = "Good for 5 minutes. The device that uses it can control Koyo on \
                             all your devices. So can everything running as you on it, agents \
                             included.";
/// The fewest hex digits of a key that name a device: as many as `devices` shows.
const KEY_START: usize = 8;

/// Why a join didn't happen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotJoined {
    /// The code didn't work: wrong, spent, expired, or its tries used up.
    Code,
    /// Nothing answered at the code's address.
    Unreachable(SocketAddr),
    /// Why else, a sentence.
    Failed(String),
}

impl From<String> for NotJoined {
    fn from(sentence: String) -> NotJoined {
        NotJoined::Failed(sentence)
    }
}

/// "That code didn't work.", "Can't reach 100.101.102.103.", or the sentence.
impl fmt::Display for NotJoined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotJoined::Code => write!(f, "{}", Refusal::CodeRefused),
            NotJoined::Unreachable(address) => write!(f, "Can't reach {}.", written(*address)),
            NotJoined::Failed(sentence) => f.write_str(sentence),
        }
    }
}

/// A device of the pool as a list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its name, followed by the start of its key when another device shares the name.
    pub label: String,
    /// "This Mac", "Connected", "Offline", or the release the side behind needs.
    pub state: String,
    pub member: Member,
}

impl<M: Manager> Remote<'_, M> {
    /// A code for a device to join with, good for `lifetime`: [`CODE_LIFETIME`] for one shown.
    /// One that `records`, as Koyo's window shows and `koyo remote code` doesn't, makes this
    /// device a main machine, which records its harnesses for the hosts that join with it.
    pub fn mint_code(
        &self,
        lifetime: Duration,
        records: bool,
        may: Blocking<'_>,
    ) -> Result<Code, String> {
        (self.gateway_client(may)?.mint_code(lifetime, records))
            .map_err(|error| told(error, "make a code"))
    }

    /// Joins the pool of the host that showed `code`, with remote access on, the device that
    /// showed it this one's main machine from then on if `follows`: as `koyo remote join` joins,
    /// which Add Host runs on a host, and not as the window joins.
    pub fn join(
        &self,
        code: JoinCode,
        follows: bool,
        may: Blocking<'_>,
    ) -> Result<Joined, NotJoined> {
        let joined = (self.gateway_client(may)?).join(code.address, code.secret, follows);
        joined.map_err(|error| match error {
            ClientError::Failed(Failure::Refused(Refusal::CodeRefused)) => NotJoined::Code,
            ClientError::Failed(Failure::Unreachable { address, .. }) => {
                NotJoined::Unreachable(address)
            }
            error => NotJoined::Failed(told(error, "join")),
        })
    }

    /// The pool's devices.
    pub fn devices(&self, may: Blocking<'_>) -> Result<Vec<Member>, String> {
        (self.gateway_client(may)?.pool()).map_err(|error| told(error, "list your devices"))
    }

    /// Removes `member` from the pool for good. This device removed, its gateway forgets its
    /// key and its pool, takes its own job away and ends, and the other three daemons' jobs
    /// are removed: remote access is off, which ends the terminals running here, so it's
    /// refused while some run, unless `end_terminals`.
    pub fn remove(
        &self,
        member: &Member,
        end_terminals: bool,
        may: Blocking<'_>,
    ) -> Result<(), Refused> {
        let mut client = self.gateway_client(may)?;
        if member.this_device {
            self.terminals_may_end(end_terminals, may)?;
        }
        (client.remove(member.device))
            .map_err(|error| told(error, &format!("remove {}", member.name)))?;
        if member.this_device {
            self.off_once_removed(may)?;
        }
        Ok(())
    }

    /// Has the gateway keep the Mac awake while it's plugged in, or not.
    pub fn stay_awake(&self, on: bool, may: Blocking<'_>) -> Result<(), String> {
        (self.gateway_client(may)?.stay_awake(on))
            .map_err(|error| told(error, "change whether the Mac stays awake"))
    }
}

/// The sentence for what the gateway answered when asked to `what`.
pub(super) fn told(error: ClientError, what: &str) -> String {
    let failure = match error {
        ClientError::Failed(failure) => failure,
        ClientError::Frame(error) => return format!("Koyo's gateway didn't answer: {error}."),
    };
    match failure {
        Failure::Unreachable { address, .. } => format!("Can't reach {}.", written(address)),
        Failure::NoNetwork | Failure::Wire(_) | Failure::Refused(Refusal::CodeRefused) => {
            failure.to_string()
        }
        other => format!("Koyo couldn't {what}: {other}."),
    }
}

/// The pool's devices as a list shows them: this one first, then the others by name, each
/// with its state. A name two devices share is followed by the start of each's key, which
/// [`named`] takes in place of the name.
pub fn listed(mut members: Vec<Member>) -> Vec<Listed> {
    members.sort_by(|a, b| (!a.this_device, &a.name).cmp(&(!b.this_device, &b.name)));
    let labels: Vec<String> = (members.iter())
        .map(|member| {
            let shared = (members.iter())
                .any(|other| other.device != member.device && other.name == member.name);
            if shared {
                format!("{} ({})", member.name, key_start(member, &members))
            } else {
                member.name.clone()
            }
        })
        .collect();
    (labels.into_iter().zip(members))
        .map(|(label, member)| Listed {
            label,
            state: state(&member),
            member,
        })
        .collect()
}

/// How a device is: this one, connected, offline, or on another wire number, which side
/// behind needing the release named.
fn state(member: &Member) -> String {
    match (&member.behind, member.this_device, member.connected) {
        (_, true, _) => THIS.to_owned(),
        (Some(Behind::ThatDevice { needs }), false, _) => format!("Needs Koyo {needs} or later"),
        (Some(Behind::ThisDevice { needs }), false, _) => {
            format!("{THIS} needs Koyo {needs} or later")
        }
        (None, false, true) => "Connected".to_owned(),
        (None, false, false) => "Offline".to_owned(),
    }
}

/// The start of `member`'s key that no other of `members` shares, [`KEY_START`] hex digits at
/// the fewest.
fn key_start(member: &Member, members: &[Member]) -> String {
    let key = member.device.to_string();
    let others: Vec<String> = (members.iter())
        .filter(|other| other.device != member.device)
        .map(|other| other.device.to_string())
        .collect();
    let mut length = KEY_START.min(key.len());
    while length < key.len() && others.iter().any(|other| other.starts_with(&key[..length])) {
        length += 1;
    }
    key[..length].to_owned()
}

/// The device `given` names: by its name, or, when two share it or none has it, by the start of
/// its key, [`KEY_START`] hex digits at the fewest.
pub(super) fn named<'m>(members: &'m [Member], given: &str) -> Result<&'m Member, String> {
    let by_name: Vec<&Member> = (members.iter())
        .filter(|member| member.name == given)
        .collect();
    match by_name.as_slice() {
        [member] => return Ok(member),
        [] => {}
        shared => {
            return Err(format!(
                "{} devices are called {given}. Name one by the start of its key, shown beside \
                 it by koyo remote devices.",
                shared.len()
            ));
        }
    }
    let start = given.to_ascii_lowercase();
    let by_key: Vec<&Member> = if start.len() < KEY_START {
        Vec::new()
    } else {
        (members.iter())
            .filter(|member| member.device.to_string().starts_with(&start))
            .collect()
    };
    match by_key.as_slice() {
        [member] => Ok(member),
        [] => Err(format!(
            "None of your devices is called {given}. koyo remote devices lists them."
        )),
        _ => Err(format!(
            "More than one device's key starts with {given}. koyo remote devices shows how \
             each starts."
        )),
    }
}

#[cfg(test)]
mod tests;
