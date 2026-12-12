//! What a checkout's chats can choose from (`docs/chat.md` 4.5.9): each provider's catalog for it,
//! asked for when first needed and refreshed when the host is reached or settings change; the host
//! answers from what it keeps. A checkout in a container that doesn't run yet has it asked for
//! once the container runs, as its chat is told what to do then (`docs/cloud.md` 4.2): the host
//! runs the provider there to answer. Held for as long as a tab shows it, and read as it's drawn,
//! as it seldom changes. How the host's providers stand is asked with it, and again each time
//! the host says it changed (`providers.changed`), as it does once the pool's account in use
//! reaches it, so a chat that asks to sign in stops by itself; Check again asks for what a host
//! can't tell of.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, Task, WeakEntity};
use koyo_agent::agent_client::AgentClient;
use koyo_agent::client::ClientError;
use koyo_agent::protocol::methods::{
    Catalog, CatalogParams, GetCatalog, ProviderCapabilities, ProviderState, ProviderStatus,
    ProvidersStatus, StatusParams,
};

use super::{Chats, ChatsEvent, Connection};
use crate::{providers, settings};

/// Status reported by the host for `provider` inside `statuses`, if known yet.
pub(super) fn status_of<'a>(statuses: &'a [ProviderStatus], provider: &str) -> Option<&'a ProviderStatus> {
    statuses.iter().find(|status| status.provider == provider)
}

/// Capabilities reported for `provider`'s chats in Koyo's chat view inside `statuses`,
/// defaulting to all before status arrives.
pub(super) fn capabilities_in(statuses: &[ProviderStatus], provider: &str) -> ProviderCapabilities {
    (status_of(statuses, provider).and_then(|status| status.chat_view.as_ref()))
        .map_or_else(ProviderCapabilities::all, |chat_view| chat_view.capabilities)
}

/// How asking the host how its providers stand goes (`providers.status`). One ask is out at a
/// time, as an answer may take the host a probe of a provider's CLI and answers come as they're
/// ready: so what's held is always the answer to the ask made last, never an earlier one that
/// came later. An ask made meanwhile is owed, and made once the one out is answered.
#[derive(Default)]
pub(super) enum ProvidersAsk {
    #[default]
    Idle,
    /// One is out.
    Out,
    /// One is out and another is owed, which has the host look again if any ask meant it to.
    Owed { refresh: bool },
}

impl ProvidersAsk {
    /// An ask is wanted, which has the host look again if `refresh`: whether it's made now, and
    /// not owed behind the one out.
    fn wanted(&mut self, refresh: bool) -> bool {
        let (next, now) = match *self {
            ProvidersAsk::Idle => (ProvidersAsk::Out, true),
            ProvidersAsk::Out => (ProvidersAsk::Owed { refresh }, false),
            ProvidersAsk::Owed { refresh: owed } => (
                ProvidersAsk::Owed {
                    refresh: owed || refresh,
                },
                false,
            ),
        };
        *self = next;
        now
    }

    /// The ask out was answered: whether the one owed has the host look again, if one is owed.
    fn answered(&mut self) -> Option<bool> {
        match std::mem::take(self) {
            ProvidersAsk::Owed { refresh } => Some(refresh),
            ProvidersAsk::Idle | ProvidersAsk::Out => None,
        }
    }
}

impl Chats {
    /// What the host last said of every provider (`providers.status`), which the views that
    /// show it observe: nothing before it said anything.
    pub fn providers(&self) -> &Entity<Vec<ProviderStatus>> {
        &self.providers
    }

    /// What the host last said of the provider it knows as `id`, under the settings it had
    /// then: none before it said anything.
    pub fn provider_status<'a>(&self, id: &str, cx: &'a App) -> Option<&'a ProviderStatus> {
        (self.providers.read(cx).iter()).find(|status| status.provider == id)
    }

    /// Returns the first registered provider when `provider` isn't registered by the host
    /// (for instance when `KOYO_AGENT_PROVIDER=fake` runs only `"fake"`).
    pub(super) fn fallback_provider(&self, provider: &str, cx: &App) -> Option<String> {
        let statuses = self.providers.read(cx);
        if statuses.is_empty() || statuses.iter().any(|status| status.provider == provider) {
            return None;
        }
        statuses.first().map(|status| status.provider.clone())
    }

    /// The catalog for `provider` in the checkout at `cwd`, fetched if not already populated: once
    /// its container runs, for a checkout in one that doesn't yet.
    pub(super) fn catalog(
        &mut self,
        provider: &str,
        cwd: &Path,
        cx: &mut Context<Self>,
    ) -> Entity<Catalog> {
        let key = (provider.to_owned(), cwd.to_owned());
        let existing = self.catalogs.get(&key).and_then(WeakEntity::upgrade);
        let (held, needs_fetch) = if let Some(held) = existing {
            let empty = held.read(cx).models.is_empty();
            (held, empty)
        } else {
            let held = cx.new(|_| Catalog::default());
            self.catalogs.insert(key, held.downgrade());
            (held, true)
        };
        if needs_fetch
            && !self.waiting.contains(cwd)
            && let Some(client) = self
                .client()
                .filter(|_| self.connection == Connection::Connected)
        {
            ask_for_catalog(&client, provider, cwd, held.clone(), cx);
        }
        held
    }

    /// Returns `(provider, catalog)` for every ready, enabled provider with Koyo's chat view in
    /// display order, fetching only catalogs that aren't already warm.
    pub(super) fn ready_catalogs(
        &mut self,
        cwd: &Path,
        cx: &mut Context<Self>,
    ) -> Vec<(String, Entity<Catalog>)> {
        let gemini_enabled = settings::get(cx).gemini_enabled;
        let mut ready: Vec<String> = self
            .providers
            .read(cx)
            .iter()
            .filter(|status| {
                status.chat_view.is_some() && providers::offered(status, gemini_enabled)
            })
            .map(|status| status.provider.clone())
            .collect();
        ready.sort_by_key(|id| providers::display_rank(id));
        ready
            .into_iter()
            .map(|provider| {
                let catalog = self.catalog(&provider, cwd, cx);
                (provider, catalog)
            })
            .collect()
    }

    /// Re-queries provider statuses and refreshes all currently open catalogs.
    pub(super) fn refresh_catalogs(&mut self, cx: &mut Context<Self>) {
        self.ask_for_provider(false, cx);
        self.refresh_open_catalogs(cx);
    }

    /// Refreshes every live catalog held by an open tab without re-querying `providers.status`,
    /// but those of checkouts whose container doesn't run yet.
    pub(super) fn refresh_open_catalogs(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return;
        };
        self.catalogs.retain(|(provider, cwd), held| {
            let held = held.upgrade();
            if let Some(held) = &held
                && !self.waiting.contains(cwd)
            {
                ask_for_catalog(&client, provider, cwd, held.clone(), cx);
            }
            held.is_some()
        });
    }

    /// The checkouts in a container that doesn't run yet are `waiting` from now on, as the
    /// window lists them: what a tab holds of one whose container runs now, which nothing asked
    /// for while it didn't, is asked for now.
    pub(crate) fn wait_for_containers(&mut self, waiting: HashSet<PathBuf>, cx: &mut Context<Self>) {
        let runs: Vec<PathBuf> = self.waiting.difference(&waiting).cloned().collect();
        self.waiting = waiting;
        let connected = self.connection == Connection::Connected;
        let Some(client) = self.client().filter(|_| connected) else {
            return;
        };
        for ((provider, cwd), held) in &self.catalogs {
            let held = held.upgrade().filter(|held| held.read(cx).models.is_empty());
            if let Some(held) = held
                && runs.contains(cwd)
            {
                ask_for_catalog(&client, provider, cwd, held, cx);
            }
        }
    }

    /// What a chat in the checkout at `cwd` on `provider` can run with: the catalog a tab showing
    /// it holds, which its composer goes by, or else the host's models and defaults, asked for now
    /// on a thread of its own without the folder's commands.
    pub(crate) fn ask_catalog(
        &mut self,
        provider: &str,
        cwd: &Path,
        cx: &mut Context<Self>,
    ) -> Task<Result<Catalog, ClientError>> {
        let key = (provider.to_owned(), cwd.to_owned());
        if let Some(held) = self.catalogs.get(&key).and_then(WeakEntity::upgrade) {
            let catalog = held.read(cx);
            if !catalog.models.is_empty() {
                return Task::ready(Ok(catalog.clone()));
            }
        }
        let Some(client) = self.client() else {
            return Task::ready(Err(ClientError::Closed));
        };
        self.connect(cx);
        let params = CatalogParams {
            provider: wire_provider(provider),
            cwd: cwd.to_string_lossy().into_owned(),
            commands: Some(false),
        };
        cx.background_spawn(async move { client.request::<GetCatalog>(&params) })
    }

    /// Asks the host for every provider's status (`providers.status`), once the ask out is
    /// answered if one is ([`ProvidersAsk`]). Refreshes open catalogs when a previously non-ready
    /// provider becomes ready, without re-entering `providers.status`.
    pub(super) fn ask_for_provider(&mut self, refresh: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return;
        };
        if !self.asking_providers.wanted(refresh) {
            return;
        }
        let held = self.providers.clone();
        let params = StatusParams { refresh };
        let asked = cx.background_spawn(async move { client.request::<ProvidersStatus>(&params) });
        cx.spawn(async move |chats, cx| {
            Self::providers_said(asked.await, &held, &chats, cx);
            let owed = |chats: &mut Self, cx: &mut Context<Self>| {
                if let Some(refresh) = chats.asking_providers.answered() {
                    chats.ask_for_provider(refresh, cx);
                }
            };
            chats.update(cx, owed).ok();
        })
        .detach();
    }

    /// Takes in the host's answer to how its providers stand, `said`, into `held`.
    fn providers_said(
        said: Result<Vec<ProviderStatus>, ClientError>,
        held: &Entity<Vec<ProviderStatus>>,
        chats: &WeakEntity<Self>,
        cx: &mut AsyncApp,
    ) {
        match said {
            Ok(statuses) => {
                let (changed, turned_up) = held.update(cx, |held, cx| {
                    if *held == statuses {
                        return (false, false);
                    }
                    let had_prior = !held.is_empty();
                    let turned_up = had_prior
                        && statuses.iter().any(|next| {
                            next.state == ProviderState::Ready
                                && !held.iter().any(|was| {
                                    was.provider == next.provider
                                        && was.state == ProviderState::Ready
                                })
                        });
                    held.clone_from(&statuses);
                    cx.notify();
                    (true, turned_up)
                });
                if changed {
                    cx.update(|cx| {
                        crate::accounts::providers_status_heard(&statuses, cx);
                    });
                    chats.update(cx, |_, cx| cx.emit(ChatsEvent::Providers)).ok();
                }
                if turned_up {
                    chats.update(cx, Chats::refresh_open_catalogs).ok();
                }
            }
            Err(error) => log::warn!("checking chat providers: {error}"),
        }
    }
}

fn wire_provider(provider: &str) -> Option<String> {
    (provider != providers::CLAUDE).then(|| provider.to_owned())
}

/// Asks the host for the catalog of `provider` in `cwd`, on its own thread as a first answer takes
/// a while. `held` only hears of an answer that says something new, as a menu open on it closes.
fn ask_for_catalog(
    client: &Arc<AgentClient>,
    provider: &str,
    cwd: &Path,
    held: Entity<Catalog>,
    cx: &mut Context<Chats>,
) {
    let client = Arc::clone(client);
    let params = CatalogParams {
        provider: wire_provider(provider),
        cwd: cwd.to_string_lossy().into_owned(),
        commands: None,
    };
    let asked = cx.background_spawn(async move { client.request::<GetCatalog>(&params) });
    cx.spawn(async move |_, cx| match asked.await {
        Ok(catalog) => held.update(cx, |held, cx| {
            if *held != catalog {
                *held = catalog;
                cx.notify();
            }
        }),
        Err(error) => log::warn!("what a chat can choose from: {error}"),
    })
    .detach();
}
