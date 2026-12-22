//! What the phone follows of the pool's Macs, each through its gateway's `app` (`koyo.app.v1`): a
//! Mac's settings, what new branches go under there; and its look, the colours its terminals are
//! drawn in; its accounts, one of which the person on the phone makes the one in use; and
//! through the same follows, every worktree's tabs (`layouts`). Each is kept followed
//! (`follows`); while the app can't be reached, its settings are none, and its look and its
//! accounts stay as it said them last. What the phone shows is its own: nothing here tells a Mac
//! which pane the phone shows, or takes the Mac's focus.

use std::path::Path;
use std::sync::Arc;

use crossbeam_channel::{Receiver, Sender, bounded, select};
use koyo_app_api::Look;
use koyo_app_api::accounts::{AccountPick, PickableAccounts};
use koyo_app_api::ops::settings::{BranchPrefix, SettingsGet};
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::rpc::{Follow, FollowAccounts, FollowLook, Following};
use koyo_pool_api::DeviceId;
use koyo_workspace_api::Prefix;

use crate::error::PhoneError;
use crate::follows::{self, Followed, Handed, Over, Watching};
use crate::shared::Shared;
use crate::update::{PickedThemes, Themed, Update};
use crate::{layouts, lists};

/// Follows what new branches go under on the Mac `host`, for as long as the phone runs.
pub fn settings(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    follows::follow(shared, &Followed::Settings(host))
}

/// Follows how terminals look on the Mac `host`, for as long as the phone runs.
pub fn look(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    follows::follow(shared, &Followed::Look(host))
}

/// Follows the accounts of the Mac `host`, for as long as the phone runs.
pub fn accounts(shared: &Arc<Shared>, host: DeviceId) -> Result<(), PhoneError> {
    follows::follow(shared, &Followed::Accounts(host))
}

/// Makes the account `pick` names the one in use on the Mac `host`.
pub fn pick_account(
    shared: &Arc<Shared>,
    host: DeviceId,
    pick: AccountPick,
) -> Result<(), PhoneError> {
    let client = shared.app(host)?;
    shared.on_app(host, client.pick_account(pick))
}

/// Follows the accounts of the Mac `host`'s app.
pub fn watch_accounts(
    phone: &Arc<Shared>,
    host: DeviceId,
) -> Result<Box<dyn Watching>, PhoneError> {
    watch::<FollowAccounts>(phone, host, NoInput {}, move |listed: PickableAccounts| {
        Handed::Update(Update::Accounts {
            host,
            accounts: listed.accounts,
        })
    })
}

/// Follows what new branches go under on the Mac `host`'s app, and the themes it picked.
pub fn watch_settings(
    phone: &Arc<Shared>,
    host: DeviceId,
) -> Result<Box<dyn Watching>, PhoneError> {
    watch::<SettingsGet>(phone, host, NoInput {}, move |set| {
        Handed::Update(Update::Settings {
            host,
            branch_prefix: Some(prefix(set.branch_prefix)),
            themes: Some(PickedThemes {
                dark: set.dark_theme,
                light: set.light_theme,
            }),
        })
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
        Handed::Update(Update::Look {
            host,
            look: Box::new(Themed::from(look)),
        })
    })
}

/// A follow of `F` under way, in the session with the app numbered `app`, what's told of each
/// state after the first and of its stream's end, and what each of its states hands on. It's
/// handed on only when it says something other than the one before, as the app's follows send a
/// state only when it changed: a follow that reads less of a state than the app sends, as the
/// spaces of the projects, hands on nothing while what it reads stays the same. Woken, it hands
/// on what it is now again, or ends to be followed again where its host's connection is another, or
/// the app started since.
struct Watch<F: Follow, S> {
    following: Following<F>,
    app: u64,
    nudged: Receiver<()>,
    said: S,
}

impl<F: Follow, S: Fn(F::State) -> Handed + Send> Watching for Watch<F, S> {
    fn hand_on(
        &self,
        phone: &Shared,
        followed: &Followed,
        woken: &Receiver<()>,
        on: Option<u64>,
    ) -> Over {
        let mut last: Option<Handed> = None;
        loop {
            match self.following.latest() {
                Some(state) => {
                    let said = (self.said)(state);
                    if last.as_ref() != Some(&said) {
                        said.clone().hand(phone, on, self.app);
                        last = Some(said);
                    }
                }
                None => return Over::Ended,
            }
            select! {
                recv(self.nudged) -> _ => {}
                recv(woken) -> _ => {
                    if !phone.follows.follows(followed) {
                        return Over::Stopped;
                    }
                    let host = followed.host();
                    if phone.connections.number_up(&host) != on || phone.app_over(host, self.app) {
                        return Over::Again;
                    }
                    last = None;
                }
                recv(phone.stop) -> _ => return Over::Stopped,
            }
        }
    }
}

/// `F`, asked `asked`, followed on `mac`'s app, each state handed on as `said` words it.
pub(crate) fn watch<F: Follow>(
    phone: &Arc<Shared>,
    mac: DeviceId,
    asked: F::Asked,
    said: impl Fn(F::State) -> Handed + Send + 'static,
) -> Result<Box<dyn Watching>, PhoneError> {
    let (client, app) = phone.app_numbered(mac)?;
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
        app,
        nudged,
        said,
    }))
}

/// The Mac whose app lays out the worktree at `path` on `host`, as its layout was last handed on
/// (`layouts::mac_of`), if one does.
pub(crate) fn mac_of_path(shared: &Shared, host: DeviceId, path: &Path) -> Option<DeviceId> {
    let id = lists::worktree_id(shared, host, path)?;
    layouts::mac_of(shared, host, &id)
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
