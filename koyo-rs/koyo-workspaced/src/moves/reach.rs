//! Reaching the host a worktree moves to (`docs/hosts.md` H9): the source's service asks its own
//! gateway, in the data folder beside its own, to connect it to the destination's workspace
//! service, and speaks the workspace protocol to it as any client does. The pool names both
//! hosts as the person reads them.

use std::io;
use std::os::unix::net::UnixStream;

use koyo_frame::{Behind, Side};
use koyo_gateway_control::{self as gateway, DeviceId, GatewayDir, Service};
use koyo_workspace_control::{Client, ClientError, Code, Failure};

use super::Stop;
use super::words::{self, Names};

/// The names a move of `branch` to `to` is said with: the two hosts' in the pool. Offline when
/// the gateway can't say them.
pub fn names(dir: &GatewayDir, to: DeviceId, branch: String) -> Result<Names, Stop> {
    let pool = gateway::Client::connect(dir)
        .and_then(|mut gateway| gateway.pool())
        .map_err(|error| {
            log::info!("couldn't read the pool: {error}");
            words::offline(to)
        })?;
    let this = (pool.iter().find(|member| member.this_device))
        .ok_or_else(|| Failure::new(Code::Internal, "The pool doesn't list this host."))?;
    let here = this.name.clone();
    let there = (pool.iter().find(|member| member.device == to))
        .ok_or_else(|| Failure::new(Code::NotFound, format!("The pool has no device {to}.")))?;
    if there.this_device {
        return Err(
            Failure::new(Code::Invalid, format!("The worktree is on {here} already.")).into(),
        );
    }
    if there.address.is_none() {
        let name = &there.name;
        return Err(Failure::new(Code::Invalid, format!("{name} isn't a host.")).into());
    }
    Ok(Names {
        branch,
        here,
        there: there.name.clone(),
        from: this.device,
        to,
    })
}

/// A client of the workspace service on `to`, welcomed: each connection it makes goes through
/// the gateway in `dir`. Offline when it can't be reached; behind, said of the side that is,
/// when the gateways or the services speak different protocols.
pub fn reach(dir: &GatewayDir, to: DeviceId, release: &str, names: &Names) -> Result<Client, Stop> {
    let client = client(dir, to, release);
    match client.welcome() {
        Ok(_) => Ok(client),
        Err(ClientError::Behind(Behind { side, needs })) => {
            let host = match side {
                Side::Client => names.from,
                Side::Host => names.to,
            };
            Err(names.behind(host, needs).into())
        }
        Err(ClientError::Offline(error)) => Err(unreached(&error, names).into()),
        Err(error) => {
            log::info!("couldn't reach {}'s workspace: {error}", names.there);
            Err(words::offline(names.to).into())
        }
    }
}

/// A client of the workspace service on `to`, each connection it makes going through the
/// gateway in `dir`; nothing connects until the first call.
pub fn client(dir: &GatewayDir, to: DeviceId, release: &str) -> Client {
    let dir = dir.clone();
    Client::over(move || open(&dir, to).map_err(io::Error::other), release)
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
pub fn other_hosts(members: &[gateway::Member]) -> impl Iterator<Item = (DeviceId, bool)> {
    (members.iter())
        .filter(|member| !member.this_device && member.address.is_some())
        .map(|member| (member.device, member.connected))
}

/// A connection to the workspace service on `to`, through the gateway in `dir`.
pub fn open(dir: &GatewayDir, to: DeviceId) -> Result<UnixStream, gateway::ClientError> {
    gateway::Client::connect(dir)?.open(to, Service::Workspace)
}

/// What the gateway said when it couldn't connect: behind, said of the side that is, or
/// offline.
fn unreached(error: &io::Error, names: &Names) -> koyo_workspace_control::Unmovable {
    let said = (error.get_ref()).and_then(|said| said.downcast_ref::<gateway::ClientError>());
    match said {
        Some(gateway::ClientError::Failed(gateway::Failure::Wire(
            gateway::Behind::ThisDevice { needs },
        ))) => names.behind(names.from, needs.to_string()),
        Some(gateway::ClientError::Failed(gateway::Failure::Wire(
            gateway::Behind::ThatDevice { needs },
        ))) => names.behind(names.to, needs.to_string()),
        _ => {
            log::info!("couldn't reach {}: {error}", names.there);
            words::offline(names.to)
        }
    }
}
