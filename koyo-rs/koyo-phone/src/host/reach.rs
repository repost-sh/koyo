//! Reaching a host: a dial of it, one at a time, whose connection is the one up from then on; and
//! reaching every host again as what the phone knew of its network no longer holds, a connection
//! up then checked against a dial beside it ([`check`]).

use std::net::SocketAddr;
use std::pin::pin;
use std::sync::Arc;
use std::time::Instant;

use futures::future::{Either, select};
use koyo_pool_api::DeviceId;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_rpc::channel;
use koyo_rpc::tls::{self, CONNECT_WITHIN, DialError, Dialed, Expect};
use tokio::runtime::Runtime;

use super::Up;
use crate::error::PhoneError;
use crate::shared::Shared;
use crate::{follows, terminals};

/// Reaches every host again at once, as the app is back in front or the phone's network changed:
/// one out of reach is dialed, its waits starting over, a dial under way starts over, and a
/// connection up is checked ([`check`]).
pub fn reconnect(shared: &Shared) {
    shared.connections.again.send_replace(());
    for wake in shared.connections.kept.lock().values() {
        let _ = wake.try_send(());
    }
}

/// The connection to `host`, a member, up now, dialed now if none is. A connection dialed here
/// is kept unless the phone was removed or stopped, or heard `host` removed, and `host`'s keeper
/// is woken to run the exchange on it.
pub fn connect(shared: &Arc<Shared>, host: DeviceId) -> Result<Up, PhoneError> {
    if let Some(up) = shared.connections.up(&host) {
        return Ok(up);
    }
    let dialing = shared.connections.dialing(host);
    let _dialing = dialing.lock();
    if let Some(up) = shared.connections.up(&host) {
        return Ok(up);
    }
    let address = shared.address_of(host)?;
    let dialed = runtime()?.block_on(dial(shared, host, address));
    take_up(shared, host, address, dialed)
}

pub(crate) fn runtime() -> Result<&'static Runtime, PhoneError> {
    koyo_rpc::runtime().map_err(|error| PhoneError::Failed(error.to_string()))
}

/// Dials `host` at `address`, pinning its key, from the start again each time the hosts are to be
/// reached again meanwhile: what it sent on the network before may have gone nowhere.
async fn dial(shared: &Shared, host: DeviceId, address: SocketAddr) -> Result<Dialed, DialError> {
    let mut again = shared.connections.again.subscribe();
    loop {
        let expect = Expect::Key(*host.as_bytes());
        let beat = shared.config.beat;
        tokio::select! {
            dialed = tls::dial_beating(address, &shared.identity, expect, beat) => return dialed,
            Ok(()) = again.changed() => log::debug!("dialing {host} from the start again"),
        }
    }
}

/// Takes in what a dial of `host` at `address` came to, and what the handshake found of it: its
/// connection is the one up from now on, in place of one up before, and what waits for the host
/// goes on.
fn take_up(
    shared: &Arc<Shared>,
    host: DeviceId,
    address: SocketAddr,
    dialed: Result<Dialed, DialError>,
) -> Result<Up, PhoneError> {
    let up = match dialed {
        Ok(Dialed { channel, ended, .. }) => Up { channel, ended },
        Err(DialError::WrongKey { found }) => {
            shared.heard(host, true);
            return Err(PhoneError::WrongKey {
                expected: host,
                found: DeviceId::from_bytes(found),
            });
        }
        Err(DialError::Revoked) => {
            shared.removed();
            return Err(PhoneError::Refused(removed()));
        }
        Err(error @ (DialError::Unreachable(_) | DialError::Handshake(_))) => {
            return Err(PhoneError::Unreachable {
                address,
                detail: error.to_string(),
            });
        }
    };
    shared.heard(host, false);
    if !shared.enlist(host, &up) {
        up.let_go();
        return Err(PhoneError::UnknownDevice(host));
    }
    log::info!("connection to {host} up");
    shared.connections.wake(&host);
    follows::wake(shared, |followed| followed.host() == host);
    terminals::wake(shared, host);
    Ok(up)
}

/// Whether `up`, `host`'s connection, still carries what's asked on it: the host is asked on it
/// and dialed beside it, both at once, and the first to answer tells. One that answers stays, and
/// the dial goes no further, and so does one still heard once the host is reached anew, whose answer
/// waits behind what the host is sending on it; one that isn't is let go for the new one, and one
/// whose host can't be reached anew either is let go once it had [`CONNECT_WITHIN`] to answer.
pub(super) fn check(shared: &Arc<Shared>, host: DeviceId, up: &Up) -> bool {
    let dialing = shared.connections.dialing(host);
    let _dialing = dialing.lock();
    let (Ok(address), Ok(runtime)) = (shared.address_of(host), runtime()) else {
        return false;
    };
    let Some(dialed) = runtime.block_on(outrun(shared, host, address, up)) else {
        return true;
    };
    if let Err(error) = take_up(shared, host, address, dialed) {
        log::info!("the connection to {host} answers nothing, nor does a dial: {error}");
        up.let_go();
    }
    false
}

/// What dialing `host` at `address` came to, when that was before `up`, its connection, answered and
/// nothing more is heard on `up` for as long as the dial took, by when what came on it before it was
/// asked is read; none when `up` stays.
async fn outrun(
    shared: &Shared,
    host: DeviceId,
    address: SocketAddr,
    up: &Up,
) -> Option<Result<Dialed, DialError>> {
    let mut again = shared.connections.again.subscribe();
    let mut answering = pin!(channel::answers(up.channel.clone(), CONNECT_WITHIN));
    loop {
        let since = Instant::now();
        let failed = match select(answering.as_mut(), pin!(dial(shared, host, address))).await {
            Either::Left((true, _)) => return None,
            Either::Left((false, dialing)) => return Some(dialing.await),
            Either::Right((Ok(dialed), _)) => {
                let stays = up.ended.hears(since.elapsed()).await;
                return (!stays).then_some(Ok(dialed));
            }
            Either::Right((Err(failed), _)) => failed,
        };
        tokio::select! {
            answers = answering.as_mut() => return (!answers).then_some(Err(failed)),
            Ok(()) = again.changed() => {}
        }
    }
}

/// What a host that refused this phone's key said: it removed this phone.
pub fn removed() -> Failure {
    Failure::new(
        ErrorCode::NotInPool,
        "This device was removed from the pool.",
    )
}
