//! Following records: local clients that follow the records of some kinds
//! (`GatewayService.FollowRecords`), and the gateway's own threads that do ([`HeldRecords`]). A
//! client is sent the records of its kinds held when it began, page by page to the last, then
//! each change to them; a thread is given those held as it begins, then sent each change on a
//! channel.
//!
//! A follower begins, and every change is told, under the lock the records are changed under
//! (`gateway::records`), and one thread tells every follower, in the order it was told; so a
//! follower is told each change after the records it began with, none twice and none missed, in
//! the order the gateway took them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_gateway_control::records::PAGE;
use koyo_gateway_control::{Key, Kind, Record};
use koyo_proto::gateway::v1 as gw;
use koyo_proto::pool::v1 as pb;
use tokio::sync::mpsc;
use tonic::Status;

use crate::gateway::Gateway;

/// How long a follower may leave what it's sent unread. A follower takes a change as it comes
/// and may act on it, writing a file, before it reads on: one that leaves a page unread this long
/// isn't reading, and is let go.
const WRITE_WAIT: Duration = Duration::from_secs(10);

/// A change to the records of the kinds a follower follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    /// Records taken, each newer than the one held of its key before, at most [`PAGE`].
    Taken(Vec<Record>),
    /// Keys whose record went with its device, removed from the pool: nothing is said of them
    /// now. At most [`PAGE`].
    Dropped(Vec<Key>),
}

/// A local client following records: where its call's answers go.
pub type Client = mpsc::Sender<Result<gw::FollowRecordsResponse, Status>>;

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
}

/// A follower of the records of `kinds`.
struct Follower {
    kinds: BTreeSet<Kind>,
    told: Told,
}

/// How a follower is told.
enum Told {
    /// A local client, on its call's stream.
    Client(Client),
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
    /// Sends `client` the records of `kinds` held now, `now`, then each change to them, until
    /// it lets go.
    pub fn follow(&self, kinds: BTreeSet<Kind>, client: Client, now: Vec<Record>) {
        let told = Told::Client(client);
        self.begin(Follower { kinds, told }, now);
    }

    /// Each change to the records of `kinds` from now on, for a thread of the gateway's own.
    pub fn hear(&self, kinds: BTreeSet<Kind>) -> Receiver<Followed> {
        let (heard, hearing) = crossbeam_channel::unbounded();
        let told = Told::Thread(heard);
        self.begin(Follower { kinds, told }, Vec::new());
        hearing
    }

    fn begin(&self, follower: Follower, now: Vec<Record>) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let _ = self.nudges.send(Nudge::Follow { id, follower, now });
    }

    /// Tells the followers of records `taken`, and of keys whose records were `dropped`.
    pub fn changed(&self, taken: &[Record], dropped: &[Key]) {
        let _ = self.nudges.send(Nudge::Changed {
            taken: taken.to_vec(),
            dropped: dropped.to_vec(),
        });
    }
}

/// Tells the followers what they follow, for as long as the daemon runs. A client that let go,
/// or leaves what it's sent unread for [`WRITE_WAIT`], is let go, its call ended; a thread that no
/// longer hears is let go too.
pub fn run(gateway: &Gateway) {
    let mut followers: HashMap<u64, Follower> = HashMap::new();
    while let Ok(nudge) = gateway.following.inbox.recv() {
        match nudge {
            Nudge::Follow { id, follower, now } => {
                let began = match &follower.told {
                    Told::Client(client) => begin(client, &now),
                    Told::Thread(_) => true,
                };
                if began {
                    followers.insert(id, follower);
                } else {
                    log::info!("a follower of records let go as it began");
                }
            }
            Nudge::Changed { taken, dropped } => {
                followers.retain(|_, follower| {
                    let told = tell(follower, &taken, &dropped);
                    if !told {
                        log::info!("letting a follower of records go");
                    }
                    told
                });
            }
        }
    }
}

/// The records `now` held as the follower began, in pages to the last.
fn begin(client: &Client, now: &[Record]) -> bool {
    let count = now.len().div_ceil(PAGE).max(1);
    (0..count).all(|n| {
        let page = pb::RecordsPage {
            records: now.iter().skip(n * PAGE).take(PAGE).cloned().map(Into::into).collect(),
            last: n + 1 == count,
        };
        let held = gw::follow_records_response::Kind::Held(page);
        sent(client, held)
    })
}

/// Tells `follower` what of `taken` and `dropped` is of its kinds; false once it no longer hears.
fn tell(follower: &Follower, taken: &[Record], dropped: &[Key]) -> bool {
    let kinds = &follower.kinds;
    let taken: Vec<Record> = (taken.iter())
        .filter(|record| kinds.contains(&record.key().kind))
        .cloned()
        .collect();
    let dropped: Vec<Key> = (dropped.iter())
        .filter(|key| kinds.contains(&key.kind))
        .cloned()
        .collect();
    let mut told = (taken.chunks(PAGE).map(|page| Followed::Taken(page.to_vec())))
        .chain(dropped.chunks(PAGE).map(|page| Followed::Dropped(page.to_vec())));
    told.all(|followed| match &follower.told {
        Told::Client(client) => sent(client, said(followed)),
        Told::Thread(heard) => heard.send(followed).is_ok(),
    })
}

/// `followed` as a client is told it.
fn said(followed: Followed) -> gw::follow_records_response::Kind {
    use gw::follow_records_response::Kind;
    match followed {
        Followed::Taken(records) => Kind::Taken(gw::Taken {
            records: records.into_iter().map(Into::into).collect(),
        }),
        Followed::Dropped(keys) => Kind::Dropped(gw::Dropped {
            keys: keys.into_iter().map(Into::into).collect(),
        }),
    }
}

/// Whether `kind` reached `client` within [`WRITE_WAIT`].
fn sent(client: &Client, kind: gw::follow_records_response::Kind) -> bool {
    let message = gw::FollowRecordsResponse { kind: Some(kind) };
    let Ok(runtime) = koyo_rpc::runtime() else {
        return false;
    };
    let sending = async { tokio::time::timeout(WRITE_WAIT, client.send(Ok(message))).await };
    runtime.block_on(sending).is_ok_and(|sent| sent.is_ok())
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
