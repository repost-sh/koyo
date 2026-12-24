//! The phone's connections to the pool's hosts: the one up to each, by its number, and how each
//! host with none went out of the phone's reach.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use koyo_pool_api::DeviceId;
use koyo_rpc::channel::Ended;
use parking_lot::Mutex;
use tokio::sync::watch;
use tonic::transport::Channel;

/// A connection to a host that is up: the channel every client of the host is made on, and its
/// end. Its clones are the one connection.
#[derive(Clone, Debug)]
pub struct Up {
    pub channel: Channel,
    pub ended: Ended,
}

impl Up {
    /// Whether it is `other`, a clone of the same connection.
    pub(super) fn is(&self, other: &Up) -> bool {
        self.ended.is(&other.ended)
    }

    /// Lets go of it: it ends now, with the exchange and every client made on it.
    pub(super) fn let_go(&self) {
        self.ended.hang_up();
    }
}

/// How a host of the pool stands from the phone, as far as what's heard of it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// Its connection is up: the one numbered so.
    Up(u64),
    /// It's being dialed, for the first time since the phone started and no dial failed yet, or
    /// again since its connection ended.
    Calling,
    /// The last dial of it failed, or its connection fell silent: out of reach, it has said all it
    /// will until it's reached.
    Unreached,
}

/// The connection to a host, or how it went out of the phone's reach.
#[derive(Default)]
enum Stands {
    /// None was made yet, and no dial of it failed.
    #[default]
    Undialed,
    /// Its last one, up unless it ended just now.
    On(Up),
    /// Its connection ended then, and its keeper is dialing it again.
    Lost(Instant),
    /// Nothing of it answers: its connection fell silent, or the last dial of it failed, long enough
    /// after its connection ended if it had one.
    Unanswering,
}

/// A host as the phone dials it.
#[derive(Default)]
struct Host {
    stands: Stands,
    /// The number of its connection up now or last, from 1 for the first.
    number: u64,
}

impl Host {
    /// Its connection, while it's up.
    fn up(&self) -> Option<&Up> {
        match &self.stands {
            Stands::On(up) if !up.ended.is_ended() => Some(up),
            _ => None,
        }
    }

    /// Lets go of its connection, if it has one, for `stands` in its place.
    fn stand(&mut self, stands: Stands) {
        if let Stands::On(up) = std::mem::replace(&mut self.stands, stands) {
            up.let_go();
        }
    }
}

/// The connections up, and the hosts kept.
#[derive(Default)]
pub struct Connections {
    hosts: Mutex<HashMap<DeviceId, Host>>,
    /// The hosts a keeper runs for, each with what wakes it to dial at once.
    pub(super) kept: Mutex<HashMap<DeviceId, Sender<()>>>,
    /// What each host's dial holds while it runs, so it runs once at a time.
    dialing: Mutex<HashMap<DeviceId, Arc<Mutex<()>>>>,
    /// Says that the hosts are to be reached again ([`super::reach::reconnect`]).
    pub(super) again: watch::Sender<()>,
}

impl Connections {
    /// The connection to `host`, while it's up.
    pub(super) fn up(&self, host: &DeviceId) -> Option<Up> {
        self.hosts.lock().get(host)?.up().cloned()
    }

    pub fn is_up(&self, host: &DeviceId) -> bool {
        self.number_up(host).is_some()
    }

    /// How `host` stands from the phone: its connection up, and its number; being dialed; or out
    /// of reach.
    pub fn reach(&self, host: &DeviceId) -> Reach {
        let hosts = self.hosts.lock();
        let Some(host) = hosts.get(host) else {
            return Reach::Calling;
        };
        match host.stands {
            Stands::On(_) if host.up().is_some() => Reach::Up(host.number),
            Stands::Undialed | Stands::On(_) | Stands::Lost(_) => Reach::Calling,
            Stands::Unanswering => Reach::Unreached,
        }
    }

    /// The number of `host`'s connection, while it's up.
    pub fn number_up(&self, host: &DeviceId) -> Option<u64> {
        match self.reach(host) {
            Reach::Up(number) => Some(number),
            Reach::Calling | Reach::Unreached => None,
        }
    }

    /// Whether another connection to `host` is up than the one numbered `on`.
    pub fn replaced(&self, host: &DeviceId, on: Option<u64>) -> bool {
        self.number_up(host).is_some_and(|now| Some(now) != on)
    }

    /// Keeps `up` as the connection to `host`, numbered after the one before it; one it replaces
    /// is let go.
    pub fn register(&self, host: DeviceId, up: Up) {
        let mut hosts = self.hosts.lock();
        let host = hosts.entry(host).or_default();
        host.number += 1;
        host.stand(Stands::On(up));
    }

    /// A dial of `host` failed: it's out of reach, unless its connection ended less than `lately`
    /// ago, while it's still being reconnected to, or another dial reached it meanwhile. Whether that
    /// changed how it stands.
    pub(super) fn dial_failed(&self, host: DeviceId, lately: Duration) -> bool {
        let mut hosts = self.hosts.lock();
        let host = hosts.entry(host).or_default();
        let stays = match host.stands {
            Stands::Unanswering => true,
            Stands::Lost(since) => since.elapsed() < lately,
            Stands::On(_) => host.up().is_some(),
            Stands::Undialed => false,
        };
        if !stays {
            host.stand(Stands::Unanswering);
        }
        !stays
    }

    /// Forgets `up`, `host`'s connection, which ended, if it's still the one kept: the host is
    /// being reconnected to from now, or out of reach if the connection ended by falling silent, as
    /// that took long enough to tell. Whether it was.
    pub(super) fn lost(&self, host: DeviceId, up: &Up) -> bool {
        let mut hosts = self.hosts.lock();
        let host = hosts.entry(host).or_default();
        if !matches!(&host.stands, Stands::On(now) if now.is(up)) {
            return false;
        }
        host.stand(if up.ended.fell_silent() {
            Stands::Unanswering
        } else {
            Stands::Lost(Instant::now())
        });
        true
    }

    /// Lets go of the connection to `host`, if one is up, which isn't dialed any more.
    pub fn close(&self, host: &DeviceId) {
        if let Some(host) = self.hosts.lock().get_mut(host) {
            host.stand(Stands::Undialed);
        }
    }

    pub fn close_all(&self) {
        for host in self.hosts.lock().values_mut() {
            host.stand(Stands::Undialed);
        }
    }

    /// The host to ask, and the connection to it: one up to any host but `avoiding`, or to
    /// `avoiding` when it's the only one up.
    pub fn through(&self, avoiding: DeviceId) -> Option<(DeviceId, Up)> {
        let hosts = self.hosts.lock();
        let mut up: Vec<_> = (hosts.iter())
            .filter_map(|(host, it)| Some((*host, it.up()?.clone())))
            .collect();
        let at = up.iter().position(|(host, _)| *host != avoiding);
        (!up.is_empty()).then(|| up.swap_remove(at.unwrap_or(0)))
    }

    /// What `host`'s dial holds while it runs.
    pub(super) fn dialing(&self, host: DeviceId) -> Arc<Mutex<()>> {
        Arc::clone(self.dialing.lock().entry(host).or_default())
    }

    /// Wakes `host`'s keeper to dial at once, or to take the connection up now.
    pub(super) fn wake(&self, host: &DeviceId) {
        if let Some(wake) = self.kept.lock().get(host) {
            let _ = wake.try_send(());
        }
    }
}
