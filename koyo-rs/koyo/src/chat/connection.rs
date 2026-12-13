//! Reaching the agent host: the first time a chat needs it, again after a connection ended, each
//! wait longer while it can't be reached and none longer than until it's back (`hosts::Retry`), and, for this machine's, in place of
//! another build's once the person chose that. Once it answers, the threads it lists are what the
//! chats hold. How each attempt went is told to the hosts registry, which says how the host's
//! link stands (`docs/remote.md` 10.5), and a member's that can't be reached is spoken of in its
//! words, as its terminals are (`Chats::why`).

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Context, SharedString, WeakEntity};
use koyo_agent::client::ClientError;
use koyo_agent::protocol::methods::{Empty, ThreadsWatch};
use koyo_agent::protocol::model::ThreadSummary;
use koyo_gateway_control::Service;

use super::{Chats, ChatsEvent, Connection};
use crate::hosts::{self, Heard, Host, Hosts, Retry};

impl Chats {
    /// Reaches the host unless it's reached, or being reached.
    pub fn connect(&mut self, cx: &mut Context<Self>) {
        if matches!(self.connection, Connection::Idle) {
            self.reach(Duration::ZERO, cx);
        }
    }

    /// Stops this machine's host of another build and starts this one's, as the person chose:
    /// its running turns stop. Only this machine's host meets another build, which another
    /// machine's is to its Koyo.
    pub fn replace_host(&mut self, cx: &mut Context<Self>) {
        let Some(own) = self.own_host(cx).cloned() else {
            return;
        };
        self.connection = Connection::Connecting;
        cx.notify();
        let stopping = cx.background_spawn(async move { own.replace() });
        self.connecting = Some(cx.spawn(async move |this, cx| {
            let stopped = stopping.await;
            this.update(cx, |this, cx| match stopped {
                Ok(()) => this.reach(Duration::ZERO, cx),
                Err(error) => this.failed(&error, cx),
            })
            .ok();
        }));
    }

    /// Asks the host for its threads after `wait`, over and over until it answers, then opens
    /// what was open before: the way back from any connection that ended.
    pub(super) fn reach(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return;
        };
        self.connection = Connection::Connecting;
        cx.notify();
        let mut retry = Retry::of(&self.on, cx);
        self.connecting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            loop {
                let asking = Arc::clone(&client);
                let listed = cx
                    .background_spawn(async move { asking.request::<ThreadsWatch>(&Empty {}) })
                    .await;
                let again = this.update(cx, |this, cx| this.listed(listed, cx));
                if !again.unwrap_or(false) {
                    return;
                }
                retry.wait(cx).await;
            }
        }));
    }

    /// Takes in the host's list of threads; whether to ask again.
    pub(super) fn listed(
        &mut self,
        listed: Result<Vec<ThreadSummary>, ClientError>,
        cx: &mut Context<Self>,
    ) -> bool {
        let word = if listed.is_ok() { Heard::Up } else { Heard::Failed };
        hosts::heard(cx, &self.on, Service::Chats, word);
        let summaries = match listed {
            Ok(summaries) => summaries,
            Err(ClientError::OtherBuild) => {
                self.connection = Connection::OtherBuild;
                cx.emit(ChatsEvent::Unreached);
                cx.notify();
                return false;
            }
            Err(error @ ClientError::Mismatch(_)) => {
                self.failed(&error, cx);
                return false;
            }
            Err(error) => {
                self.failed(&error, cx);
                return true;
            }
        };
        self.summaries = (summaries.into_iter())
            .map(|summary| (summary.id.clone(), summary))
            .collect();
        self.connection = Connection::Connected;
        self.refresh_catalogs(cx);
        for thread in self.threads.values().filter_map(WeakEntity::upgrade) {
            self.open(thread, cx);
        }
        self.reshow_clis(cx);
        self.summaries_changed(cx);
        cx.notify();
        false
    }

    fn failed(&mut self, error: &ClientError, cx: &mut Context<Self>) {
        log::warn!("can't reach the agent host: {error}");
        self.connection = Connection::Failed(self.why(error, cx));
        cx.emit(ChatsEvent::Unreached);
        cx.notify();
    }

    /// What a person reads of `error`, which asking the host came to: a connection to a member's
    /// host lost or never made is `Host::unreached`, "Can't reach {host}.", as its terminals say
    /// it, the sockets and addresses being the log's; anything else, and all of this machine's
    /// host, in the error's own words.
    pub(super) fn why(&self, error: &ClientError, cx: &App) -> SharedString {
        let lost = matches!(error, ClientError::Closed | ClientError::Io(_));
        let unreached = (Hosts::global(cx).get(&self.on))
            .filter(|_| lost)
            .and_then(Host::unreached);
        unreached.unwrap_or_else(|| error.to_string().into())
    }
}
