//! The phone's one connection to each host of the pool (DESIGN 5.1): TLS to the host's gateway,
//! pinned to the key the pool holds for it (`koyo_rpc::tls`), on which every client of the host
//! is made (`services`) and the pool's changes are heard (`PoolService.Exchange`). Its end ends
//! them all, and the next call dials again.
//!
//! Each host has a keeper, a thread that dials it, runs the exchange while the connection is up,
//! and dials again once it ends: at once when the connection lasted a heartbeat, else after one,
//! and after twice as long each time the host can't be reached, up to [`LONGEST_WAIT`] heartbeats;
//! at once when the pool says something new of it, or when a call to one of its services found no
//! connection up and dialed one itself, which the keeper then runs the exchange on. One dial at a
//! time per host, so the phone keeps one connection to it. A keeper ends when its host is removed,
//! or the phone is. From a connection's end the host is being reconnected to: it stands offline
//! only once the dials after it failed for [`RECONNECTING`] heartbeats. A connection is asked for a
//! sign of life each beat (`Config::beat`), so one whose network carries nothing ends a few beats
//! later, by its silence (`koyo_rpc::channel::silence`), and its host stands offline from then: the
//! person waited long enough to be told. Each connection to a host
//! is numbered, from 1 for the first: what the phone hears of a host is of the connection it heard
//! it on (`Reach`), so what it heard on one that ended is heard again on the next before the home
//! takes the host's answers again (`home`).
//!
//! What a phone knew of its network doesn't outlast the app's sleep, nor the network it was on: a
//! connection may be gone without a word, a dial under way go nowhere, and a host out of reach be
//! back. So when the app says either happened, every host is reached again at once
//! ([`reconnect`]): one out of reach is dialed, its waits starting over, a dial under way starts
//! over, and a connection up is checked (`reach`), against a dial beside it rather than against
//! the clock.
//!
//! A host that proves another key than the pool's was set up again; one that refuses this phone's
//! key with the alert `certificate_revoked` removed it, which the phone believes of any member, as
//! any member may remove one. On the exchange the phone says its own entry, keeping none of the
//! pool's records, and takes in each pool the host sends.

use std::pin::{Pin, pin};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, bounded};
use futures::StreamExt as _;
use koyo_pool_api::convert::{key_bytes, refused};
use koyo_pool_api::{DeviceId, Pool};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::call::{deadline, required};
use tokio::sync::watch;
use tonic::Streaming;

use crate::error::PhoneError;
use crate::shared::Shared;

mod connections;
mod reach;

pub use connections::{Connections, Reach, Up};
use reach::check;
pub use reach::{connect, reconnect, removed};
pub(crate) use reach::runtime;

/// The longest a keeper waits between dials of a host it can't reach, in heartbeats.
pub const LONGEST_WAIT: u32 = 12;

/// How long after its connection ended a host the phone's dials don't reach is still being
/// reconnected to, in heartbeats.
const RECONNECTING: u32 = 5;

/// How long a host may take to answer a call that waits on no other device.
const CALL_WITHIN: Duration = Duration::from_secs(10);

/// Keeps the connection to `host`: a keeper starts, or the one running is woken to dial at once.
pub fn keep(shared: &Arc<Shared>, host: DeviceId) {
    let mut kept = shared.connections.kept.lock();
    if let Some(wake) = kept.get(&host) {
        let _ = wake.try_send(());
        return;
    }
    let (wake, woken) = bounded(1);
    kept.insert(host, wake);
    drop(kept);
    let keeping = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("phone-host".into())
        .spawn(move || while run(&keeping, host, &woken) && goes_on(&keeping, host) {});
    if let Err(error) = spawned {
        log::error!("couldn't start keeping a connection to {host}: {error}");
        shared.connections.kept.lock().remove(&host);
    }
}

/// Whether the keeper of `host` goes on, its host still a host of the pool and the phone not
/// stopped; decided under the keepers' lock, so a keeper ends only where [`keep`] would start a
/// new one.
fn goes_on(shared: &Shared, host: DeviceId) -> bool {
    let mut kept = shared.connections.kept.lock();
    let on = !shared.is_stopped() && shared.is_host(host);
    if !on {
        kept.remove(&host);
        shared.connections.close(&host);
    }
    on
}

/// Runs the connection to `host` and dials it again, until the host isn't one of the pool;
/// false once the phone stops. One that lasted a heartbeat is dialed again at once, as is one a
/// call dialed meanwhile, which is up already; one that didn't, as one that couldn't be made, after
/// a wait, so a host that takes each connection and ends it isn't dialed without pause. A wake that
/// came while the connection was up asked for a dial it already had. That the hosts are to be
/// reached again starts the waits over, and is left for the exchange to check a connection still up
/// by, one the host ended the exchange alone on.
fn run(shared: &Arc<Shared>, host: DeviceId, wake: &Receiver<()>) -> bool {
    let heartbeat = shared.config.heartbeat;
    let mut again = shared.connections.again.subscribe();
    let mut wait = heartbeat;
    loop {
        if !shared.is_host(host) {
            return true;
        }
        if !shared.connections.is_up(&host) {
            again.mark_unchanged();
        }
        match connect(shared, host) {
            Ok(up) => {
                let since = Instant::now();
                exchange(shared, host, &up, &mut again);
                if up.ended.is_ended() && shared.connections.lost(host, &up) {
                    log::info!("connection to {host} down");
                    shared.feed.changed();
                }
                let dialed = (shared.connections.up(&host)).is_some_and(|now| !now.is(&up));
                wake.try_iter().for_each(drop);
                if dialed || since.elapsed() >= heartbeat {
                    wait = heartbeat;
                    continue;
                }
            }
            Err(error) => {
                log::debug!("couldn't reach {host}: {error}");
                if shared
                    .connections
                    .dial_failed(host, heartbeat * RECONNECTING)
                {
                    shared.feed.changed();
                }
            }
        }
        if !shared.pause(wait, wake) {
            return false;
        }
        let anew = again.has_changed().unwrap_or(false);
        wait = if anew {
            heartbeat
        } else {
            (wait * 2).min(heartbeat * LONGEST_WAIT)
        };
    }
}

/// Runs the exchange with `host` on `up` until it ends, the connection ends or a check of it finds
/// another in its place: this phone's entry first, then each pool the host sends taken in.
fn exchange(shared: &Arc<Shared>, host: DeviceId, up: &Up, again: &mut watch::Receiver<()>) {
    let opening = pb::ExchangeRequest {
        kind: Some(pb::exchange_request::Kind::Opening(pb::Opening {
            pool: Some(shared.own_pool().into()),
            keeps_records: false,
        })),
    };
    let requests =
        futures::stream::once(std::future::ready(opening)).chain(futures::stream::pending());
    let mut client = PoolServiceClient::new(up.channel.clone());
    let opened = answer(shared, host, up, again, pin!(client.exchange(requests)));
    let mut answers: Streaming<pb::ExchangeResponse> = match opened {
        Some(Ok(answers)) => answers.into_inner(),
        Some(Err(status)) => {
            log::info!("{host} didn't take the exchange: {}", status.message());
            return;
        }
        None => return,
    };
    loop {
        match answer(shared, host, up, again, pin!(answers.message())) {
            Some(Ok(Some(answer))) => take(shared, host, answer),
            Some(Ok(None)) | None => return,
            Some(Err(status)) => {
                log::info!("the exchange with {host} ended: {}", status.message());
                return;
            }
        }
    }
}

/// Waits for `coming`, an answer `host` gives on `up`, checking the connection each time the hosts
/// are to be reached again meanwhile: none once it ended, or another took its place.
fn answer<T>(
    shared: &Arc<Shared>,
    host: DeviceId,
    up: &Up,
    again: &mut watch::Receiver<()>,
    mut coming: Pin<&mut impl Future<Output = T>>,
) -> Option<T> {
    let runtime = match runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error!("no runtime to exchange the pool with {host} on: {error}");
            return None;
        }
    };
    loop {
        let came = runtime.block_on(async {
            tokio::select! {
                came = coming.as_mut() => Some(Some(came)),
                () = up.ended.clone().wait() => Some(None),
                Ok(()) = again.changed() => None,
            }
        });
        match came {
            Some(came) => return came,
            None if check(shared, host, up) => {}
            None => return None,
        }
    }
}

/// Takes in what `host` said on the exchange: a pool, merged with the one held; that its app
/// started, so what's followed of it is followed again at once.
fn take(shared: &Arc<Shared>, host: DeviceId, answer: pb::ExchangeResponse) {
    match answer.kind {
        Some(pb::exchange_response::Kind::Pool(pool)) => match Pool::try_from(pool) {
            Ok(pool) => shared.merge(&pool),
            Err(invalid) => log::warn!("{host} sent a pool that doesn't read: {invalid}"),
        },
        Some(pb::exchange_response::Kind::AppStarted(_)) => shared.app_started(host),
        Some(pb::exchange_response::Kind::Records(_)) => {
            log::debug!("{host} sent records to a phone, which keeps none");
        }
        None => {}
    }
}

/// Asks `host`, through `up`, to remove `device` for good: the pool as it is now.
pub fn remove(host: DeviceId, up: &Up, device: DeviceId) -> Result<Pool, PhoneError> {
    let runtime = runtime()?;
    let mut client = PoolServiceClient::new(up.channel.clone());
    let asked = pb::RemoveDeviceRequest {
        device: key_bytes(&device),
    };
    match runtime.block_on(client.remove_device(deadline(asked, CALL_WITHIN))) {
        Ok(answer) => required(answer.into_inner().pool, "the pool")
            .and_then(Pool::try_from)
            .map_err(|invalid| PhoneError::Failed(format!("{host} answered: {invalid}"))),
        Err(status) if koyo_rpc::detail::of::<pb::Failure>(&status).is_some() => {
            Err(PhoneError::Refused(refused(&status)))
        }
        Err(status) => {
            log::debug!("{host} didn't answer the removal: {}", status.message());
            Err(PhoneError::NoAnswer)
        }
    }
}

#[cfg(test)]
mod tests;
