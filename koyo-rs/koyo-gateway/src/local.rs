//! The local socket (`docs/remote.md` 5.1): this user's processes work the gateway through it,
//! reach a service on another host by turning their connection into a pipe to it, follow the
//! gateway's state by handing their connection to the feed, and have another host update,
//! following what it says.

use std::io::Read as _;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::{DAEMON_VERSION, Failure, Intent, LocalHello, Request, Welcome};
use serde::Serialize;

use crate::dialer;
use crate::forward;
use crate::gateway::{Event, Gateway};
use crate::updating;

/// Serves one local connection of this user's (`koyo_daemon::serve` drops any other) until it
/// ends, or becomes a pipe. A request that ends the daemon, `Stop` or removing this very
/// device, is answered before it acts, as the daemon can't answer once it's gone.
pub fn serve(gateway: &Arc<Gateway>, stream: &UnixStream) {
    if let Err(error) = requests(gateway, stream) {
        log::debug!("a local connection ended: {error}");
    }
}

fn requests(gateway: &Arc<Gateway>, stream: &UnixStream) -> Result<(), FrameError> {
    let hello: LocalHello = framing::read(stream)?;
    framing::write(
        stream,
        &Welcome {
            version: DAEMON_VERSION,
            release: gateway.config.release.to_string(),
        },
    )?;
    loop {
        let request: Request = match framing::read(stream) {
            Ok(request) => request,
            Err(FrameError::Closed) => return Ok(()),
            Err(error) => return Err(error),
        };
        if hello.version != DAEMON_VERSION && request != Request::Stop {
            reply::<()>(
                stream,
                &Err(Failure::OtherVersion {
                    daemon: DAEMON_VERSION,
                }),
            )?;
            continue;
        }
        match request {
            Request::Status => reply(stream, &Ok(gateway.status()))?,
            Request::MintCode { lifetime } => reply(stream, &gateway.mint(lifetime))?,
            Request::Join { address, code } => {
                reply(stream, &dialer::join(gateway, address, code))?;
            }
            Request::Pool => reply(stream, &Ok(gateway.members()))?,
            Request::Remove { device } if device == gateway.device() => {
                let replied = reply(stream, &Ok(()));
                gateway.removed_self();
                return replied;
            }
            Request::Remove { device } => reply(stream, &gateway.remove(device))?,
            Request::Stop => {
                log::info!("asked to stop");
                let replied = reply(stream, &Ok(()));
                gateway.send(Event::Stop);
                return replied;
            }
            Request::Connect { host, service } => {
                match dialer::reach(gateway, host, Intent::Service(service)) {
                    Ok(wire) => {
                        reply(stream, &Ok(()))?;
                        forward::pipe(gateway, host, &wire, stream);
                        return Ok(());
                    }
                    Err(failure) => reply::<()>(stream, &Err(failure))?,
                }
            }
            Request::Watch => return watch(gateway, stream),
            Request::Update { host, request } => match dialer::update(gateway, host, request) {
                Ok(wire) => {
                    reply(stream, &Ok(()))?;
                    updating::relay(host, &wire, stream);
                    return Ok(());
                }
                Err(failure) => reply::<()>(stream, &Err(failure))?,
            },
            Request::StayAwake { on } => reply(stream, &gateway.set_stay_awake(on))?,
        }
    }
}

/// Hands the connection to the feed, which answers the `Watch` with the state and sends it
/// again on every change, until the connection ends. The client sends nothing more: whatever it
/// does send ends the connection too.
fn watch(gateway: &Gateway, stream: &UnixStream) -> Result<(), FrameError> {
    let id = gateway.feed.watch(stream.try_clone()?)?;
    let mut reading = stream;
    let ended = reading.read(&mut [0u8; 1]);
    gateway.feed.unwatch(id);
    ended.map(drop).map_err(FrameError::from)
}

fn reply<T: Serialize>(stream: &UnixStream, result: &Result<T, Failure>) -> Result<(), FrameError> {
    framing::write(stream, result)
}
