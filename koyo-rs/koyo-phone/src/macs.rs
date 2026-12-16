//! What the phone follows of the pool's Macs, each through its gateway's `app` (`koyo.app.v1`): a
//! worktree's layout, its tabs as the app of the Mac that holds them lays them out; a Mac's
//! settings, what new branches go under there; and its look, the colours its terminals are drawn
//! in. Each is handed on as it is now and each time it changes (`Update::Layout`,
//! `Update::Settings`, `Update::Look`), and as none while it can't be followed: the app can't be
//! reached, or no Mac holds a worktree's project, when the worktree's sessions stand alone. Then
//! it's followed again after a heartbeat, and twice as long each time that fails, up to the longest
//! the phone waits to dial a host, and at once when a host's connection is up again; until it's let
//! go (a layout), or the phone stops. What the phone shows is its own: nothing here tells a Mac
//! which pane the phone shows, or takes the Mac's focus.
//!
//! A worktree's layout is the app's of the Mac where its project lives: the worktree's own host
//! when that's a Mac, else, for a worktree on a server, the first Mac, in the order of their
//! keys, whose projects the pool's list holds the worktree's project among.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded, select};
use koyo_app_api::Look;
use koyo_app_api::ops::settings::{BranchPrefix, SettingsGet};
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::ops::tab::{TabInfo, TabList, TabListInput, TabListOutput};
use koyo_app_api::rpc::{Follow, FollowLook, Following};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::{Prefix, WorktreeId};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::host::LONGEST_WAIT;
use crate::lists;
use crate::shared::Shared;
use crate::update::Update;

/// A worktree's tabs as a Mac's app lays them out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// The Mac whose app holds them, which the pane operations are asked of.
    pub mac: DeviceId,
    /// The worktree's tabs, in order: each with its pane tree, the share each side of a split
    /// takes, and what each pane holds.
    pub tabs: Vec<TabInfo>,
}

/// What's followed of the pool's Macs, each with what wakes its keeper.
#[derive(Default)]
pub struct Macs {
    followed: Mutex<HashMap<Followed, Sender<()>>>,
}

/// One thing followed of a Mac.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Followed {
    /// The layout of the worktree `worktree`, by its id, current on `host`.
    Layout { host: DeviceId, worktree: WorktreeId },
    /// What new branches go under on the Mac `host`.
    Settings(DeviceId),
    /// How terminals look on the Mac `host`.
    Look(DeviceId),
}

/// Follows the layout of the worktree `worktree`, current on `host`, until it's let go.
pub fn layout(shared: &Arc<Shared>, host: DeviceId, worktree: WorktreeId) -> Result<(), PhoneError> {
    follow(shared, &Followed::Layout { host, worktree })
}

/// Lets go of the layout of the worktree `worktree`, current on `host`: nothing more of it is
/// handed on.
pub fn leave_layout(shared: &Shared, host: DeviceId, worktree: WorktreeId) {
    let followed = Followed::Layout { host, worktree };
    if let Some(wake) = shared.macs.followed.lock().remove(&followed) {
        let _ = wake.try_send(());
    }
}

/// Follows what new branches go under on the Mac `host`, for as long as the phone runs.
pub fn settings(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    follow(shared, &Followed::Settings(host))
}

/// Follows how terminals look on the Mac `host`, for as long as the phone runs.
pub fn look(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    follow(shared, &Followed::Look(host))
}

/// A host's connection is up again: everything followed of a Mac is followed again at once where
/// it isn't now, the Mac's app reached anew.
pub fn resume(shared: &Shared) {
    for wake in shared.macs.followed.lock().values() {
        let _ = wake.try_send(());
    }
}

/// Follows `followed` from now on, on a keeper of its own; one followed already hands on what it
/// is now again.
fn follow(shared: &Arc<Shared>, followed: &Followed) -> Result<(), PhoneError> {
    shared.address_of(followed.host())?;
    let mut held = shared.macs.followed.lock();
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
        .name("phone-mac".into())
        .spawn(move || keep(&keeping, &kept, &woken));
    spawned.map(drop).map_err(|error| {
        shared.macs.followed.lock().remove(followed);
        PhoneError::Failed(error.to_string())
    })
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
        if !phone.macs.follows(followed) || phone.is_stopped() {
            return;
        }
        let heartbeat = phone.config.heartbeat;
        let (nudge, nudged) = bounded(1);
        match followed.watch(&phone, &nudge) {
            Ok(watching) => {
                (wait, none_said) = (None, false);
                if !hand_on(&phone, followed, watching.as_ref(), &nudged, woken) {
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

/// Hands on what `watching` follows as it is now, then again each time it changes and each
/// time the keeper is woken, until its stream ends: then true; false once it's let go or the
/// phone stopped.
fn hand_on(
    phone: &Shared,
    followed: &Followed,
    watching: &dyn Watching,
    nudged: &Receiver<()>,
    woken: &Receiver<()>,
) -> bool {
    loop {
        match watching.now() {
            Some(update) => phone.feed.update(update),
            None => return true,
        }
        select! {
            recv(nudged) -> _ => {}
            recv(woken) -> _ => {
                if !phone.macs.follows(followed) {
                    return false;
                }
            }
            recv(phone.stop) -> _ => return false,
        }
    }
}

impl Macs {
    /// Whether `followed` is still followed.
    fn follows(&self, followed: &Followed) -> bool {
        self.followed.lock().contains_key(followed)
    }
}

impl Followed {
    /// The host it was asked of.
    fn host(&self) -> DeviceId {
        match self {
            Followed::Layout { host, .. } | Followed::Settings(host) | Followed::Look(host) => {
                *host
            }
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
            },
            Followed::Look(host) => Update::Look { host, look: None },
        }
    }

    /// It followed on the app of the Mac that holds it, `nudge` told each time it changes and
    /// once its stream ends.
    fn watch(
        &self,
        phone: &Arc<Shared>,
        nudge: &Sender<()>,
    ) -> Result<Box<dyn Watching>, PhoneError> {
        match self.clone() {
            Followed::Layout { host, worktree } => {
                let mac = mac_of(phone, host, &worktree).ok_or(PhoneError::NoMac(host))?;
                let asked = TabListInput {
                    worktree: Some(worktree.0.clone()),
                    all: None,
                };
                watch::<TabList>(phone, mac, asked, nudge, move |listed: TabListOutput| {
                    let tabs = (listed.worktrees.into_iter().next())
                        .map(|listed| listed.tabs)
                        .unwrap_or_default();
                    Update::Layout {
                        host,
                        worktree: worktree.clone(),
                        layout: Some(Layout { mac, tabs }),
                    }
                })
            }
            Followed::Settings(host) => watch::<SettingsGet>(phone, host, NoInput {}, nudge, move |set| {
                Update::Settings {
                    host,
                    branch_prefix: Some(prefix(set.branch_prefix)),
                }
            }),
            Followed::Look(host) => watch::<FollowLook>(phone, host, NoInput {}, nudge, move |look: Look| {
                Update::Look {
                    host,
                    look: Some(look),
                }
            }),
        }
    }
}

/// What the phone hands on of a follow under way.
trait Watching: Send {
    /// The update its latest state makes; none once its stream ended.
    fn now(&self) -> Option<Update>;
}

/// A follow of `F` under way, and the update each of its states makes.
struct Watch<F: Follow, S> {
    following: Following<F>,
    said: S,
}

impl<F: Follow, S: Fn(F::State) -> Update + Send> Watching for Watch<F, S> {
    fn now(&self) -> Option<Update> {
        self.following.latest().map(&self.said)
    }
}

/// `F`, asked `asked`, followed on `mac`'s app, `nudge` told of each state after the first and
/// of the stream's end; each state handed on as `said` words it.
fn watch<F: Follow>(
    phone: &Arc<Shared>,
    mac: DeviceId,
    asked: F::Asked,
    nudge: &Sender<()>,
    said: impl Fn(F::State) -> Update + Send + 'static,
) -> Result<Box<dyn Watching>, PhoneError> {
    let client = phone.app(mac)?;
    let changed = nudge.clone();
    let followed = client.follow::<F>(asked, move || {
        let _ = changed.try_send(());
    });
    let following = phone.on_app(mac, followed)?;
    let (ended, told) = (following.ended(), nudge.clone());
    let runtime = koyo_rpc::runtime().map_err(|error| PhoneError::Failed(error.to_string()))?;
    runtime.spawn(async move {
        ended.await;
        let _ = told.try_send(());
    });
    Ok(Box::new(Watch { following, said }))
}

/// The Mac whose app holds the layout of the worktree `worktree`, current on `host`: `host`
/// itself on a Mac; else the first Mac, in the order of their keys, that holds the worktree's
/// project, as the pool's list has it.
fn mac_of(shared: &Shared, host: DeviceId, worktree: &WorktreeId) -> Option<DeviceId> {
    if shared.is_mac(host) {
        return Some(host);
    }
    (lists::holders(shared, worktree).into_iter()).find(|holder| shared.is_mac(*holder))
}

/// The Mac whose app holds the worktree at `path` on `host`, if one is known.
pub(crate) fn mac_of_path(
    shared: &Shared,
    host: DeviceId,
    path: &std::path::Path,
) -> Option<DeviceId> {
    if shared.is_mac(host) {
        return Some(host);
    }
    let id = lists::worktree_id(shared, host, path)?;
    mac_of(shared, host, &id)
}

/// What new branches go under, as the Mac's settings say it, as New Worktree asks a host's
/// workspace service with it.
fn prefix(set: BranchPrefix) -> Prefix {
    match set {
        BranchPrefix::GithubUser => Prefix::GithubUser,
        BranchPrefix::Custom(prefix) => Prefix::Custom { prefix },
        BranchPrefix::None => Prefix::None,
    }
}
