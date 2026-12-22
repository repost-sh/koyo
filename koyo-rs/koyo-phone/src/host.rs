//! The phone's one connection to each host of the pool (DESIGN 5.1): TLS to the host's gateway,
//! pinned to the key the pool holds for it (`koyo_rpc::tls`), on which every client of the host
//! is made (`services`) and the pool's changes are heard (`PoolService.Exchange`). Its end ends
//! them all, and the next call dials again.
//!
//! Each host has a keeper, a thread that dials it, runs the exchange while the connection is up,
//! and dials again once it ends: after one heartbeat, and after twice as long each time the host
//! can't be reached, up to [`LONGEST_WAIT`] heartbeats; at once when the pool says something new
//! of it, or when a call to one of its services found no connection up and dialed one itself,
//! which the keeper then runs the exchange on. One dial at a time per host, so the phone keeps one
//! connection to it. A keeper ends when its host is removed, or the phone is. From a connection's
//! end until the dial after it fails, the host is being reconnected to: it stands offline only
//! once a dial failed. Each connection to a host is numbered, from 1 for the first: what the phone
//! hears of a host is of the connection it heard it on (`Reach`), so what it heard on one that
//! ended is heard again on the next before the home takes the host's answers again (`home`).
//!
//! A host that proves another key than the pool's was set up again; one that refuses this phone's
//! key with the alert `certificate_revoked` removed it, which the phone believes of any member, as
//! any member may remove one. On the exchange the phone says its own entry, keeping none of the
//! pool's records, and takes in each pool the host sends.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use futures::StreamExt as _;
use koyo_pool_api::convert::{key_bytes, refused};
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_pool_api::{DeviceId, Pool};
use koyo_proto::pool::v1 as pb;
use koyo_proto::pool::v1::pool_service_client::PoolServiceClient;
use koyo_rpc::call::{deadline, required};
use koyo_rpc::channel::Ended;
use koyo_rpc::tls::{self, DialError, Expect};
use parking_lot::Mutex;
use tokio::sync::watch;
use tonic::Streaming;
use tonic::transport::Channel;

use crate::error::PhoneError;
use crate::follows;
use crate::shared::Shared;

/// The longest a keeper waits between dials of a host it can't reach, in heartbeats.
pub const LONGEST_WAIT: u32 = 12;

/// How long a host may take to answer a call that waits on no other device.
const CALL_WITHIN: Duration = Duration::from_secs(10);

/// A connection to a host that is up: the channel every client of the host is made on, and its
/// end. Its clones are the one connection.
#[derive(Clone, Debug)]
pub struct Up {
    pub channel: Channel,
    pub ended: Ended,
    /// Set once the phone lets go of the connection, which ends the exchange on it.
    let_go: Arc<watch::Sender<bool>>,
}

impl Up {
    fn new(channel: Channel, ended: Ended) -> Up {
        Up {
            channel,
            ended,
            let_go: Arc::new(watch::Sender::new(false)),
        }
    }

    /// Whether it is `other`, a clone of the same connection.
    fn is(&self, other: &Up) -> bool {
        Arc::ptr_eq(&self.let_go, &other.let_go)
    }

    /// Lets go of it: the exchange on it ends, and the connection with the last client made on it.
    fn let_go(&self) {
        self.let_go.send_replace(true);
    }

    /// Comes once the connection ended, or the phone let go of it.
    async fn over(&self) {
        let mut let_go = self.let_go.subscribe();
        tokio::select! {
            () = self.ended.clone().wait() => {}
            _ = let_go.wait_for(|gone| *gone) => {}
        }
    }
}

/// How a host of the pool stands from the phone, as far as what's heard of it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Its connection is up: the one numbered so.
    Up(u64),
    /// It's being dialed, for the first time since the phone started or again since its
    /// connection ended, and no dial failed yet.
    Calling,
    /// The last dial of it failed: out of reach, it has said all it will until it's reached.
    Unreached,
}

/// How a host with no connection up went out of the phone's reach, since its last connection or
/// the phone started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Away {
    /// Its connection ended, and its keeper is dialing it again, not yet failing.
    Lost,
    /// The last dial of it failed.
    DialFailed,
}

/// The connections up, and the hosts kept.
#[derive(Default)]
pub struct Connections {
    up: Mutex<HashMap<DeviceId, Up>>,
    /// The number of each host's connection up now or last, from 1 for the first.
    numbers: Mutex<HashMap<DeviceId, u64>>,
    /// The hosts lost or out of reach; none of one never dialed, or whose connection is up.
    away: Mutex<HashMap<DeviceId, Away>>,
    /// The hosts a keeper runs for, each with what wakes it to dial at once.
    kept: Mutex<HashMap<DeviceId, Sender<()>>>,
    /// What each host's dial holds while it runs, so it runs once at a time.
    dialing: Mutex<HashMap<DeviceId, Arc<Mutex<()>>>>,
}

impl Connections {
    /// The connection to `host`, while it's up.
    fn up(&self, host: &DeviceId) -> Option<Up> {
        (self.up.lock().get(host))
            .filter(|up| !up.ended.is_ended())
            .cloned()
    }

    pub fn is_up(&self, host: &DeviceId) -> bool {
        self.up(host).is_some()
    }

    /// Whether `host`'s connection ended and its keeper is dialing it again, not yet failing.
    pub fn is_reconnecting(&self, host: &DeviceId) -> bool {
        self.away.lock().get(host) == Some(&Away::Lost)
    }

    /// How `host` stands from the phone: its connection up, and its number; being dialed; or out
    /// of reach.
    pub fn reach(&self, host: &DeviceId) -> Reach {
        if let Some(number) = self.number_up(host) {
            return Reach::Up(number);
        }
        match self.away.lock().get(host) {
            Some(Away::DialFailed) => Reach::Unreached,
            Some(Away::Lost) | None => Reach::Calling,
        }
    }

    /// The number of `host`'s connection, while it's up.
    pub fn number_up(&self, host: &DeviceId) -> Option<u64> {
        let up = self.up.lock();
        let live = up.get(host).is_some_and(|up| !up.ended.is_ended());
        live.then(|| self.numbers.lock().get(host).copied().unwrap_or_default())
    }

    /// Keeps `up` as the connection to `host`, numbered after the one before it; one it replaces
    /// is let go.
    pub fn register(&self, host: DeviceId, up: Up) {
        self.away.lock().remove(&host);
        let mut kept = self.up.lock();
        *self.numbers.lock().entry(host).or_default() += 1;
        if let Some(replaced) = kept.insert(host, up) {
            replaced.let_go();
        }
    }

    /// A dial of `host` failed: it's out of reach, and no longer being reconnected to. Whether
    /// that changed how it stands.
    fn dial_failed(&self, host: DeviceId) -> bool {
        self.away.lock().insert(host, Away::DialFailed) != Some(Away::DialFailed)
    }

    /// Forgets `up`, `host`'s connection, which ended, if it's still the one kept: the host is
    /// being reconnected to from now. Whether it was.
    fn lost(&self, host: DeviceId, up: &Up) -> bool {
        let mut kept = self.up.lock();
        if !kept.get(&host).is_some_and(|now| now.is(up)) {
            return false;
        }
        kept.remove(&host);
        self.away.lock().insert(host, Away::Lost);
        true
    }

    /// Lets go of the connection to `host`, which isn't being reconnected to any more.
    pub fn close(&self, host: &DeviceId) {
        self.away.lock().remove(host);
        if let Some(up) = self.up.lock().remove(host) {
            up.let_go();
        }
    }

    pub fn close_all(&self) {
        self.away.lock().clear();
        let closing: Vec<Up> = self.up.lock().drain().map(|(_, up)| up).collect();
        for up in closing {
            up.let_go();
        }
    }

    /// The host to ask, and the connection to it: one up to any host but `avoiding`, or to
    /// `avoiding` when it's the only one up.
    pub fn through(&self, avoiding: DeviceId) -> Option<(DeviceId, Up)> {
        let up = self.up.lock();
        let live = |(_, up): &(&DeviceId, &Up)| !up.ended.is_ended();
        (up.iter().filter(live))
            .find(|(host, _)| **host != avoiding)
            .or_else(|| up.get_key_value(&avoiding).filter(live))
            .map(|(host, up)| (*host, up.clone()))
    }

    /// What `host`'s dial holds while it runs.
    fn dialing(&self, host: DeviceId) -> Arc<Mutex<()>> {
        Arc::clone(self.dialing.lock().entry(host).or_default())
    }

    /// Wakes `host`'s keeper to dial at once, or to take the connection up now.
    fn wake(&self, host: &DeviceId) {
        if let Some(wake) = self.kept.lock().get(host) {
            let _ = wake.try_send(());
        }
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
    let up = dial(shared, host, address)?;
    if !shared.enlist(host, &up) {
        up.let_go();
        return Err(PhoneError::UnknownDevice(host));
    }
    log::info!("connection to {host} up");
    shared.connections.wake(&host);
    follows::wake(shared, |followed| followed.host() == host);
    Ok(up)
}

/// Dials `host` at `address`, pinning its key: what the handshake found of it is taken in.
fn dial(shared: &Shared, host: DeviceId, address: SocketAddr) -> Result<Up, PhoneError> {
    let runtime = koyo_rpc::runtime().map_err(|error| PhoneError::Failed(error.to_string()))?;
    let expect = Expect::Key(*host.as_bytes());
    match runtime.block_on(tls::dial(address, &shared.identity, expect)) {
        Ok(dialed) => {
            shared.heard(host, false);
            Ok(Up::new(dialed.channel, dialed.ended))
        }
        Err(DialError::WrongKey { found }) => {
            shared.heard(host, true);
            Err(PhoneError::WrongKey {
                expected: host,
                found: DeviceId::from_bytes(found),
            })
        }
        Err(DialError::Revoked) => {
            shared.removed();
            Err(PhoneError::Refused(removed()))
        }
        Err(error @ (DialError::Unreachable(_) | DialError::Handshake(_))) => {
            Err(PhoneError::Unreachable {
                address,
                detail: error.to_string(),
            })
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
        shared.connections.away.lock().remove(&host);
    }
    on
}

/// Runs the connection to `host` and dials it again, until the host isn't one of the pool;
/// false once the phone stops. A wake that came while the connection was up asked for a dial it
/// already had, so once it ends the keeper waits its heartbeat all the same, unless a call dialed
/// the host meanwhile.
fn run(shared: &Arc<Shared>, host: DeviceId, wake: &Receiver<()>) -> bool {
    let heartbeat = shared.config.heartbeat;
    let mut wait = heartbeat;
    loop {
        if !shared.is_host(host) {
            return true;
        }
        match connect(shared, host) {
            Ok(up) => {
                exchange(shared, host, &up);
                if up.ended.is_ended() && shared.connections.lost(host, &up) {
                    log::info!("connection to {host} down");
                    shared.feed.changed();
                }
                wait = heartbeat;
                let dialed = (shared.connections.up(&host)).is_some_and(|now| !now.is(&up));
                if dialed {
                    continue;
                }
                wake.try_iter().for_each(drop);
                if !shared.pause(heartbeat, wake) {
                    return false;
                }
            }
            Err(error) => {
                log::debug!("couldn't reach {host}: {error}");
                if shared.connections.dial_failed(host) {
                    shared.feed.changed();
                }
                if !shared.pause(wait, wake) {
                    return false;
                }
                wait = (wait * 2).min(heartbeat * LONGEST_WAIT);
            }
        }
    }
}

/// Runs the exchange with `host` on `up` until it ends, the connection ends or the phone lets go
/// of it: this phone's entry first, then each pool the host sends taken in.
fn exchange(shared: &Arc<Shared>, host: DeviceId, up: &Up) {
    let runtime = match koyo_rpc::runtime() {
        Ok(runtime) => runtime,
        Err(error) => {
            log::error!("no runtime to exchange the pool with {host} on: {error}");
            return;
        }
    };
    let opening = pb::ExchangeRequest {
        kind: Some(pb::exchange_request::Kind::Opening(pb::Opening {
            pool: Some(shared.own_pool().into()),
            keeps_records: false,
        })),
    };
    let requests =
        futures::stream::once(std::future::ready(opening)).chain(futures::stream::pending());
    let mut client = PoolServiceClient::new(up.channel.clone());
    let opened = runtime.block_on(async {
        tokio::select! {
            opened = client.exchange(requests) => Some(opened),
            () = up.over() => None,
        }
    });
    let mut answers: Streaming<pb::ExchangeResponse> = match opened {
        Some(Ok(answers)) => answers.into_inner(),
        Some(Err(status)) => {
            log::info!("{host} didn't take the exchange: {}", status.message());
            return;
        }
        None => return,
    };
    loop {
        let heard = runtime.block_on(async {
            tokio::select! {
                heard = answers.message() => Some(heard),
                () = up.over() => None,
            }
        });
        match heard {
            Some(Ok(Some(answer))) => take(shared, host, answer),
            Some(Ok(None)) | None => return,
            Some(Err(status)) => {
                log::info!("the exchange with {host} ended: {}", status.message());
                return;
            }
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
    let runtime = koyo_rpc::runtime().map_err(|error| PhoneError::Failed(error.to_string()))?;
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
