//! Control connections (`docs/remote.md` 5.3): one to each host of the pool the phone can reach.
//! Each host has a keeper, a thread that calls it, runs the connection while it is up, and calls
//! again once it ends: after one heartbeat, and after twice as long each time the host can't be
//! reached, up to [`LONGEST_WAIT`] heartbeats; at once when the pool says something new of it.
//! A keeper ends when its host is removed, or the phone is. From a connection's end until the
//! call after it fails, the host is being reconnected to (10.5): it stands offline only once a
//! call failed.
//!
//! On a connection the host sends its whole pool first, then each change, and beats; the phone
//! beats every heartbeat, asks its requests and reads their answers. The phone keeps none of the
//! pool's records and says so as it calls, so the host sends it none. A host heard from not once
//! in [`SILENT_BEATS`] heartbeats is gone, and its connection closed.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded};
use koyo_gateway_wire::framing::{self, FrameError};
use koyo_gateway_wire::{Ask, AskRefused, ControlMessage, DeviceId, Intent, Pool, SILENT_BEATS};
use parking_lot::Mutex;

use crate::calls;
use crate::error::PhoneError;
use crate::lists;
use crate::shared::Shared;

/// The longest a keeper waits between calls to a host it can't reach, in heartbeats.
pub const LONGEST_WAIT: u32 = 12;

/// A control connection that is up.
pub struct Link {
    /// The stream's writing half: a beat and a request are each one frame, written whole.
    writer: Mutex<TcpStream>,
    /// The stream again, to close it while a write waits.
    closer: TcpStream,
    /// The requests asked on it and not answered yet, each with where its answer goes.
    asks: Mutex<HashMap<u32, Sender<Result<Pool, AskRefused>>>>,
}

impl Link {
    /// The link over `stream`, on which a read or a write that makes no progress for `silence`
    /// fails.
    fn over(stream: &TcpStream, silence: Duration) -> io::Result<Link> {
        stream.set_read_timeout(Some(silence))?;
        stream.set_write_timeout(Some(silence))?;
        Ok(Link {
            writer: Mutex::new(stream.try_clone()?),
            closer: stream.try_clone()?,
            asks: Mutex::default(),
        })
    }

    /// Writes `message`; a link it can't be written to is closed.
    fn send(&self, message: &ControlMessage) -> bool {
        let written = framing::write(&*self.writer.lock(), message);
        if let Err(error) = &written {
            log::info!("closing a control connection: {error}");
            self.close();
        }
        written.is_ok()
    }

    /// Ends the connection: its reader sees it end, and every request waiting on it is let go.
    fn close(&self) {
        let _ = self.closer.shutdown(Shutdown::Both);
        self.asks.lock().clear();
    }

    fn answered(&self, id: u32, answer: Result<Pool, AskRefused>) {
        if let Some(waiting) = self.asks.lock().remove(&id) {
            let _ = waiting.send(answer);
        }
    }
}

/// The control connections up, and the hosts kept.
#[derive(Default)]
pub struct Links {
    up: Mutex<HashMap<DeviceId, Arc<Link>>>,
    /// The hosts a keeper runs for, each with what wakes it to call at once.
    kept: Mutex<HashMap<DeviceId, Sender<()>>>,
    /// The hosts whose connection ended and whose keeper hasn't yet failed to call them again.
    reconnecting: Mutex<HashSet<DeviceId>>,
    next_ask: AtomicU32,
}

impl Links {
    pub fn is_up(&self, host: &DeviceId) -> bool {
        self.up.lock().contains_key(host)
    }

    /// Whether `host`'s connection ended and its keeper is calling it again, not yet failing.
    pub fn is_reconnecting(&self, host: &DeviceId) -> bool {
        self.reconnecting.lock().contains(host)
    }

    /// Keeps `link` as the one to `host`; one it replaces is closed.
    pub fn register(&self, host: DeviceId, link: Arc<Link>) {
        self.reconnecting.lock().remove(&host);
        if let Some(replaced) = self.up.lock().insert(host, link) {
            replaced.close();
        }
    }

    /// Whether `host` was being reconnected to, which it is no longer: a call to it failed, or
    /// it's no host of the pool any more.
    fn stop_reconnecting(&self, host: &DeviceId) -> bool {
        self.reconnecting.lock().remove(host)
    }

    /// Forgets `link` to `host`, if it is still the one up.
    fn forget(&self, host: &DeviceId, link: &Arc<Link>) {
        let mut up = self.up.lock();
        if up.get(host).is_some_and(|kept| Arc::ptr_eq(kept, link)) {
            up.remove(host);
        }
    }

    pub fn close(&self, host: &DeviceId) {
        self.reconnecting.lock().remove(host);
        if let Some(link) = self.up.lock().remove(host) {
            link.close();
        }
    }

    pub fn close_all(&self) {
        self.reconnecting.lock().clear();
        let closing: Vec<Arc<Link>> = self.up.lock().drain().map(|(_, link)| link).collect();
        for link in closing {
            link.close();
        }
    }

    /// The host to ask, and the link to it: one to any host but `avoiding`, or to `avoiding`
    /// when it's the only one up.
    pub fn through(&self, avoiding: DeviceId) -> Option<(DeviceId, Arc<Link>)> {
        let up = self.up.lock();
        up.iter()
            .find(|(host, _)| **host != avoiding)
            .or_else(|| up.get_key_value(&avoiding))
            .map(|(host, link)| (*host, Arc::clone(link)))
    }

    fn beat_all(&self) {
        let links: Vec<Arc<Link>> = self.up.lock().values().map(Arc::clone).collect();
        for link in links {
            link.send(&ControlMessage::Beat);
        }
    }
}

/// Keeps a control connection to `host`, starting with `first` if a call already opened one: a
/// keeper starts, or the one running is woken to call at once.
pub fn keep(shared: &Arc<Shared>, host: DeviceId, first: Option<TcpStream>) {
    let mut kept = shared.links.kept.lock();
    if let Some(wake) = kept.get(&host) {
        let _ = wake.try_send(());
        return;
    }
    let (wake, woken) = bounded(1);
    kept.insert(host, wake);
    drop(kept);
    let keeping = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("phone-link".into())
        .spawn(move || {
            let mut first = first;
            while run(&keeping, host, first.take(), &woken) && goes_on(&keeping, host) {}
        });
    if let Err(error) = spawned {
        log::error!("couldn't start keeping a connection to {host}: {error}");
        shared.links.kept.lock().remove(&host);
    }
}

/// Whether the keeper of `host` goes on, its host still a host of the pool and the phone not
/// stopped; decided under the keepers' lock, so a keeper ends only where [`keep`] would start a
/// new one.
fn goes_on(shared: &Shared, host: DeviceId) -> bool {
    let mut kept = shared.links.kept.lock();
    let on = !shared.is_stopped() && shared.is_host(host);
    if !on {
        kept.remove(&host);
        shared.links.stop_reconnecting(&host);
    }
    on
}

/// Runs the connection to `host`, `first` or one it calls, then waits to call again, until the
/// host isn't one of the pool; false once the phone stops. A wake that came while the connection
/// was up asked for a call it already had, so once it ends the keeper waits its heartbeat all
/// the same.
fn run(
    shared: &Arc<Shared>,
    host: DeviceId,
    first: Option<TcpStream>,
    wake: &Receiver<()>,
) -> bool {
    let heartbeat = shared.config.heartbeat;
    let mut wait = heartbeat;
    let mut first = first;
    loop {
        let opened = match first.take() {
            Some(stream) => Ok(stream),
            None if shared.is_host(host) => {
                calls::reach(shared, host, Intent::Control { keeps_records: false })
            }
            None => return true,
        };
        match opened {
            Ok(stream) => {
                serve(shared, host, &stream);
                wake.try_iter().for_each(drop);
                wait = heartbeat;
                if !shared.pause(wait, wake) {
                    return false;
                }
            }
            Err(error) => {
                log::debug!("couldn't reach {host}: {error}");
                if shared.links.stop_reconnecting(&host) {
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

/// Runs the control connection to `host` until it ends or falls silent.
fn serve(shared: &Arc<Shared>, host: DeviceId, stream: &TcpStream) {
    let link = match Link::over(stream, shared.config.heartbeat * SILENT_BEATS) {
        Ok(link) => Arc::new(link),
        Err(error) => {
            log::warn!("control connection to {host}: {error}");
            return;
        }
    };
    if !shared.enlist(host, &link) {
        link.close();
        return;
    }
    log::info!("control connection to {host} up");
    lists::resume(shared, host);
    listen(shared, host, stream, &link);
    shared.links.forget(&host, &link);
    shared.links.reconnecting.lock().insert(host);
    link.close();
    shared.feed.changed();
    log::info!("control connection to {host} down");
}

/// Takes in what the host sends until it ends or falls silent.
fn listen(shared: &Arc<Shared>, host: DeviceId, stream: &TcpStream, link: &Link) {
    loop {
        match framing::read::<ControlMessage>(stream) {
            Ok(ControlMessage::Merge(pool)) => shared.merge(&pool),
            Ok(ControlMessage::Beat | ControlMessage::Records(_)) => {}
            Ok(ControlMessage::Answer { id, answer }) => link.answered(id, answer),
            Ok(ControlMessage::Ask { id, .. }) => {
                log::debug!("{host} asked {id} of a phone, which answers nothing");
            }
            Err(error) if error.is_timeout() => {
                log::warn!("{host} missed the heartbeat: closing its connection");
                return;
            }
            Err(FrameError::Closed) => return,
            Err(error) => {
                log::warn!("control connection to {host}: {error}");
                return;
            }
        }
    }
}

/// Asks `ask` over `link` and waits for its answer: the pool as it is now.
pub fn ask(shared: &Shared, link: &Link, ask: Ask) -> Result<Pool, PhoneError> {
    let id = shared.links.next_ask.fetch_add(1, Ordering::Relaxed);
    let (answered, answer) = bounded(1);
    link.asks.lock().insert(id, answered);
    if !link.send(&ControlMessage::Ask { id, ask }) {
        return Err(PhoneError::NoAnswer);
    }
    let got = answer.recv_timeout(shared.config.heartbeat * SILENT_BEATS);
    link.asks.lock().remove(&id);
    match got {
        Ok(Ok(pool)) => Ok(pool),
        Ok(Err(refused)) => Err(PhoneError::Asked(refused)),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
            Err(PhoneError::NoAnswer)
        }
    }
}

/// Beats on every control connection each heartbeat until the phone stops.
pub fn beat(shared: &Shared) {
    while let Err(RecvTimeoutError::Timeout) = shared.stop.recv_timeout(shared.config.heartbeat) {
        shared.links.beat_all();
    }
}
