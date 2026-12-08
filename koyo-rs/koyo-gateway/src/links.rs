//! Control connections (`docs/remote.md` 5.3): one per pair of devices, kept open while the two
//! are in touch. Each opens with the sender's whole pool, then, where the caller keeps the pool's
//! records (`docs/hosts.md` 5.2), as a gateway does and a phone doesn't, its whole set of them;
//! then carries each change to either as it happens, a beat every heartbeat both ways, and a
//! phone's requests. A link whose caller keeps no records carries none: the gateway sends it
//! none and lets go any that come on it, so a phone is handed none of the secrets among them
//! and is never asked for contents. A peer that sends nothing
//! for three heartbeats (`SILENT_BEATS`) is gone, and its service connections are closed with
//! it. A merge this gateway can't take, its pool full or the change not saved, closes the
//! connection it came on, as do records it can't save.
//!
//! What goes out on a connection is queued for its own writer (`outbound`), so no peer that
//! stops reading holds up the heartbeat, a change, or an answer to anyone else.
//!
//! Which connection is a pair's link is decided at each end by what both ends read alike in
//! the hellos, so both keep the same one, and the peer never counts as dropped while one is going
//! to stay. One rule, of which a first join, two gateways calling each other at once, and a
//! member joining again while connected are cases:
//!
//! - A connection may be the link when it was called to be one: a member's call, or the call
//!   whose code made its caller a member. A member that presents a code is joining a pool it is
//!   in, as both ends read in the hello, the call having presented a code and been admitted as a
//!   member's: its call has its verdict and ends, and the link, up or not, is as it was. Its
//!   caller then calls the hosts it has no link to, as it does whenever it has none
//!   (`dialer::join`).
//! - Of two connections to one peer that may be the link, the one called by the lower key stays;
//!   of one caller's two, the later, since a gateway has one call out to a peer at a time.
//! - The gateway that answers a call keeps the connection before it gives its verdict, so a
//!   caller that keeps it, and closes the other, finds it kept at both ends. A call it doesn't
//!   keep has its verdict all the same, and ends after it.
//! - A gateway that is calling a peer whose own connection ends, its call being the one that
//!   would stay, holds that connection as up until the call settles: kept, it replaces it;
//!   failed, the peer is dropped then. So when the peer kept this gateway's call first and
//!   closed the other, this gateway's count of the peer never falls in between.

use std::collections::{HashMap, HashSet};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::records::PAGE;
use koyo_gateway_control::{ControlMessage, DeviceId, Record, SILENT_BEATS};
use parking_lot::Mutex;

use crate::gateway::Gateway;
use crate::outbound::{Frame, Outbound, Writer};

pub struct Link {
    id: u64,
    /// Who called: of two links to one peer, the lower caller's stays.
    dialer: DeviceId,
    /// Whether the peer keeps the pool's records, which go on this link only then.
    keeps_records: bool,
    out: Arc<Outbound>,
    /// It ended while this gateway's call to the peer, which would replace it, was out: it
    /// counts as up until the call settles.
    ended: bool,
}

/// The control connections up, and the calls out, by peer.
#[derive(Default)]
pub struct Links {
    peers: Mutex<Peers>,
    next: AtomicU64,
}

#[derive(Default)]
struct Peers {
    up: HashMap<DeviceId, Link>,
    /// The hosts being called, from the call until the control connection it opens ends.
    dialing: HashSet<DeviceId>,
}

impl Links {
    pub fn is_up(&self, peer: &DeviceId) -> bool {
        self.peers.lock().up.contains_key(peer)
    }

    /// Keeps `link` to `peer` unless the one up, still running, was called by a lower key; the
    /// link it replaces is closed. False when `link` isn't kept.
    pub fn register(&self, peer: DeviceId, link: Link) -> bool {
        let mut peers = self.peers.lock();
        if let Some(kept) = peers.up.get(&peer)
            && !kept.ended
            && kept.dialer < link.dialer
        {
            return false;
        }
        if let Some(replaced) = peers.up.insert(peer, link) {
            replaced.out.close();
        }
        true
    }

    /// Lets link `id` to `peer` go, if it is still the one up: at once, unless this gateway,
    /// `me`, is calling `peer` and its call would replace the link, when it stays up until the
    /// call settles ([`Links::done_dialing`]). True when the peer is dropped.
    fn forget(&self, peer: &DeviceId, id: u64, me: DeviceId) -> bool {
        let mut peers = self.peers.lock();
        let calling = peers.dialing.contains(peer);
        let Some(link) = peers.up.get_mut(peer).filter(|link| link.id == id) else {
            return false;
        };
        if calling && me < link.dialer {
            link.ended = true;
            return false;
        }
        peers.up.remove(peer);
        true
    }

    /// Closes the link to `peer`.
    pub fn close(&self, peer: &DeviceId) {
        if let Some(link) = self.peers.lock().up.remove(peer) {
            link.out.close();
        }
    }

    /// Queues `message` on every link but the one to `except`.
    pub fn send_all(&self, message: &ControlMessage, except: Option<DeviceId>) {
        if let Some(frame) = encoded(message) {
            self.send_where(&[frame], |peer, _| Some(*peer) != except);
        }
    }

    /// Queues `records`, a page at a time, on every link whose peer keeps the pool's records
    /// but the one to `except`.
    pub fn send_records(&self, records: &[Record], except: Option<DeviceId>) {
        let frames: Vec<Frame> = pages(records).collect();
        self.send_where(&frames, |peer, link| {
            link.keeps_records && Some(*peer) != except
        });
    }

    /// Queues `frames`, in order, on every link `to` picks.
    fn send_where(&self, frames: &[Frame], to: impl Fn(&DeviceId, &Link) -> bool) {
        let outs: Vec<Arc<Outbound>> = self
            .peers
            .lock()
            .up
            .iter()
            .filter(|(peer, link)| to(peer, link))
            .map(|(_, link)| Arc::clone(&link.out))
            .collect();
        for out in outs {
            for frame in frames {
                out.send(frame);
            }
        }
    }

    /// Marks `host` as being called, from the call until the control connection it opens ends;
    /// false when it already is. One gateway has one call out to a host at a time.
    pub fn start_dialing(&self, host: DeviceId) -> bool {
        self.peers.lock().dialing.insert(host)
    }

    /// The call to `host` is over; a link to it that ended while the call was out goes now,
    /// if the call didn't replace it. True when the peer is dropped.
    pub fn done_dialing(&self, host: DeviceId) -> bool {
        let mut peers = self.peers.lock();
        peers.dialing.remove(&host);
        let ended = peers.up.get(&host).is_some_and(|link| link.ended);
        if ended {
            peers.up.remove(&host);
        }
        ended
    }
}

/// `message` as a frame; `None`, logged, when it won't go in one.
fn encoded(message: &ControlMessage) -> Option<Frame> {
    match framing::encode(message) {
        Ok(frame) => Some(Frame::from(frame)),
        Err(error) => {
            log::error!("a control message didn't go in a frame: {error}");
            None
        }
    }
}

/// A control connection whose hello is done.
pub struct Opened {
    pub peer: DeviceId,
    pub dialer: DeviceId,
    /// Whether the peer keeps the pool's records: what its call said, or, the peer having
    /// answered this gateway's call, a gateway, yes.
    pub keeps_records: bool,
    pub stream: TcpStream,
}

/// A control connection kept as the link to its peer, its writer not started yet: what is
/// sent on it meanwhile waits in its queue.
pub struct Kept {
    peer: DeviceId,
    id: u64,
    keeps_records: bool,
    out: Arc<Outbound>,
    writer: Writer,
    stream: TcpStream,
}

/// Runs the control connection until it ends: kept, then run.
pub fn serve(gateway: &Arc<Gateway>, opened: Opened) {
    if let Some(kept) = keep(gateway, opened) {
        run(gateway, kept);
    }
}

/// Keeps the connection as the link to its peer, while the peer is a member and no link called
/// by a lower key is up. Kept, it counts as up from now on; `None` when it isn't, the
/// connection left to whoever holds it, to answer the call first or to let it go.
pub fn keep(gateway: &Arc<Gateway>, opened: Opened) -> Option<Kept> {
    let Opened {
        peer,
        dialer,
        keeps_records,
        stream,
    } = opened;
    let (out, writer) = match stream.try_clone() {
        Ok(writing) => Outbound::new(writing, peer),
        Err(error) => {
            log::warn!("control connection to {peer}: {error}");
            return None;
        }
    };
    let out = Arc::new(out);
    let id = gateway.links.next.fetch_add(1, Ordering::Relaxed);
    let link = Link {
        id,
        dialer,
        keeps_records,
        out: Arc::clone(&out),
        ended: false,
    };
    if !gateway.enlist_link(peer, link) {
        return None;
    }
    Some(Kept {
        peer,
        id,
        keeps_records,
        out,
        writer,
        stream,
    })
}

/// Runs a kept link until it ends: its writer starts, its pool and, if the peer keeps them, its
/// records go first, and what the peer sends is taken in.
pub fn run(gateway: &Arc<Gateway>, kept: Kept) {
    let Kept {
        peer,
        id,
        keeps_records,
        out,
        writer,
        stream,
    } = kept;
    let silence = gateway.config.heartbeat * SILENT_BEATS;
    let timed = stream
        .set_read_timeout(Some(silence))
        .and_then(|()| stream.set_write_timeout(Some(silence)));
    log::info!("control connection to {peer} up");
    match timed.and_then(|()| writer.start(opening(gateway, keeps_records))) {
        Ok(()) => listen(gateway, &stream, &out, peer, keeps_records),
        Err(error) => log::warn!("control connection to {peer}: {error}"),
    }
    end(gateway, peer, id, &out);
    log::info!("control connection to {peer} down");
}

/// What a link opens with: this gateway's whole pool, then, if the peer keeps them, its
/// records.
fn opening(gateway: &Gateway, keeps_records: bool) -> Vec<Frame> {
    let pool = encoded(&ControlMessage::Merge(gateway.pool()));
    let records = if keeps_records {
        gateway.records()
    } else {
        Vec::new()
    };
    pool.into_iter().chain(pages(&records)).collect()
}

/// `records` as [`ControlMessage::Records`] frames, [`PAGE`] records a frame.
fn pages(records: &[Record]) -> impl Iterator<Item = Frame> {
    (records.chunks(PAGE)).filter_map(|page| encoded(&ControlMessage::Records(page.to_vec())))
}

/// Lets a kept link go without running it, as when its verdict couldn't be written.
pub fn abandon(gateway: &Arc<Gateway>, kept: &Kept) {
    end(gateway, kept.peer, kept.id, &kept.out);
}

fn end(gateway: &Gateway, peer: DeviceId, id: u64, out: &Outbound) {
    if gateway.links.forget(&peer, id, gateway.device()) {
        gateway.feed.changed();
    }
    out.close();
}

/// Takes in what the peer sends until it ends or falls silent; records only if it keeps them.
fn listen(
    gateway: &Arc<Gateway>,
    stream: &TcpStream,
    out: &Outbound,
    peer: DeviceId,
    keeps_records: bool,
) {
    loop {
        match framing::read::<ControlMessage>(stream) {
            Ok(ControlMessage::Merge(pool)) => {
                if let Err(error) = gateway.merge_from(&pool, peer) {
                    log::warn!("refused a merge from {peer}, closing its connection: {error}");
                    return;
                }
            }
            Ok(ControlMessage::Records(records)) if keeps_records => {
                if let Err(error) = gateway.take_records(peer, records) {
                    log::warn!("couldn't save records from {peer}, closing its connection: {error}");
                    return;
                }
            }
            Ok(ControlMessage::Records(_)) => {
                log::debug!("{peer} keeps no records and sent some; let them go");
            }
            Ok(ControlMessage::Beat) => {}
            Ok(ControlMessage::Ask { id, ask }) => {
                let answer = gateway.answer(&ask);
                if let Some(frame) = encoded(&ControlMessage::Answer { id, answer }) {
                    out.send(&frame);
                }
            }
            Ok(ControlMessage::Answer { id, .. }) => {
                log::debug!("{peer} answered {id}, which was never asked");
            }
            Err(error) if error.is_timeout() => {
                log::warn!("{peer} missed the heartbeat: closing its connections");
                gateway.forwards.close(&peer);
                return;
            }
            Err(FrameError::Closed) => return,
            Err(error) => {
                log::warn!("control connection to {peer}: {error}");
                return;
            }
        }
    }
}
