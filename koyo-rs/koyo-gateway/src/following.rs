//! Following records (`Request::Follow`): local clients that follow the records of a kind. Each
//! is sent the records of its kind held when it began, page by page, then each change to them.
//!
//! A follower begins, and every change is told, under the lock the records are changed under
//! (`gateway::records`), and one thread writes every follower, in the order it was told; so a
//! follower is sent each change after the records it began with, none twice and none missed, in
//! the order the gateway took them.

use std::collections::HashMap;
use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::records::PAGE;
use koyo_gateway_control::{Failure, Followed, Key, Kind, Page, Record};

use crate::gateway::Gateway;

/// How long a write to a follower may wait. A follower takes a change as it comes and may act on
/// it, writing a file, before it reads on: one that leaves a page unread this long isn't reading,
/// and is let go.
const WRITE_WAIT: Duration = Duration::from_secs(10);

enum Nudge {
    /// A follower of `kind`, to send `now`, the records of it held as it began, then each
    /// change.
    Follow {
        id: u64,
        kind: Kind,
        stream: UnixStream,
        now: Vec<Record>,
    },
    /// Records taken, and keys whose records were dropped.
    Changed {
        taken: Vec<Record>,
        dropped: Vec<Key>,
    },
    /// A follower whose connection ended.
    Unfollow(u64),
}

pub struct Following {
    nudges: Sender<Nudge>,
    inbox: Receiver<Nudge>,
    next: AtomicU64,
}

impl Default for Following {
    fn default() -> Following {
        let (nudges, inbox) = crossbeam_channel::unbounded();
        Following {
            nudges,
            inbox,
            next: AtomicU64::new(0),
        }
    }
}

impl Following {
    /// Sends `stream` the records of `kind` held now, `now`, then each change to them; its
    /// number, to stop by.
    pub fn follow(&self, kind: Kind, stream: UnixStream, now: Vec<Record>) -> io::Result<u64> {
        stream.set_write_timeout(Some(WRITE_WAIT))?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let _ = self.nudges.send(Nudge::Follow {
            id,
            kind,
            stream,
            now,
        });
        Ok(id)
    }

    /// Tells the followers of records `taken`, and of keys whose records were `dropped`.
    pub fn changed(&self, taken: &[Record], dropped: &[Key]) {
        let _ = self.nudges.send(Nudge::Changed {
            taken: taken.to_vec(),
            dropped: dropped.to_vec(),
        });
    }

    /// Stops sending to follower `id`.
    pub fn unfollow(&self, id: u64) {
        let _ = self.nudges.send(Nudge::Unfollow(id));
    }
}

struct Follower {
    kind: Kind,
    stream: UnixStream,
}

/// Sends the followers what they follow, for as long as the daemon runs. A follower that can't
/// be written to is let go, its connection shut, which ends it on its own thread.
pub fn run(gateway: &Gateway) {
    let mut followers: HashMap<u64, Follower> = HashMap::new();
    while let Ok(nudge) = gateway.following.inbox.recv() {
        match nudge {
            Nudge::Follow {
                id,
                kind,
                stream,
                now,
            } => {
                if let Err(error) = begin(&stream, &now) {
                    let_go(&stream, &error);
                } else {
                    followers.insert(id, Follower { kind, stream });
                }
            }
            Nudge::Changed { taken, dropped } => {
                followers.retain(|_, follower| match tell(follower, &taken, &dropped) {
                    Ok(()) => true,
                    Err(error) => {
                        let_go(&follower.stream, &error);
                        false
                    }
                });
            }
            Nudge::Unfollow(id) => {
                followers.remove(&id);
            }
        }
    }
}

/// The reply to the follower's `Follow`, then the records `now` in pages.
fn begin(stream: &UnixStream, now: &[Record]) -> Result<(), FrameError> {
    framing::write(stream, &Ok::<(), Failure>(()))?;
    for page in Page::all(now) {
        framing::write(stream, &page)?;
    }
    Ok(())
}

/// Tells `follower` what of `taken` and `dropped` is of its kind.
fn tell(follower: &Follower, taken: &[Record], dropped: &[Key]) -> Result<(), FrameError> {
    let kind = &follower.kind;
    let taken: Vec<Record> = (taken.iter())
        .filter(|record| record.key().kind == *kind)
        .cloned()
        .collect();
    for page in taken.chunks(PAGE) {
        framing::write(&follower.stream, &Followed::Taken(page.to_vec()))?;
    }
    let dropped: Vec<Key> = (dropped.iter())
        .filter(|key| key.kind == *kind)
        .cloned()
        .collect();
    for page in dropped.chunks(PAGE) {
        framing::write(&follower.stream, &Followed::Dropped(page.to_vec()))?;
    }
    Ok(())
}

fn let_go(stream: &UnixStream, error: &FrameError) {
    log::info!("letting a follower of records go: {error}");
    let _ = stream.shutdown(Shutdown::Both);
}
