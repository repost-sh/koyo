//! Topics a client follows (`docs/app-control.md` 7): the shell's and the settings' changes
//! mark the topics they may touch, and every 100 ms the marked topics are read again; those
//! whose reads came out different are told to their followers, which read them again
//! themselves. Each topic is read once for each sight its followers have, as each sees it, so a
//! held follower hears only when what its seat sees changed. A follower whose connection has
//! gone, or who may no longer read, stops hearing.

use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::time::Duration;

use gpui_kit::{App, AsyncApp, Subscription};
use koyo_app_control::{ControlError, Scope, Topic};

use super::caller::Sight;
use super::seen::Seen;
use super::{Answer, Caller, Control, exec, gate};
use crate::settings;

/// How a follower hears of a change: false once it can't, as its connection has gone.
pub(crate) type Sink = Box<dyn Fn(Topic) -> bool + Send>;

/// How long changes gather before the topics they marked are read again.
pub(crate) const BATCH: Duration = Duration::from_millis(100);

/// A connection following topics.
struct Follower {
    connection: u64,
    caller: Caller,
    topics: BTreeSet<Topic>,
    sink: Sink,
}

/// The followers, and what their topics read last.
#[derive(Default)]
pub(crate) struct Hub {
    followers: Vec<Follower>,
    /// Topics a change touched since they were read last.
    dirty: BTreeSet<Topic>,
    /// Whether a read of the marked topics is due.
    flushing: bool,
    /// What each followed topic read last to each sight its followers have, hashed.
    seen: HashMap<(Topic, Sight), u64>,
    /// Marks the topics as the window's shell changes.
    pub shell_observer: Option<Subscription>,
}

impl Hub {
    /// How many connections follow topics.
    #[cfg(test)]
    pub(crate) fn followers(&self) -> usize {
        self.followers.len()
    }
}

/// Has `connection` follow `topics` as well, each change told to `sink`.
pub(crate) fn subscribe(
    connection: u64,
    caller: &Caller,
    topics: &[Topic],
    sink: Sink,
    reply: Answer<()>,
    cx: &mut App,
) {
    match gate::grant(caller, cx) {
        Ok(grant) if grant.contains(&Topic::SCOPE) => {}
        Ok(_) => return reply(Err(ControlError::scope_denied(Topic::SCOPE))),
        Err(error) => return reply(Err(error)),
    }
    for &topic in topics {
        let key = (topic, caller.sight.clone());
        if !Control::get(cx).hub.seen.contains_key(&key) {
            let read = fingerprint(topic, &mut Seen::new(caller, cx));
            Control::get_mut(cx).hub.seen.insert(key, read);
        }
    }
    let hub = &mut Control::get_mut(cx).hub;
    match (hub.followers.iter_mut()).find(|follower| follower.connection == connection) {
        Some(follower) => follower.topics.extend(topics),
        None => hub.followers.push(Follower {
            connection,
            caller: caller.clone(),
            topics: topics.iter().copied().collect(),
            sink,
        }),
    }
    reply(Ok(()));
}

/// `connection` has gone: it follows nothing any more.
pub(crate) fn closed(connection: u64, cx: &mut App) {
    let hub = &mut Control::get_mut(cx).hub;
    hub.followers
        .retain(|follower| follower.connection != connection);
    forget_unfollowed(hub);
}

/// Followers who may no longer read stop hearing.
pub(crate) fn drop_refused(cx: &mut App) {
    let followers = std::mem::take(&mut Control::get_mut(cx).hub.followers);
    let kept: Vec<Follower> = (followers.into_iter())
        .filter(|follower| {
            gate::grant(&follower.caller, cx).is_ok_and(|grant| grant.contains(&Scope::Read))
        })
        .collect();
    let hub = &mut Control::get_mut(cx).hub;
    hub.followers = kept;
    forget_unfollowed(hub);
}

fn forget_unfollowed(hub: &mut Hub) {
    let followers = &hub.followers;
    hub.seen.retain(|(topic, sight), _| {
        (followers.iter()).any(|follower| follower.caller.sight == *sight && follower.topics.contains(topic))
    });
}

/// Something `topics` read may have changed: they're read again shortly, if anyone follows
/// them.
pub(crate) fn mark(topics: &[Topic], cx: &mut App) {
    if !cx.has_global::<Control>() {
        return;
    }
    let hub = &mut Control::get_mut(cx).hub;
    let followed = |topic: &&Topic| {
        hub.followers
            .iter()
            .any(|follower| follower.topics.contains(topic))
    };
    let marked: Vec<Topic> = topics.iter().filter(followed).copied().collect();
    hub.dirty.extend(marked);
    if hub.dirty.is_empty() || hub.flushing {
        return;
    }
    hub.flushing = true;
    cx.spawn(async move |cx: &mut AsyncApp| {
        cx.background_executor().timer(BATCH).await;
        cx.update(flush);
    })
    .detach();
}

/// Reads the marked topics again, once for each sight their followers have, and tells the
/// followers of each sight whose read changed.
fn flush(cx: &mut App) {
    let hub = &mut Control::get_mut(cx).hub;
    hub.flushing = false;
    let dirty = std::mem::take(&mut hub.dirty);
    for topic in dirty {
        let mut sights: Vec<Caller> = Vec::new();
        for follower in &Control::get(cx).hub.followers {
            let seen_by = |caller: &Caller| caller.sight == follower.caller.sight;
            if follower.topics.contains(&topic) && !sights.iter().any(seen_by) {
                sights.push(follower.caller.clone());
            }
        }
        for follower in sights {
            let read = fingerprint(topic, &mut Seen::new(&follower, cx));
            let hub = &mut Control::get_mut(cx).hub;
            let key = (topic, follower.sight.clone());
            if hub.seen.get(&key) == Some(&read) {
                continue;
            }
            hub.seen.insert(key, read);
            hub.followers.retain(|told| {
                told.caller.sight != follower.sight || !told.topics.contains(&topic) || (told.sink)(topic)
            });
        }
    }
    forget_unfollowed(&mut Control::get_mut(cx).hub);
}

/// What `topic`'s reads answer now, as `seen` sees them, hashed: every follower of one sight
/// sees the same, so one follower's read is every such follower's.
fn fingerprint(topic: Topic, seen: &mut Seen) -> u64 {
    let read = match topic {
        Topic::App => vec![exec::status_value(seen)],
        Topic::Workspace => vec![exec::projects_value(seen), exec::tabs_value(seen)],
        Topic::Settings => vec![exec::settings_value(seen)],
    };
    let mut hasher = DefaultHasher::new();
    for answer in read {
        match answer {
            Ok(value) => value.to_string().hash(&mut hasher),
            Err(error) => error.message.hash(&mut hasher),
        }
    }
    hasher.finish()
}

/// Marks the topics the settings feed whenever a setting changes, and applies a change of
/// the control policy.
pub(crate) fn follow_settings(cx: &mut App) -> Subscription {
    settings::observe_app(cx, |cx| {
        mark(&[Topic::App, Topic::Settings], cx);
        super::policy_changed(cx);
    })
}
