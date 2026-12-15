//! Reaching the hosts a worktree moves to: the source's service asks its own gateway, in the data
//! folder beside its own, for the pool, and calls a destination's workspace service through the
//! gateway's hosts socket as any client does (`koyo_gateway_control::to_host`). The pool names
//! both hosts of a move as the person reads them.

use koyo_frame::{Behind, Side};
use koyo_gateway_control::local::Member;
use koyo_gateway_control::{self as gateway, DeviceId, GatewayDir};
use koyo_workspace_control::{Client, ClientError, Code, Failure, Reason, Session};

use super::{Stop, failed};

/// The two hosts of a move from this one: their devices, and their names in the pool.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Names {
    /// The source's name in the pool.
    pub here: String,
    /// The destination's name in the pool.
    pub there: String,
    /// The source's device.
    pub from: DeviceId,
    /// The destination's device.
    pub to: DeviceId,
}

/// The pool's members, as the gateway in `dir` lists them now.
pub fn pool(dir: &GatewayDir) -> Result<Vec<Member>, Failure> {
    let members = (gateway::connect(dir).map_err(|error| error.to_string()))
        .and_then(|gateway| gateway.members().map_err(|failure| failure.to_string()));
    members
        .map_err(|error| Failure::new(Code::Internal, format!("Couldn't read the pool: {error}")))
}

/// The names of a move from this host to `to`, as the pool's `members` say them.
pub fn names(members: &[Member], to: DeviceId) -> Result<Names, Failure> {
    let this = (members.iter().find(|member| member.this_device))
        .ok_or_else(|| Failure::new(Code::Internal, "The pool doesn't list this host."))?;
    let there = (members.iter().find(|member| member.device == to))
        .ok_or_else(|| Failure::new(Code::NotFound, format!("The pool has no device {to}.")))?;
    if there.this_device {
        let here = &this.name;
        return Err(Failure::new(
            Code::Invalid,
            format!("The worktree is on {here} already."),
        ));
    }
    if there.address.is_none() {
        let name = &there.name;
        return Err(Failure::new(Code::Invalid, format!("{name} isn't a host.")));
    }
    Ok(Names {
        here: this.name.clone(),
        there: there.name.clone(),
        from: this.device,
        to,
    })
}

/// This host's device in the pool, as the gateway in `dir` says.
pub fn this_device(dir: &GatewayDir) -> Result<DeviceId, Failure> {
    let status = (gateway::connect(dir).map_err(|error| error.to_string()))
        .and_then(|gateway| gateway.status().map_err(|failure| failure.to_string()));
    status
        .map(|status| status.device)
        .map_err(|error| Failure::new(Code::Internal, format!("Couldn't read the pool: {error}")))
}

/// The pool's other hosts among `members`, each with whether its gateway is connected to this
/// one's: a phone, which has no address, is none of them.
pub fn other_hosts(members: &[Member]) -> impl Iterator<Item = (DeviceId, bool)> {
    (members.iter())
        .filter(|member| !member.this_device && member.address.is_some())
        .map(|member| (member.device, member.connected))
}

/// The workspace service on `to`, in a session each of whose connections goes through the
/// gateway in `dir`, as Koyo's `release`: connected at its first call, and again at the first
/// after its connection ended, as a move's steps, and its asks of a host that doesn't answer yet,
/// outlast a restart of either side's service.
pub fn peer(dir: &GatewayDir, to: DeviceId, release: &str) -> Session {
    let (dir, release) = (dir.clone(), release.to_owned());
    Session::new(move || client(&dir, to, &release))
}

/// The workspace service on the host `names` moves to, in a session connected now ([`peer`]):
/// offline when the gateway can't be reached.
pub fn reach(dir: &GatewayDir, release: &str, names: &Names) -> Result<Session, Stop> {
    let peer = peer(dir, names.to, release);
    match peer.client() {
        Ok(_) => Ok(peer),
        Err(error) => Err(refused(error, names)),
    }
}

/// What the host a move from here goes to said when a call to it failed: its failure; the call
/// lacking there, the side that's behind and the release it needs; it or its service not reached
/// through the gateways, offline; else that the move failed.
pub fn refused(error: ClientError, names: &Names) -> Stop {
    match error {
        ClientError::Failed(failure) => Stop::Failure(failure),
        ClientError::Behind(Behind { side, needs }) => {
            let host = match side {
                Side::Client => names.from,
                Side::Host => names.to,
            };
            Reason::Behind { host, needs }.into()
        }
        ClientError::Offline(error) => {
            log::info!("couldn't reach {}'s workspace: {error}", names.there);
            Reason::Offline.into()
        }
        other => Stop::Unmovable(failed(other.to_string())),
    }
}

/// A client of the workspace service on `to`, its connection made now to the gateway in `dir`,
/// which passes its calls on to `to`.
pub fn client(dir: &GatewayDir, to: DeviceId, release: &str) -> Result<Client, ClientError> {
    let (channel, ended) = gateway::to_host(dir, to).map_err(ClientError::Offline)?;
    Ok(Client::on_channel(channel, ended, release))
}
