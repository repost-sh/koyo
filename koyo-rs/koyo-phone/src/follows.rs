//! What the phone keeps followed once the app asks for it: of the pool's Macs, a worktree's layout,
//! a Mac's settings and its look (`macs`) and its spaces (`spaces`), and of any host, a worktree's
//! checkout (`checkouts`).
//! Each has a keeper, a thread of its own, which hands on what's followed as it is now and each
//! time it changes, and as none once it can't be followed. Then it's followed again after a
//! heartbeat, and twice as long each time that fails, up to the longest the phone waits to dial a
//! host, and at once when a host's connection is up again; until it's let go, or the phone stops.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::WorktreeId;
use parking_lot::Mutex;

use crate::error::PhoneError;
use crate::host::LONGEST_WAIT;
use crate::shared::Shared;
use crate::update::Update;
use crate::{checkouts, macs, spaces};

/// What's followed, each with what wakes its keeper.
#[derive(Default)]
pub struct Follows {
    followed: Mutex<HashMap<Followed, Sender<()>>>,
}

/// One thing followed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Followed {
    /// The layout of the worktree `worktree`, by its id, current on `host`.
    Layout { host: DeviceId, worktree: WorktreeId },
    /// What new branches go under on the Mac `host`.
    Settings(DeviceId),
    /// How terminals look on the Mac `host`.
    Look(DeviceId),
    /// The spaces of the Mac `host`'s sidebar.
    Sidebar(DeviceId),
    /// The checkout of the worktree `worktree`, by its id, on `host`.
    Checkout { host: DeviceId, worktree: WorktreeId },
}

/// A follow under way.
pub trait Watching: Send {
    /// Hands on what's `followed` as it is now, then again each time it changes and each time
    /// its keeper is `woken`, until its stream ends: then true; false once it's let go or the
    /// phone stopped.
    fn hand_on(&self, phone: &Shared, followed: &Followed, woken: &Receiver<()>) -> bool;
}

/// Follows `followed` from now on, on a keeper of its own; one followed already hands on what it
/// is now again.
pub fn follow(shared: &Arc<Shared>, followed: &Followed) -> Result<(), PhoneError> {
    shared.address_of(followed.host())?;
    let mut held = shared.follows.followed.lock();
    if let Some(wake) = held.get(followed) {
        let _ = wake.try_send(());
        return Ok(());
    }
    let (wake, woken) = bounded(1);
    held.insert(followed.clone(), wake);
    drop(held);
    let keeping = Arc::downgrade(shared);
    let kept = followed.clone();
    let spawned = std::thread::Builder::new()
        .name("phone-follow".into())
        .spawn(move || keep(&keeping, &kept, &woken));
    spawned.map(drop).map_err(|error| {
        shared.follows.followed.lock().remove(followed);
        PhoneError::Failed(error.to_string())
    })
}

/// Lets go of `followed`: nothing more of it is handed on.
pub fn leave(shared: &Shared, followed: &Followed) {
    if let Some(wake) = shared.follows.followed.lock().remove(followed) {
        let _ = wake.try_send(());
    }
}

/// A host's connection is up again: everything followed is followed again at once where it isn't
/// now, a service reached anew.
pub fn resume(shared: &Shared) {
    for wake in shared.follows.followed.lock().values() {
        let _ = wake.try_send(());
    }
}

/// Keeps `followed` followed, handing on each state, and none once while it can't be, until
/// it's let go or the phone stops.
fn keep(shared: &Weak<Shared>, followed: &Followed, woken: &Receiver<()>) {
    let mut wait: Option<Duration> = None;
    let mut none_said = false;
    loop {
        let Some(phone) = shared.upgrade() else {
            return;
        };
        if !phone.follows.follows(followed) || phone.is_stopped() {
            return;
        }
        let heartbeat = phone.config.heartbeat;
        match followed.watch(&phone) {
            Ok(watching) => {
                (wait, none_said) = (None, false);
                if !watching.hand_on(&phone, followed, woken) {
                    return;
                }
            }
            Err(error) => log::debug!("couldn't follow {followed:?}: {error}"),
        }
        if !std::mem::replace(&mut none_said, true) {
            phone.feed.update(followed.none());
        }
        let waiting = wait.map_or(heartbeat, |wait| (wait * 2).min(heartbeat * LONGEST_WAIT));
        wait = Some(waiting);
        if !phone.pause(waiting, woken) {
            return;
        }
    }
}

impl Follows {
    /// Whether `followed` is still followed.
    pub fn follows(&self, followed: &Followed) -> bool {
        self.followed.lock().contains_key(followed)
    }
}

impl Followed {
    /// The host it was asked of.
    fn host(&self) -> DeviceId {
        match self {
            Followed::Layout { host, .. }
            | Followed::Settings(host)
            | Followed::Look(host)
            | Followed::Sidebar(host)
            | Followed::Checkout { host, .. } => *host,
        }
    }

    /// What's handed on while it can't be followed.
    fn none(&self) -> Update {
        match self.clone() {
            Followed::Layout { host, worktree } => Update::Layout {
                host,
                worktree,
                layout: None,
            },
            Followed::Settings(host) => Update::Settings {
                host,
                branch_prefix: None,
                themes: None,
            },
            Followed::Look(host) => Update::Look { host, look: None },
            Followed::Sidebar(host) => Update::Sidebar {
                host,
                sidebar: None,
            },
            Followed::Checkout { host, worktree } => Update::Checkout {
                host,
                worktree,
                checkout: None,
            },
        }
    }

    /// It followed, where it's held.
    fn watch(&self, phone: &Arc<Shared>) -> Result<Box<dyn Watching>, PhoneError> {
        match self.clone() {
            Followed::Layout { host, worktree } => macs::watch_layout(phone, host, worktree),
            Followed::Settings(host) => macs::watch_settings(phone, host),
            Followed::Look(host) => macs::watch_look(phone, host),
            Followed::Sidebar(host) => spaces::watch(phone, host),
            Followed::Checkout { host, worktree } => checkouts::watch(phone, host, worktree),
        }
    }
}
