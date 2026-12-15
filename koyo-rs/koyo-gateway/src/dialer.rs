//! Calling out (`docs/remote.md` 5.2, 5.3): plain TCP to a member's address with a deadline,
//! then the caller's half of the hello. A gateway keeps a control connection to every host of
//! the pool it can reach, calling again as they come and go; a local client's `Connect` calls
//! the host it names, and its `Update` asks the host it names to update; `Join` calls the gateway
//! that showed a code.
//!
//! A call to a member says which of the two is behind when their wire numbers differ, and
//! that they agree once the member proves its key under this one (5.5); the gateway shows it
//! beside the member until a call says otherwise. A hello of another number names no key the
//! host could take, so a host learns this of a member by calling it, as every host of a pool
//! does every other. A gateway on no network, remote access being off, calls no one.

use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use koyo_gateway_control::update::{self, Call, CallError, Request};
use koyo_gateway_control::{
    Admission, Behind, DeviceId, Dial, DialError, Dialed, Failure, Greeting, Intent, Joined,
    Refusal, Secret, dial,
};

use crate::follows;
use crate::gateway::Gateway;
use crate::links::{self, Opened};
use crate::updating;

/// How long a host may take to take a call.
const CONNECT_WAIT: Duration = Duration::from_secs(5);

/// What a gateway's control connection is for: a gateway keeps the pool's records.
const CONTROL: Intent = Intent::Control {
    keeps_records: true,
};

/// Calls every host of the pool this gateway has no control connection to, each on a thread
/// of its own, which then runs the connection.
pub fn keep_links(gateway: &Arc<Gateway>) {
    if !gateway.is_listening() {
        return;
    }
    let me = gateway.device();
    let hosts: Vec<DeviceId> = gateway
        .pool()
        .members()
        .filter(|(device, entry)| **device != me && entry.address().is_some())
        .map(|(device, _)| *device)
        .filter(|device| !gateway.links.is_up(device))
        .collect();
    for host in hosts {
        if !gateway.links.start_dialing(host) {
            continue;
        }
        let calling = Arc::clone(gateway);
        let spawned = std::thread::Builder::new()
            .name("gateway-dial".into())
            .spawn(move || {
                match reach(&calling, host, CONTROL) {
                    Ok(stream) => serve_called(&calling, host, stream),
                    Err(failure) => log::debug!("couldn't reach {host}: {failure}"),
                }
                calling.done_dialing(host);
            });
        if let Err(error) = spawned {
            log::error!("couldn't start calling {host}: {error}");
            gateway.done_dialing(host);
        }
    }
}

/// A connection to `host`, a member, for `intent`, its hello done and the host's entry, as it
/// gave it, taken in.
pub fn reach(gateway: &Arc<Gateway>, host: DeviceId, intent: Intent) -> Result<TcpStream, Failure> {
    let address = address_of(gateway, host)?;
    let (stream, dialed) = call(gateway, address, intent, Some(host), None)?;
    gateway
        .take_in(dialed.host, dialed.admission)
        .map_err(|error| Failure::Failed(error.to_string()))?;
    Ok(stream)
}

/// Asks `host`, a member, to update as `request` says, both keys proven, whatever wire number
/// it speaks, which it says, and so which of the two is behind. The connection then carries what
/// it says ([`Said`](koyo_gateway_control::update::Said) frames).
pub fn update(
    gateway: &Arc<Gateway>,
    host: DeviceId,
    request: Request,
) -> Result<TcpStream, Failure> {
    let address = address_of(gateway, host)?;
    let stream = connect(gateway, address)?;
    let release = &gateway.config.build.release;
    let asked = update::call(
        &stream,
        Call {
            signer: &gateway.key,
            release,
            expect: host,
            request,
        },
    );
    let proven = asked.map_err(|error| match error {
        CallError::Frame(error) => Failure::Unreachable {
            address,
            detail: error.to_string(),
        },
        CallError::WrongKey { expected, found } => Failure::WrongKey { expected, found },
        CallError::BadProof => {
            Failure::Failed(format!("the gateway at {address} didn't prove its key"))
        }
    })?;
    let theirs = Greeting {
        wire: proven.wire,
        release: proven.release,
    };
    gateway.heard(host, Behind::between(&Greeting::this(release), &theirs));
    if let Err(error) = updating::keep_alive(&stream) {
        log::warn!("the connection to {host} won't be asked after while it's silent: {error}");
    }
    Ok(stream)
}

/// Where `host`, a member, listens.
fn address_of(gateway: &Gateway, host: DeviceId) -> Result<SocketAddr, Failure> {
    gateway
        .pool()
        .member(&host)
        .ok_or(Failure::UnknownDevice(host))?
        .address()
        .ok_or(Failure::NotAHost(host))
}

/// A connection to the gateway at `address`, within [`CONNECT_WAIT`], over the network
/// `gateway` is on: none while it's on none.
fn connect(gateway: &Gateway, address: SocketAddr) -> Result<TcpStream, Failure> {
    gateway.network.as_ref().ok_or(Failure::Off)?;
    TcpStream::connect_timeout(&address, CONNECT_WAIT).map_err(|error| Failure::Unreachable {
        address,
        detail: error.to_string(),
    })
}

/// Joins the pool of the gateway at `address` with the code it showed, and, if the join
/// `follows`, is a host following that gateway's device from now on, as it records once its
/// pool is merged (`follows`). The host's pool comes with its verdict and is merged here before this
/// returns; this pool reaches the host as the control connection this call opens does, which
/// stays, unless a call to the host is already out, which then carries it. A host whose pool this
/// device is in already admits it as a member: the connection isn't the link, and ends
/// (`links`), and this gateway calls the hosts it has no link to, so a link that was down comes
/// back now and one that was up stays as it was; a join that follows makes it the device followed
/// all the same, as running Add Host again does.
pub fn join(
    gateway: &Arc<Gateway>,
    address: SocketAddr,
    code: Secret,
    follows: bool,
) -> Result<Joined, Failure> {
    let (stream, dialed) = call(gateway, address, CONTROL, None, Some(code))?;
    let host = dialed.host;
    let joined = matches!(dialed.admission, Admission::Joined(_));
    let calling = joined && gateway.links.start_dialing(host);
    let taken = (gateway.take_in(host, dialed.admission))
        .map_err(|error| error.to_string())
        .and_then(|()| {
            if !follows {
                return Ok(());
            }
            let writing = follows::writing(gateway.device(), host)?;
            (gateway.write_records(vec![writing]))
                .map(drop)
                .map_err(|failure| format!("couldn't record that it follows {host}: {failure}"))
        });
    if let Err(error) = taken {
        if calling {
            gateway.done_dialing(host);
        }
        return Err(Failure::Failed(error));
    }
    if calling {
        let linking = Arc::clone(gateway);
        let spawned = std::thread::Builder::new()
            .name("gateway-link".into())
            .spawn(move || {
                serve_called(&linking, host, stream);
                linking.done_dialing(host);
            });
        if let Err(error) = spawned {
            log::error!("couldn't keep the control connection to {host}: {error}");
            gateway.done_dialing(host);
        }
    } else {
        keep_links(gateway);
    }
    Ok(Joined {
        members: gateway.pool().members().count(),
        joined,
    })
}

/// Runs the control connection to `host` this gateway called until it ends. The host, a
/// gateway, keeps the pool's records.
fn serve_called(gateway: &Arc<Gateway>, host: DeviceId, stream: TcpStream) {
    let opened = Opened {
        peer: host,
        dialer: gateway.device(),
        keeps_records: true,
        stream,
    };
    links::serve(gateway, opened);
}

/// Calls the gateway at `address` and says hello: expecting the member `expect`, or with a
/// code, any key.
fn call(
    gateway: &Arc<Gateway>,
    address: SocketAddr,
    intent: Intent,
    expect: Option<DeviceId>,
    code: Option<Secret>,
) -> Result<(TcpStream, Dialed), Failure> {
    let stream = connect(gateway, address)?;
    let hello = Dial {
        signer: &gateway.key,
        release: &gateway.config.build.release,
        intent,
        entry: gateway.own_entry(),
        expect,
        code,
    };
    match dial(&stream, hello) {
        Ok(dialed) => {
            if let Some(member) = expect {
                gateway.heard(member, None);
            }
            Ok((stream, dialed))
        }
        Err(error) => Err(failure(gateway, address, expect, error)),
    }
}

/// What a failed hello means here. A member that says this device was removed is believed:
/// any member may remove one. A member that refuses this device has proven its key under this
/// wire number, so the two agree on it.
fn failure(
    gateway: &Arc<Gateway>,
    address: SocketAddr,
    expect: Option<DeviceId>,
    error: DialError,
) -> Failure {
    match error {
        DialError::Frame(error) => Failure::Unreachable {
            address,
            detail: error.to_string(),
        },
        DialError::Mismatch(behind) => {
            log::warn!("the gateway at {address} speaks another wire number: {behind}");
            if let Some(member) = expect {
                gateway.heard(member, Some(behind.clone()));
            }
            Failure::Wire(behind)
        }
        DialError::WrongKey { expected, found } => {
            log::warn!("the gateway at {address} is {found}, not the member {expected}");
            Failure::WrongKey { expected, found }
        }
        DialError::BadProof => {
            Failure::Failed(format!("the gateway at {address} didn't prove its key"))
        }
        DialError::Refused(Refusal::Removed) if expect.is_some() => {
            gateway.removed_self();
            Failure::Refused(Refusal::Removed)
        }
        DialError::Refused(refusal) => {
            if let Some(member) = expect {
                gateway.heard(member, None);
            }
            Failure::Refused(refusal)
        }
    }
}
