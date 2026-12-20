//! What the phone follows of the pool's Macs, each through its gateway's `app` (`koyo.app.v1`): a
//! worktree's layout, its tabs as the app of the Mac that holds them lays them out; a Mac's
//! settings, what new branches go under there; and its look, the colours its terminals are drawn
//! in. Each is kept followed (`follows`), and is none while it can't be: the app can't be reached,
//! or no Mac holds a worktree's project, when the worktree's sessions stand alone. What the phone
//! shows is its own: nothing here tells a Mac which pane the phone shows, or takes the Mac's
//! focus.
//!
//! A worktree's layout is the app's of the Mac where its project lives: the worktree's own host
//! when that's a Mac, else, for a worktree on a server, the first Mac, in the order of their
//! keys, whose projects the pool's list holds the worktree's project among.

use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender, bounded, select};
use koyo_app_api::Look;
use koyo_app_api::ops::settings::{BranchPrefix, SettingsGet};
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::ops::tab::{TabInfo, TabList, TabListInput, TabListOutput};
use koyo_app_api::rpc::{Follow, FollowLook, Following};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::{Prefix, WorktreeId};
use serde::{Deserialize, Serialize};

use crate::error::PhoneError;
use crate::follows::{self, Followed, Watching};
use crate::lists;
use crate::shared::Shared;
use crate::update::{PickedThemes, Themed, Update};

/// A worktree's tabs as a Mac's app lays them out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// The Mac whose app holds them, which the pane operations are asked of.
    pub mac: DeviceId,
    /// The worktree's tabs, in order: each with its pane tree, the share each side of a split
    /// takes, and what each pane holds.
    pub tabs: Vec<TabInfo>,
}

/// Follows the layout of the worktree `worktree`, current on `host`, until it's let go.
pub fn layout(shared: &Arc<Shared>, host: DeviceId, worktree: WorktreeId) -> Result<(), PhoneError> {
    follows::follow(shared, &Followed::Layout { host, worktree })
}

/// Lets go of the layout of the worktree `worktree`, current on `host`: nothing more of it is
/// handed on.
pub fn leave_layout(shared: &Shared, host: DeviceId, worktree: WorktreeId) {
    follows::leave(shared, &Followed::Layout { host, worktree });
}

/// Follows what new branches go under on the Mac `host`, for as long as the phone runs.
pub fn settings(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    follows::follow(shared, &Followed::Settings(host))
}

/// Follows how terminals look on the Mac `host`, for as long as the phone runs.
pub fn look(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    follows::follow(shared, &Followed::Look(host))
}

/// Follows the layout of the worktree `worktree`, current on `host`, on the app of the Mac that
/// holds it.
pub fn watch_layout(
    phone: &Arc<Shared>,
    host: DeviceId,
    worktree: WorktreeId,
) -> Result<Box<dyn Watching>, PhoneError> {
    let mac = mac_of(phone, host, &worktree).ok_or(PhoneError::NoMac(host))?;
    let asked = TabListInput {
        worktree: Some(worktree.0.clone()),
        all: None,
    };
    watch::<TabList>(phone, mac, asked, move |listed: TabListOutput| {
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

/// Follows what new branches go under on the Mac `host`'s app, and the themes it picked.
pub fn watch_settings(
    phone: &Arc<Shared>,
    host: DeviceId,
) -> Result<Box<dyn Watching>, PhoneError> {
    watch::<SettingsGet>(phone, host, NoInput {}, move |set| Update::Settings {
        host,
        branch_prefix: Some(prefix(set.branch_prefix)),
        themes: Some(PickedThemes {
            dark: set.dark_theme,
            light: set.light_theme,
        }),
    })
}

/// Follows the theme of the Mac `host`'s app, which its terminals on the phone take up as it
/// comes.
pub fn watch_look(phone: &Arc<Shared>, host: DeviceId) -> Result<Box<dyn Watching>, PhoneError> {
    let held = Arc::downgrade(phone);
    watch::<FollowLook>(phone, host, NoInput {}, move |look: Look| {
        if let Some(phone) = held.upgrade() {
            phone.terminals_open.take_look(host, Some(look));
        }
        Update::Look {
            host,
            look: Some(Box::new(Themed::from(look))),
        }
    })
}

/// A follow of `F` under way, what's told of each state after the first and of its stream's end,
/// and the update each of its states makes. An update is handed on only when it says something
/// other than the one before, as the app's follows send a state only when it changed: a follow
/// that reads less of a state than the app sends, as the spaces of the projects, hands on nothing
/// while what it reads stays the same. Woken, it hands on what it is now again.
struct Watch<F: Follow, S> {
    following: Following<F>,
    nudged: Receiver<()>,
    said: S,
}

impl<F: Follow, S: Fn(F::State) -> Update + Send> Watching for Watch<F, S> {
    fn hand_on(&self, phone: &Shared, followed: &Followed, woken: &Receiver<()>) -> bool {
        let mut last: Option<Update> = None;
        loop {
            match self.following.latest() {
                Some(state) => {
                    let said = (self.said)(state);
                    if last.as_ref() != Some(&said) {
                        phone.feed.update(said.clone());
                        last = Some(said);
                    }
                }
                None => return true,
            }
            select! {
                recv(self.nudged) -> _ => {}
                recv(woken) -> _ => {
                    if !phone.follows.follows(followed) {
                        return false;
                    }
                    last = None;
                }
                recv(phone.stop) -> _ => return false,
            }
        }
    }
}

/// `F`, asked `asked`, followed on `mac`'s app, each state handed on as `said` words it.
pub(crate) fn watch<F: Follow>(
    phone: &Arc<Shared>,
    mac: DeviceId,
    asked: F::Asked,
    said: impl Fn(F::State) -> Update + Send + 'static,
) -> Result<Box<dyn Watching>, PhoneError> {
    let client = phone.app(mac)?;
    let (nudge, nudged) = bounded(1);
    let changed: Sender<()> = nudge.clone();
    let followed = client.follow::<F>(asked, move || {
        let _ = changed.try_send(());
    });
    let following = phone.on_app(mac, followed)?;
    let ended = following.ended();
    let runtime = koyo_rpc::runtime().map_err(|error| PhoneError::Failed(error.to_string()))?;
    runtime.spawn(async move {
        ended.await;
        let _ = nudge.try_send(());
    });
    Ok(Box::new(Watch {
        following,
        nudged,
        said,
    }))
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
