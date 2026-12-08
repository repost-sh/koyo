//! Following records: local clients that follow the records of some kinds (`Request::Follow`),
//! and the gateway's own threads that do ([`HeldRecords`]). A client is sent the records of its
//! kinds held when it began, page by page, then each change to them; a thread is given those
//! held as it begins, then sent each change on a channel.
//!
//! A follower begins, and every change is told, under the lock the records are changed under
//! (`gateway::records`), and one thread tells every follower, in the order it was told; so a
//! follower is told each change after the records it began with, none twice and none missed, in
//! the order the gateway took them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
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
    /// A follower, which a client is sent `now`, the records of its kinds held as it began,
    /// before each change.
    Follow {
        id: u64,
        follower: Follower,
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

/// A follower of the records of `kinds`.
struct Follower {
    kinds: BTreeSet<Kind>,
    told: Told,
}

/// How a follower is told.
enum Told {
    /// A local client, on its connection.
    Client(UnixStream),
    /// A thread of the gateway's own, on a channel.
    Thread(Sender<Followed>),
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
    /// Sends `stream` the records of `kinds` held now, `now`, then each change to them; its
    /// number, to stop by.
    pub fn follow(
        &self,
        kinds: BTreeSet<Kind>,
        stream: UnixStream,
        now: Vec<Record>,
    ) -> io::Result<u64> {
        stream.set_write_timeout(Some(WRITE_WAIT))?;
        let told = Told::Client(stream);
        Ok(self.begin(Follower { kinds, told }, now))
    }

    /// Each change to the records of `kinds` from now on, for a thread of the gateway's own.
    pub fn hear(&self, kinds: BTreeSet<Kind>) -> Receiver<Followed> {
        let (heard, hearing) = crossbeam_channel::unbounded();
        let told = Told::Thread(heard);
        self.begin(Follower { kinds, told }, Vec::new());
        hearing
    }

    fn begin(&self, follower: Follower, now: Vec<Record>) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let _ = self.nudges.send(Nudge::Follow { id, follower, now });
        id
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

/// Tells the followers what they follow, for as long as the daemon runs. A client that can't be
/// written to is let go, its connection shut, which ends it on its own thread; a thread that no
/// longer hears is let go too.
pub fn run(gateway: &Gateway) {
    let mut followers: HashMap<u64, Follower> = HashMap::new();
    while let Ok(nudge) = gateway.following.inbox.recv() {
        match nudge {
            Nudge::Follow { id, follower, now } => {
                let began = match &follower.told {
                    Told::Client(stream) => begin(stream, &now),
                    Told::Thread(_) => Ok(()),
                };
                match began {
                    Ok(()) => {
                        followers.insert(id, follower);
                    }
                    Err(error) => let_go(&follower, &error),
                }
            }
            Nudge::Changed { taken, dropped } => {
                followers.retain(|_, follower| match tell(follower, &taken, &dropped) {
                    Ok(()) => true,
                    Err(error) => {
                        let_go(follower, &error);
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

/// Tells `follower` what of `taken` and `dropped` is of its kinds.
fn tell(follower: &Follower, taken: &[Record], dropped: &[Key]) -> Result<(), FrameError> {
    let kinds = &follower.kinds;
    let taken: Vec<Record> = (taken.iter())
        .filter(|record| kinds.contains(&record.key().kind))
        .cloned()
        .collect();
    let dropped: Vec<Key> = (dropped.iter())
        .filter(|key| kinds.contains(&key.kind))
        .cloned()
        .collect();
    let told = (taken.chunks(PAGE).map(|page| Followed::Taken(page.to_vec())))
        .chain(dropped.chunks(PAGE).map(|page| Followed::Dropped(page.to_vec())));
    for followed in told {
        match &follower.told {
            Told::Client(stream) => framing::write(stream, &followed)?,
            Told::Thread(heard) => heard.send(followed).map_err(|_unheard| {
                FrameError::from(io::Error::other("the thread no longer hears"))
            })?,
        }
    }
    Ok(())
}

fn let_go(follower: &Follower, error: &FrameError) {
    log::info!("letting a follower of records go: {error}");
    if let Told::Client(stream) = &follower.told {
        let _ = stream.shutdown(Shutdown::Both);
    }
}

/// The records of some kinds as the gateway holds them, kept so by a thread of the gateway's own
/// from what it hears of each change.
pub struct HeldRecords {
    by_kind: BTreeMap<Kind, BTreeMap<String, Record>>,
}

impl HeldRecords {
    /// The records of `kinds` the gateway holds now, and each change to them from now on.
    pub fn follow(gateway: &Gateway, kinds: &[Kind]) -> (HeldRecords, Receiver<Followed>) {
        let (now, changes) = gateway.follow_records(kinds.iter().cloned().collect());
        let mut held = HeldRecords {
            by_kind: BTreeMap::new(),
        };
        held.hold(now);
        (held, changes)
    }

    /// Takes in `change`, and every other change heard meanwhile on `changes`: the keys of the
    /// records taken and dropped, in the order heard.
    pub fn take(&mut self, change: Followed, changes: &Receiver<Followed>) -> Vec<Key> {
        let mut keys = Vec::new();
        let mut next = Some(change);
        while let Some(change) = next {
            match change {
                Followed::Taken(records) => {
                    keys.extend(records.iter().map(|record| record.key().clone()));
                    self.hold(records);
                }
                Followed::Dropped(dropped) => {
                    for key in &dropped {
                        (self.by_kind.get_mut(&key.kind))
                            .map(|named| named.remove(key.name.as_str()));
                    }
                    keys.extend(dropped);
                }
            }
            next = changes.try_recv().ok();
        }
        keys
    }

    /// Holds `records`, as the gateway does.
    pub fn hold(&mut self, records: Vec<Record>) {
        for record in records {
            let key = record.key();
            let named = self.by_kind.entry(key.kind.clone()).or_default();
            named.insert(key.name.as_str().to_owned(), record);
        }
    }

    /// The record of `kind` named `name`, if one is held.
    pub fn get(&self, kind: &Kind, name: &str) -> Option<&Record> {
        self.by_kind.get(kind)?.get(name)
    }

    /// The records of `kind` held, by name.
    pub fn of_kind<'a>(&'a self, kind: &Kind) -> impl Iterator<Item = (&'a str, &'a Record)> + use<'a> {
        let named = self.by_kind.get(kind).into_iter().flatten();
        named.map(|(name, record)| (name.as_str(), record))
    }
}
