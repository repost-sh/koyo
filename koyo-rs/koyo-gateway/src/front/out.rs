//! The gateway's own connections to the pool's hosts (DESIGN 1.5): for each member with an
//! address but this device, one TLS connection, pinned to the member's key, kept by a keeper on
//! the gRPC runtime while the gateway listens. It runs `PoolService.Exchange` on it (`served::
//! exchange`), and carries every call a process here makes of that host (`hosts`). When it ends,
//! the keeper dials again on the backoff curve, and at once when the pool says something new of
//! the member; when the member leaves the pool, or its address goes, the keeper stops.
//!
//! A host that proves another key is said as `WRONG_KEY`, with the key it proved, until it proves
//! the member's again; one that refuses this device's key with `certificate_revoked` removed this
//! device, which any member may, and is believed. A gateway on no network calls no one.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use koyo_daemon::backoff::Backoff;
use koyo_gateway_control::DeviceId;
use koyo_pool_api::failure::{ErrorCode, Failure};
use koyo_rpc::tls::{self, CONNECT_WITHIN, DialError, Expect, HANDSHAKE_WITHIN};
use parking_lot::Mutex;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use tonic::transport::Channel;

use crate::gateway::Gateway;
use crate::served::exchange;

/// The waits between calls to a host while they fail, and after a connection to it ended.
const AGAIN: Backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(60));

/// The connection to one host, as its keeper keeps it.
#[derive(Clone, Default)]
struct Link {
    /// How many calls the keeper made: a caller waiting for the next one's outcome waits for this
    /// to grow.
    calls: u64,
    /// The connection up, and the address it was made to.
    up: Option<(Channel, SocketAddr)>,
    /// Why the last call failed, while the connection is down.
    failed: Option<Failure>,
}

/// What a host's keeper and its callers share.
struct Shared {
    link: watch::Sender<Link>,
    /// Wakes the keeper from its wait, to call at once.
    nudge: Notify,
}

impl Default for Shared {
    fn default() -> Shared {
        Shared {
            link: watch::Sender::new(Link::default()),
            nudge: Notify::new(),
        }
    }
}

/// A host's keeper.
struct Keeper {
    shared: Arc<Shared>,
    task: JoinHandle<()>,
}

/// The connections to the pool's hosts, by host.
#[derive(Default)]
pub struct Out {
    keepers: Mutex<HashMap<DeviceId, Keeper>>,
}

impl Out {
    /// Keeps a connection to each of `hosts`, members with an address, that has no keeper yet,
    /// and calls at once each whose connection is down: the pool said something new of them. A
    /// gateway that doesn't listen calls no one.
    pub fn keep(gateway: &Arc<Gateway>, hosts: &[DeviceId]) {
        if !gateway.is_listening() {
            return;
        }
        let runtime = match koyo_rpc::runtime() {
            Ok(runtime) => runtime,
            Err(error) => return log::error!("couldn't call the pool's hosts: {error}"),
        };
        let me = gateway.device();
        let mut keepers = gateway.out.keepers.lock();
        for host in hosts.iter().filter(|host| **host != me) {
            if let Some(keeper) = keepers
                .get(host)
                .filter(|keeper| !keeper.task.is_finished())
            {
                keeper.shared.nudge.notify_one();
                continue;
            }
            let shared = Arc::new(Shared::default());
            let task = runtime.spawn(keep(Arc::clone(gateway), *host, Arc::clone(&shared)));
            keepers.insert(*host, Keeper { shared, task });
        }
    }

    /// Keeps a connection to every host of the pool, as [`Out::keep`] does.
    pub fn keep_all(gateway: &Arc<Gateway>) {
        let hosts: Vec<DeviceId> = (gateway.pool().members())
            .filter(|(_, entry)| entry.address().is_some())
            .map(|(device, _)| *device)
            .collect();
        Out::keep(gateway, &hosts);
    }

    /// Stops keeping a connection to `host`, removed from the pool: the one up closes.
    pub fn forget(&self, host: &DeviceId) {
        if let Some(keeper) = self.keepers.lock().remove(host) {
            keeper.task.abort();
        }
    }

    /// Stops keeping every connection.
    pub fn stop(&self) {
        for (_, keeper) in self.keepers.lock().drain() {
            keeper.task.abort();
        }
    }

    /// Whether this gateway's connection to `host` is up.
    pub fn is_up(&self, host: &DeviceId) -> bool {
        (self.keepers.lock().get(host))
            .is_some_and(|keeper| keeper.shared.link.borrow().up.is_some())
    }

    /// The connection to `host`, and the address it was made to: the one up, or the one the
    /// keeper makes now, called at once. Refused as a host that isn't a member, has no address,
    /// can't be reached or proved another key is.
    pub async fn channel(
        &self,
        gateway: &Arc<Gateway>,
        host: DeviceId,
    ) -> Result<(Channel, SocketAddr), Failure> {
        if gateway.network.is_none() {
            return Err(Failure::new(ErrorCode::Off, "Remote access is off here."));
        }
        if !gateway.is_member(&host) {
            let unknown = format!("No device {host} in the pool.");
            return Err(Failure::new(ErrorCode::UnknownDevice, unknown));
        }
        if gateway.address_of(&host).is_none() {
            let phone = format!("{host} isn't a host: it listens nowhere.");
            return Err(Failure::new(ErrorCode::NotAHost, phone));
        }
        if !gateway.is_listening() {
            return Err(Failure::new(
                ErrorCode::NoNetwork,
                "Tailscale isn't running here.",
            ));
        }
        Out::keep(gateway, &[host]);
        let keeper = (self.keepers.lock().get(&host)).map(|keeper| Arc::clone(&keeper.shared));
        let keeper = keeper
            .ok_or_else(|| Failure::new(ErrorCode::Internal, "No call to that host is kept."))?;
        let mut link = keeper.link.subscribe();
        let calls = {
            let now = link.borrow_and_update();
            if let Some(up) = &now.up {
                return Ok(up.clone());
            }
            now.calls
        };
        keeper.nudge.notify_one();
        let called = tokio::time::timeout(
            CONNECT_WITHIN + HANDSHAKE_WITHIN,
            link.wait_for(|link| link.up.is_some() || link.calls > calls),
        )
        .await;
        let unreached = || Failure::new(ErrorCode::Internal, "The call to that host never ended.");
        let called = called
            .map_err(|_late| unreached())?
            .map_err(|_gone| unreached())?;
        match (&called.up, &called.failed) {
            (Some(up), _) => Ok(up.clone()),
            (None, Some(failed)) => Err(failed.clone()),
            (None, None) => Err(unreached()),
        }
    }
}

/// Keeps the connection to `host` while it's a member with an address: calls it, runs the
/// exchange on the connection until it ends, and calls again after a wait on the backoff curve,
/// or at once when nudged.
async fn keep(gateway: Arc<Gateway>, host: DeviceId, kept: Arc<Shared>) {
    let mut backoff = AGAIN;
    while let Some(address) = gateway.address_of(&host) {
        match tls::dial(address, &gateway.identity, Expect::Key(*host.as_bytes())).await {
            Ok(dialed) => {
                backoff.reset();
                kept.link.send_modify(|link| {
                    link.calls += 1;
                    link.up = Some((dialed.channel.clone(), address));
                    link.failed = None;
                });
                gateway.feed.changed();
                log::info!("connected to {host} at {address}");
                exchange::call(&gateway, host, dialed.channel, dialed.ended).await;
                log::info!("the connection to {host} ended");
                kept.link.send_modify(|link| link.up = None);
                gateway.feed.changed();
            }
            Err(DialError::Revoked) => {
                log::warn!("{host} refused this device's key as removed from the pool");
                let removing = Arc::clone(&gateway);
                let _ = tokio::task::spawn_blocking(move || removing.removed_self()).await;
                return;
            }
            Err(error) => {
                log::debug!("couldn't reach {host} at {address}: {error}");
                let failed = failure(address, &error);
                kept.link.send_modify(|link| {
                    link.calls += 1;
                    link.failed = Some(failed);
                });
            }
        }
        let wait = backoff.next_wait();
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = kept.nudge.notified() => {}
        }
    }
}

/// What a call to the host at `address` that failed with `error` says.
fn failure(address: SocketAddr, error: &DialError) -> Failure {
    match error {
        DialError::WrongKey { found } => Failure::new(
            ErrorCode::WrongKey {
                found: DeviceId::from_bytes(*found),
            },
            "The host at that member's address proved another key: it was set up again.",
        ),
        DialError::Unreachable(_) | DialError::Handshake(_) | DialError::Revoked => Failure::new(
            ErrorCode::Unreachable { address },
            format!("Can't reach {address}: {error}"),
        ),
    }
}
