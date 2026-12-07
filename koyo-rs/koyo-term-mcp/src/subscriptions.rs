//! Resource subscriptions, both as `resources/subscribe` (2025-11-25) and as
//! `subscriptions/listen` streams (2026-07-28). A terminal resource is watched on the daemon
//! connection; an app resource by following its topic on the app. Either way the watch says
//! what changed, and each subscription passes on what it asked for.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use koyo_app_control::Topic;
use rmcp::ErrorData;
use rmcp::model::ResourceUpdatedNotificationParam;
use rmcp::service::{Peer, RequestContext, RoleServer, SubscriptionContext};
use tokio::sync::broadcast::error::RecvError;

use crate::resources::{self, Uri};
use crate::server::{Server, joined};
use crate::watch::{Change, Update};

impl Server {
    /// Watches `uris`, and the terminal list when `list`. A terminal resource or the list
    /// needs the daemon connection, whose events say what changed; an app resource needs its
    /// topic followed on the app. Nothing stays watched when either fails.
    pub(crate) async fn watch(
        &self,
        uris: Vec<Uri>,
        list: bool,
        context: &RequestContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        let (app, terminals): (Vec<Uri>, Vec<Uri>) =
            uris.into_iter().partition(|uri| matches!(uri, Uri::App(_)));
        if list || !terminals.is_empty() {
            let executor = self.executor(context).await?;
            let (watch, adding) = (Arc::clone(&self.inner.watch), terminals.clone());
            tokio::task::spawn_blocking(move || {
                for uri in &adding {
                    watch.add(uri, Some(&executor));
                }
            })
            .await
            .map_err(joined)?;
        }
        if app.is_empty() {
            return Ok(());
        }
        let Some(followed_app) = &self.inner.app else {
            for uri in &terminals {
                self.inner.watch.remove(uri);
            }
            return Err(ErrorData::resource_not_found("this host has no app", None));
        };
        for uri in &app {
            self.inner.watch.add(uri, None);
        }
        let topics: Vec<Topic> = topics(&app).into_iter().collect();
        let client = self.identity(context);
        let followed = (followed_app)
            .follow(client, topics, &self.inner.watch)
            .await;
        if let Err(error) = followed {
            for uri in app.iter().chain(&terminals) {
                self.inner.watch.remove(uri);
            }
            return Err(resources::app_error(&error));
        }
        Ok(())
    }

    /// Stops watching `uris`, and following the app topics no subscription needs any more.
    pub(crate) async fn unwatch(&self, uris: &[Uri]) {
        for uri in uris {
            self.inner.watch.remove(uri);
        }
        let wanted = self.inner.watch.app_topics();
        let unused: Vec<Topic> = (topics(uris).into_iter())
            .filter(|topic| !wanted.contains(topic))
            .collect();
        if let Some(app) = &self.inner.app {
            app.unfollow(unused).await;
        }
    }

    /// Forwards updates to the `resources/subscribe` subscriptions, from the first one on.
    pub(crate) fn forward(&self, peer: Peer<RoleServer>) {
        let mut forwarding = self.inner.forwarding.lock();
        if *forwarding {
            return;
        }
        *forwarding = true;
        let inner = Arc::clone(&self.inner);
        let mut changes = inner.watch.updates();
        tokio::spawn(async move {
            loop {
                let change = match changes.recv().await {
                    Ok(change) => change,
                    Err(RecvError::Lagged(_)) => continue,
                    Err(RecvError::Closed) => return,
                };
                let heard = heard(&change, &inner.subscribed.lock());
                for update in heard {
                    let sent = match update {
                        Update::List => peer.notify_resource_list_changed().await,
                        Update::Resource(uri) => {
                            let update = ResourceUpdatedNotificationParam::new(uri.text());
                            peer.notify_resource_updated(update).await
                        }
                    };
                    if sent.is_err() {
                        return;
                    }
                }
            }
        });
    }

    /// Serves one `subscriptions/listen` stream until the client cancels it.
    pub(crate) async fn listen_until_cancelled(
        &self,
        context: &SubscriptionContext,
    ) -> Result<(), ErrorData> {
        let accepted = context.accepted();
        let list = accepted.resources_list_changed == Some(true);
        let uris: Vec<Uri> = (accepted.resource_subscriptions.iter().flatten())
            .filter_map(|uri| Uri::parse(uri))
            .collect();
        let mut changes = self.inner.watch.updates();
        self.watch(uris.clone(), list, context.request_context())
            .await?;
        'listening: loop {
            let change = tokio::select! {
                () = context.cancelled() => break,
                change = changes.recv() => change,
            };
            let change = match change {
                Ok(change) => change,
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => break,
            };
            for update in change.updates.iter() {
                let sent = match update {
                    Update::List if list => context.sink().notify_resource_list_changed().await,
                    Update::Resource(uri) if uris.contains(uri) => {
                        context.sink().notify_resource_updated(uri.text()).await
                    }
                    _ => Ok(()),
                };
                if sent.is_err() {
                    break 'listening;
                }
            }
        }
        self.unwatch(&uris).await;
        Ok(())
    }
}

/// What the `resources/subscribe` subscriptions hear of `change`, `subscribed` holding how many
/// changes were said when each resource was subscribed to: the list's change, and the changes
/// of the resources subscribed to before `change` was said. One subscribed to since, while the
/// change waited to be passed on, hears only the changes after it.
fn heard(change: &Change, subscribed: &BTreeMap<Uri, u64>) -> Vec<Update> {
    (change.updates.iter())
        .filter(|update| match update {
            Update::List => true,
            Update::Resource(uri) => subscribed
                .get(uri)
                .is_some_and(|since| *since < change.number),
        })
        .cloned()
        .collect()
}

/// `uri` as a resource that can be subscribed to.
pub(crate) fn subscribable(uri: &str) -> Result<Uri, ErrorData> {
    (Uri::parse(uri).filter(Uri::subscribable))
        .ok_or_else(|| ErrorData::invalid_params(format!("{uri} can't be subscribed to"), None))
}

/// The app topics `uris` need.
fn topics(uris: &[Uri]) -> BTreeSet<Topic> {
    (uris.iter())
        .filter_map(|uri| match uri {
            Uri::App(resource) => Some(resource.topic()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::Watch;

    fn resource(text: &str) -> Update {
        Update::Resource(Uri::parse(text).unwrap())
    }

    fn uri(text: &str) -> Uri {
        Uri::parse(text).unwrap()
    }

    /// The app's workspace changes, covering the projects and the tabs; the tabs are subscribed
    /// to after that change is said and before it's passed on. They hear the next change, not
    /// that one.
    #[test]
    fn a_resource_subscribed_to_after_a_change_hears_only_the_changes_after_it() {
        let watch = Watch::new();
        let mut changes = watch.updates();
        let mut subscribed = BTreeMap::from([(uri("koyo://projects"), watch.said())]);
        watch.topic_changed(Topic::Workspace);
        subscribed.insert(uri("koyo://tabs"), watch.said());

        let before = changes.try_recv().unwrap();
        assert_eq!(heard(&before, &subscribed), [resource("koyo://projects")]);
        watch.topic_changed(Topic::Workspace);
        let after: BTreeSet<Update> = heard(&changes.try_recv().unwrap(), &subscribed)
            .into_iter()
            .collect();
        assert_eq!(
            after,
            BTreeSet::from([resource("koyo://projects"), resource("koyo://tabs")])
        );
    }
}
