//! The app's side of the server (`docs/app-control.md` 2, 7): app tool calls and resource
//! reads through the session's [`Relay`], `app_launch`, and the resources the subscriptions
//! need followed, whose changes become resource updates. When the connection to the app ends
//! while resources are followed, they're followed again with backoff until the app answers,
//! the app refuses this client, or nothing is followed any more.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::Duration;

use koyo_app_api::{
    CallError, ClientInfo, Command, ControlError, ErrorCode, take_request_id,
};
use parking_lot::Mutex;
use rmcp::model::CallToolResult;
use serde_json::Value;
use tokio::sync::Notify;

use crate::launch::{self, Launcher};
use crate::resources::AppResource;
use crate::server::Lists;
use crate::socket::{Connect, Notice, NoticeSink, Relay};
use crate::tools;
use crate::watch::Watch;

/// The first wait before following the app again, doubled up to [`LAST_RETRY`].
const FIRST_RETRY: Duration = Duration::from_millis(250);
const LAST_RETRY: Duration = Duration::from_secs(5);

pub struct App {
    relay: Arc<Relay>,
    inbox: Arc<Inbox>,
    launcher: Option<Launcher>,
    lists: Lists,
    /// Whether the app's notices are forwarded to the watch yet.
    forwarding: AtomicBool,
}

/// The relay's notices, gathered until the forwarder takes them.
#[derive(Default)]
struct Inbox {
    pending: Mutex<Pending>,
    wake: Notify,
    /// The session ended: the forwarder stops.
    closed: AtomicBool,
}

#[derive(Default)]
struct Pending {
    changed: BTreeSet<AppResource>,
    lost: bool,
}

impl App {
    /// The app as `connect` reaches it, and `launcher` for `app_launch`, of which the
    /// operations `lists` says are served.
    pub fn new(connect: &Connect, launcher: Option<Launcher>, lists: Lists) -> App {
        let inbox = Arc::new(Inbox::default());
        let notices = Arc::clone(&inbox);
        let sink: NoticeSink = Arc::new(move |notice| {
            {
                let mut pending = notices.pending.lock();
                match notice {
                    Notice::Changed(resource) => {
                        pending.changed.insert(resource);
                    }
                    Notice::Lost(_) => pending.lost = true,
                }
            }
            notices.wake.notify_one();
        });
        App {
            relay: Arc::new(Relay::new(Arc::clone(connect), sink)),
            inbox,
            launcher,
            lists,
            forwarding: AtomicBool::new(false),
        }
    }

    /// Whether `app_launch` is this server's to answer.
    pub fn launches(&self) -> bool {
        self.launcher.is_some()
    }

    /// Which of the app's operations are served.
    pub fn lists(&self) -> Lists {
        self.lists
    }

    /// Answers `app_launch`, or `None` when the server has no launcher.
    pub async fn launch(&self) -> Option<CallToolResult> {
        let launched = self.launcher.as_ref()?.launch().await;
        Some(match launched {
            Ok(output) => tools::success(launch::summary(&output), output),
            Err(error) => tools::app_failure(&error),
        })
    }

    /// Carries out the app tool `name` for `client`, its `requestId` taken from the
    /// arguments and passed as the call's; blocks until the app answers.
    pub fn call(&self, client: &ClientInfo, name: &str, mut args: Value) -> CallToolResult {
        let answered = take_request_id(&mut args)
            .map_err(CallError::from)
            .and_then(|request_id| {
                let command = Command::parse(name, args)?;
                self.relay.call(client, request_id.as_ref(), command)
            });
        match answered {
            Ok(answered) => tools::app_success(answered),
            Err(error) => tools::app_failure(&error),
        }
    }

    /// `resource` for `client`: its latest state while it's followed, else read through its
    /// operation; blocks until the app answers.
    pub fn read(&self, client: &ClientInfo, resource: AppResource) -> Result<Value, CallError> {
        self.relay.read(client, resource)
    }

    /// Follows `resources` on the app for `client`; their changes reach `watch` from before
    /// the app is asked, so one that comes at once isn't missed.
    pub async fn follow(
        &self,
        client: ClientInfo,
        resources: Vec<AppResource>,
        watch: &Arc<Watch>,
    ) -> Result<(), CallError> {
        self.start_forwarding(watch);
        let relay = Arc::clone(&self.relay);
        blocking(move || relay.subscribe(&client, &resources)).await
    }

    /// Stops following `resources`.
    pub fn unfollow(&self, resources: &[AppResource]) {
        self.relay.unsubscribe(resources);
    }

    fn start_forwarding(&self, watch: &Arc<Watch>) {
        if self.forwarding.swap(true, Ordering::SeqCst) {
            return;
        }
        *self.inbox.pending.lock() = Pending::default();
        tokio::spawn(forward(
            Arc::clone(&self.inbox),
            Arc::clone(watch),
            Arc::downgrade(&self.relay),
        ));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.inbox.closed.store(true, Ordering::SeqCst);
        self.inbox.wake.notify_one();
    }
}

/// Turns the relay's notices into resource updates for as long as the session lives.
async fn forward(inbox: Arc<Inbox>, watch: Arc<Watch>, relay: Weak<Relay>) {
    loop {
        inbox.wake.notified().await;
        if inbox.closed.load(Ordering::SeqCst) {
            return;
        }
        let pending = std::mem::take(&mut *inbox.pending.lock());
        for resource in pending.changed {
            watch.app_changed(resource);
        }
        if pending.lost {
            follow_again(&inbox, &watch, &relay).await;
        }
    }
}

/// Connects again with backoff until the app follows the watched resources again, then says
/// every watched app resource may have changed. A loss on the new connection wakes the
/// forwarder for another round.
async fn follow_again(inbox: &Inbox, watch: &Watch, relay: &Weak<Relay>) {
    let mut delay = FIRST_RETRY;
    loop {
        tokio::time::sleep(delay).await;
        delay = (delay * 2).min(LAST_RETRY);
        if inbox.closed.load(Ordering::SeqCst) || watch.app_resources().is_empty() {
            return;
        }
        let Some(relay) = relay.upgrade() else {
            return;
        };
        match blocking(move || relay.resubscribe()).await {
            Ok(()) => {
                watch.resumed();
                return;
            }
            Err(error) if refused(&error) => {
                log::warn!("stopped following the app's resources until the next call: {error}");
                return;
            }
            Err(_) => {}
        }
    }
}

/// Whether the app said no to this client, so asking again soon would only bother the
/// person.
fn refused(error: &CallError) -> bool {
    matches!(
        error.refusal(),
        Some(ErrorCode::UserDeclined | ErrorCode::ScopeDenied | ErrorCode::ControlDisabled)
    )
}

/// Runs a blocking call of the relay's on a blocking thread.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, CallError> + Send + 'static,
) -> Result<T, CallError> {
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        ControlError::internal(format!("The MCP server's worker stopped: {error}"))
    })?
}
