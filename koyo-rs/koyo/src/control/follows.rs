//! What a session follows: a read of the window or the settings ([`Followed`]), the window's
//! status, the projects, a worktree's tabs or every one's, the settings, how terminals look, the
//! accounts the person picks among (`accounts`).
//! What a follow asks is resolved once, as it starts, and the followers who ask the same share
//! one feed: it's read as its first follower starts, then again once a change marked it, every
//! [`BATCH`]; each state that differs from the last is put in every follower's slot, where only
//! the newest waits to be sent. A follower whose stream has gone stops being told; one who may
//! no longer read, or whose feed can't be read any more (its worktree went away), is told why
//! and stops.

use std::time::Duration;

use gpui_kit::{App, AsyncApp, Subscription};
use koyo_app_api::ops::app::{AppStatus, AppStatusOutput};
use koyo_app_api::ops::project::{ProjectList, ProjectListOutput};
use koyo_app_api::ops::settings::{SettingsGet, SettingsValues};
use koyo_app_api::ops::shared::NoInput;
use koyo_app_api::ops::tab::{TabList, TabListInput, TabListOutput};
use koyo_app_api::rpc::{Follow as _, FollowAccounts};
use koyo_app_api::{ControlError, Look, Scope};
use koyo_proto::app::v1 as pb;
use koyo_rpc::call::Invalid;
use tokio::sync::watch;

use super::exec::{self, Listed};
use super::{Answer, Caller, Control, gate};
use crate::{settings, theme};

/// How long changes gather before the feeds they marked are read again.
pub(crate) const BATCH: Duration = Duration::from_millis(100);

/// Where a follower is told: the newest state its stream hasn't sent, or why it ends.
pub(crate) type Told<M> = watch::Receiver<Result<M, ControlError>>;

/// A read a session may follow.
pub(crate) trait Followed: Sized + 'static {
    /// The follow's request.
    type Request: Send + 'static;
    /// What it asks.
    type Asked: Send + 'static;
    /// What it asks, resolved as it starts: followers who ask the same share one feed.
    type Key: PartialEq;
    /// Each state, as the read answers it.
    type State: Clone + PartialEq;
    /// Each state, as the follow's stream sends it.
    type Message: Clone + Send + Sync + 'static;

    /// What `request` asks.
    fn asked(request: Self::Request) -> Result<Self::Asked, Invalid>;
    /// What `asked` resolves to for `caller` now, or why it can't be followed.
    fn resolve(asked: Self::Asked, caller: &Caller, cx: &mut App)
    -> Result<Self::Key, ControlError>;
    /// The state now of what `key` resolved.
    fn read(key: &Self::Key, cx: &mut App) -> Result<Self::State, ControlError>;
    /// `state` as the stream sends it.
    fn message(state: Self::State) -> Self::Message;
    /// Its feeds, of the hub's.
    fn feeds(hub: &mut Hub) -> &mut Feeds<Self>;
}

/// How terminals look in the theme the settings set.
pub(crate) struct Theme;

/// The feeds of one read, and whether a change marked them since they were read.
pub(crate) struct Feeds<F: Followed> {
    dirty: bool,
    feeds: Vec<Feed<F>>,
}

impl<F: Followed> Default for Feeds<F> {
    fn default() -> Self {
        Feeds {
            dirty: false,
            feeds: Vec::new(),
        }
    }
}

/// What followers who ask the same are told: what they ask, the state read last, and them.
struct Feed<F: Followed> {
    key: F::Key,
    last: F::State,
    followers: Vec<Follower<F>>,
}

/// A session following a feed, and its slot.
struct Follower<F: Followed> {
    caller: Caller,
    slot: watch::Sender<Result<F::Message, ControlError>>,
}

/// The feeds of each read, and whether a read of the marked ones is due.
#[derive(Default)]
pub(crate) struct Hub {
    window: Feeds<AppStatus>,
    projects: Feeds<ProjectList>,
    tabs: Feeds<TabList>,
    settings: Feeds<SettingsGet>,
    look: Feeds<Theme>,
    pub accounts: Feeds<FollowAccounts>,
    flushing: bool,
    /// Marks what the window's shell feeds as it changes.
    pub shell_observer: Option<Subscription>,
    /// Marks the accounts as one changes, from the first follow of them on.
    pub accounts_observer: Option<Subscription>,
}

impl Hub {
    /// How many follow.
    #[cfg(test)]
    pub(crate) fn followers(&mut self) -> usize {
        fn of<F: Followed>(hub: &mut Hub) -> usize {
            (F::feeds(hub).feeds.iter()).map(|feed| feed.followers.len()).sum()
        }
        of::<AppStatus>(self)
            + of::<ProjectList>(self)
            + of::<TabList>(self)
            + of::<SettingsGet>(self)
            + of::<Theme>(self)
            + of::<FollowAccounts>(self)
    }
}

/// Has `$then::<F>` done with `$args` for each read that may be followed.
macro_rules! each_followed {
    ($then:ident($($arg:expr),*)) => {
        $then::<AppStatus>($($arg),*);
        $then::<ProjectList>($($arg),*);
        $then::<TabList>($($arg),*);
        $then::<SettingsGet>($($arg),*);
        $then::<Theme>($($arg),*);
        $then::<FollowAccounts>($($arg),*);
    };
}

/// A follow of `F` a session asked for: who asks, what, and where its slot is answered.
pub(crate) struct Asking<F: Followed> {
    pub caller: Caller,
    pub asked: F::Asked,
    pub reply: Answer<Told<F::Message>>,
}

/// A follow asked for, of whichever read, as the UI thread starts it.
pub(crate) trait Start: Send {
    fn start(self: Box<Self>, cx: &mut App);
}

impl<F: Followed> Start for Asking<F> {
    fn start(self: Box<Self>, cx: &mut App) {
        let Asking {
            caller,
            asked,
            reply,
        } = *self;
        reply(follow::<F>(caller, asked, cx));
    }
}

/// Has `caller` follow what `asked` asks of `F`, told its state now at once: its slot, or why
/// it may not.
fn follow<F: Followed>(
    caller: Caller,
    asked: F::Asked,
    cx: &mut App,
) -> Result<Told<F::Message>, ControlError> {
    match gate::grant(&caller, cx) {
        Ok(grant) if grant.contains(&Scope::Read) => {}
        Ok(_) => return Err(ControlError::scope_denied(Scope::Read)),
        Err(error) => return Err(error),
    }
    let key = F::resolve(asked, &caller, cx)?;
    let feeds = &F::feeds(&mut Control::get_mut(cx).hub).feeds;
    let at = if let Some(at) = feeds.iter().position(|feed| feed.key == key) {
        at
    } else {
        let last = F::read(&key, cx)?;
        let feeds = &mut F::feeds(&mut Control::get_mut(cx).hub).feeds;
        feeds.push(Feed {
            key,
            last,
            followers: Vec::new(),
        });
        feeds.len() - 1
    };
    let feed = &mut F::feeds(&mut Control::get_mut(cx).hub).feeds[at];
    let (slot, told) = watch::channel(Ok(F::message(feed.last.clone())));
    feed.followers.push(Follower { caller, slot });
    Ok(told)
}

/// Session `session` has ended: it follows nothing any more.
pub(crate) fn ended(session: u64, cx: &mut App) {
    fn of<F: Followed>(session: u64, cx: &mut App) {
        let feeds = &mut F::feeds(&mut Control::get_mut(cx).hub).feeds;
        for feed in &mut *feeds {
            (feed.followers).retain(|follower| follower.caller.session != session);
        }
        feeds.retain(|feed| !feed.followers.is_empty());
    }
    each_followed!(of(session, cx));
}

/// Followers who may no longer read stop being told, told why.
pub(crate) fn drop_refused(cx: &mut App) {
    fn of<F: Followed>(cx: &mut App) {
        let mut feeds = std::mem::take(&mut F::feeds(&mut Control::get_mut(cx).hub).feeds);
        for feed in &mut feeds {
            feed.followers.retain(|follower| {
                let why = match gate::grant(&follower.caller, cx) {
                    Ok(grant) if grant.contains(&Scope::Read) => return true,
                    Ok(_) => ControlError::scope_denied(Scope::Read),
                    Err(why) => why,
                };
                follower.slot.send_modify(|told| *told = Err(why));
                false
            });
        }
        feeds.retain(|feed| !feed.followers.is_empty());
        put_back(feeds, cx);
    }
    each_followed!(of(cx));
}

/// The window's shell changed: the window's status, the projects and the tabs may have.
pub(crate) fn shell_changed(cx: &mut App) {
    mark::<AppStatus>(cx);
    mark::<ProjectList>(cx);
    mark::<TabList>(cx);
}

/// Marks what the settings feed whenever a setting changes, the spaces the projects are listed
/// in among them, and applies a change of the control policy.
pub(crate) fn follow_settings(cx: &mut App) -> Subscription {
    settings::observe_app(cx, |cx| {
        mark::<AppStatus>(cx);
        mark::<ProjectList>(cx);
        mark::<SettingsGet>(cx);
        mark::<Theme>(cx);
        super::policy_changed(cx);
    })
}

/// What `F` reads may have changed: its feeds are read again shortly, if anyone follows them.
pub(super) fn mark<F: Followed>(cx: &mut App) {
    if !cx.has_global::<Control>() {
        return;
    }
    let hub = &mut Control::get_mut(cx).hub;
    let feeds = F::feeds(hub);
    if feeds.feeds.is_empty() {
        return;
    }
    feeds.dirty = true;
    if std::mem::replace(&mut hub.flushing, true) {
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(BATCH).await;
        cx.update(flush);
    })
    .detach();
}

/// Reads each marked feed again, once, and tells its followers when it differs.
fn flush(cx: &mut App) {
    fn of<F: Followed>(cx: &mut App) {
        let feeds = F::feeds(&mut Control::get_mut(cx).hub);
        if !std::mem::take(&mut feeds.dirty) {
            return;
        }
        let read = std::mem::take(&mut feeds.feeds);
        let mut kept = Vec::with_capacity(read.len());
        for mut feed in read {
            match F::read(&feed.key, cx) {
                Ok(state) if state == feed.last => {}
                Ok(state) => {
                    let message = F::message(state.clone());
                    feed.last = state;
                    for follower in &feed.followers {
                        follower.slot.send_modify(|told| *told = Ok(message.clone()));
                    }
                }
                Err(why) => {
                    for follower in &feed.followers {
                        follower.slot.send_modify(|told| *told = Err(why.clone()));
                    }
                    continue;
                }
            }
            feed.followers.retain(|follower| !follower.slot.is_closed());
            if !feed.followers.is_empty() {
                kept.push(feed);
            }
        }
        put_back(kept, cx);
    }
    Control::get_mut(cx).hub.flushing = false;
    each_followed!(of(cx));
}

/// Puts `feeds`, taken out to be read, back among `F`'s, after any that started meanwhile.
fn put_back<F: Followed>(mut feeds: Vec<Feed<F>>, cx: &mut App) {
    let hub = &mut F::feeds(&mut Control::get_mut(cx).hub).feeds;
    feeds.append(hub);
    *hub = feeds;
}

/// How terminals look in the theme the settings set.
fn look(cx: &App) -> Look {
    let settings = settings::get(cx);
    Look {
        dark: theme::terminal::colors(true, settings),
        light: theme::terminal::colors(false, settings),
    }
}

impl Followed for AppStatus {
    type Request = pb::FollowAppStatusRequest;
    type Asked = NoInput;
    type Key = ();
    type State = AppStatusOutput;
    type Message = pb::FollowAppStatusResponse;

    fn asked(request: Self::Request) -> Result<NoInput, Invalid> {
        Self::follow_input(request)
    }

    fn resolve(NoInput {}: NoInput, _: &Caller, _: &mut App) -> Result<(), ControlError> {
        Ok(())
    }

    fn read((): &(), cx: &mut App) -> Result<AppStatusOutput, ControlError> {
        Ok(exec::app_status(cx))
    }

    fn message(state: AppStatusOutput) -> Self::Message {
        Self::follow_response(state)
    }

    fn feeds(hub: &mut Hub) -> &mut Feeds<Self> {
        &mut hub.window
    }
}

impl Followed for ProjectList {
    type Request = pb::FollowProjectsRequest;
    type Asked = NoInput;
    type Key = ();
    type State = ProjectListOutput;
    type Message = pb::FollowProjectsResponse;

    fn asked(request: Self::Request) -> Result<NoInput, Invalid> {
        Self::follow_input(request)
    }

    fn resolve(NoInput {}: NoInput, _: &Caller, _: &mut App) -> Result<(), ControlError> {
        Ok(())
    }

    fn read((): &(), cx: &mut App) -> Result<ProjectListOutput, ControlError> {
        exec::project_list(cx)
    }

    fn message(state: ProjectListOutput) -> Self::Message {
        Self::follow_response(state)
    }

    fn feeds(hub: &mut Hub) -> &mut Feeds<Self> {
        &mut hub.projects
    }
}

impl Followed for TabList {
    type Request = pb::FollowTabsRequest;
    type Asked = TabListInput;
    type Key = Listed;
    type State = TabListOutput;
    type Message = pb::FollowTabsResponse;

    fn asked(request: Self::Request) -> Result<TabListInput, Invalid> {
        Self::follow_input(request)
    }

    fn resolve(asked: TabListInput, caller: &Caller, cx: &mut App) -> Result<Listed, ControlError> {
        exec::tabs_listed(caller, &asked, cx)
    }

    fn read(listed: &Listed, cx: &mut App) -> Result<TabListOutput, ControlError> {
        exec::tabs_of(listed, cx)
    }

    fn message(state: TabListOutput) -> Self::Message {
        Self::follow_response(state)
    }

    fn feeds(hub: &mut Hub) -> &mut Feeds<Self> {
        &mut hub.tabs
    }
}

impl Followed for SettingsGet {
    type Request = pb::FollowSettingsRequest;
    type Asked = NoInput;
    type Key = ();
    type State = SettingsValues;
    type Message = pb::FollowSettingsResponse;

    fn asked(request: Self::Request) -> Result<NoInput, Invalid> {
        Self::follow_input(request)
    }

    fn resolve(NoInput {}: NoInput, _: &Caller, _: &mut App) -> Result<(), ControlError> {
        Ok(())
    }

    fn read((): &(), cx: &mut App) -> Result<SettingsValues, ControlError> {
        Ok(exec::settings_values(cx))
    }

    fn message(state: SettingsValues) -> Self::Message {
        Self::follow_response(state)
    }

    fn feeds(hub: &mut Hub) -> &mut Feeds<Self> {
        &mut hub.settings
    }
}

impl Followed for Theme {
    type Request = pb::FollowLookRequest;
    type Asked = ();
    type Key = ();
    type State = Look;
    type Message = pb::FollowLookResponse;

    fn asked(pb::FollowLookRequest {}: pb::FollowLookRequest) -> Result<(), Invalid> {
        Ok(())
    }

    fn resolve((): (), _: &Caller, _: &mut App) -> Result<(), ControlError> {
        Ok(())
    }

    fn read((): &(), cx: &mut App) -> Result<Look, ControlError> {
        Ok(look(cx))
    }

    fn message(state: Look) -> Self::Message {
        state.into()
    }

    fn feeds(hub: &mut Hub) -> &mut Feeds<Self> {
        &mut hub.look
    }
}
