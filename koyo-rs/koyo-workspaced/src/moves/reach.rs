//! Reaching the hosts a worktree moves to (`docs/hosts.md` H9): the source's service asks its own
//! gateway, in the data folder beside its own, for the pool, and to connect it to a destination's
//! workspace service, and speaks the workspace protocol to it as any client does. The pool names
//! both hosts of a move as the person reads them.

use std::io;
use std::os::unix::net::UnixStream;

use koyo_frame::{Behind, Side};
use koyo_gateway_control::{self as gateway, DeviceId, GatewayDir, Member, Service};
use koyo_workspace_control::{Client, ClientError, Code, Failure, Reason};

use super::Stop;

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
    let members = gateway::Client::connect(dir).and_then(|mut gateway| gateway.pool());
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
    let status = gateway::Client::connect(dir).and_then(|mut gateway| gateway.status());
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

/// A client of the workspace service on the host `names` moves to, welcomed: each connection it
/// makes goes through the gateway in `dir`. Offline when it can't be reached; behind, said of
/// the side that is, when the gateways or the services speak different protocols.
pub fn reach(dir: &GatewayDir, release: &str, names: &Names) -> Result<Client, Stop> {
    let client = client(dir, names.to, release);
    match client.welcome() {
        Ok(_) => Ok(client),
        Err(ClientError::Behind(Behind { side, needs })) => {
            let host = match side {
                Side::Client => names.from,
                Side::Host => names.to,
            };
            Err(Reason::Behind { host, needs }.into())
        }
        Err(ClientError::Offline(error)) => Err(unreached(&error, names).into()),
        Err(error) => {
            log::info!("couldn't reach {}'s workspace: {error}", names.there);
            Err(Reason::Offline.into())
        }
    }
}

/// A client of the workspace service on `to`, each connection it makes going through the
/// gateway in `dir`; nothing connects until the first call.
pub fn client(dir: &GatewayDir, to: DeviceId, release: &str) -> Client {
    let dir = dir.clone();
    Client::over(move || open(&dir, to).map_err(io::Error::other), release)
}

/// A connection to the workspace service on `to`, through the gateway in `dir`.
pub fn open(dir: &GatewayDir, to: DeviceId) -> Result<UnixStream, gateway::ClientError> {
    gateway::Client::connect(dir)?.open(to, Service::Workspace)
}

/// What the gateway said when it couldn't connect: behind, said of the side that is, or
/// offline.
fn unreached(error: &io::Error, names: &Names) -> Reason {
    let said = (error.get_ref()).and_then(|said| said.downcast_ref::<gateway::ClientError>());
    let behind = |host, needs: &dyn ToString| Reason::Behind {
        host,
        needs: needs.to_string(),
    };
    match said {
        Some(gateway::ClientError::Failed(gateway::Failure::Wire(
            gateway::Behind::ThisDevice { needs },
        ))) => behind(names.from, needs),
        Some(gateway::ClientError::Failed(gateway::Failure::Wire(
            gateway::Behind::ThatDevice { needs },
        ))) => behind(names.to, needs),
        _ => {
            log::info!("couldn't reach {}: {error}", names.there);
            Reason::Offline
        }
    }
}
