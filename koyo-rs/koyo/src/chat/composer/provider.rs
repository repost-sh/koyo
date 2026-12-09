//! Provider and catalog lifecycle on [`ChatComposer`]: keeping cached capabilities and setup
//! banner state in sync without touching host entities during `render()`, warming ready provider
//! catalogs for new chats, and switching providers cleanly.

use gpui_kit::{Context, Entity, Subscription, Window};
use koyo_agent::protocol::methods::{Catalog, ProviderCapabilities};
use koyo_daemon::harnesses::Harness;

use super::notes::SetupNote;
use super::{ChatComposer, ComposerEvent};
use crate::chat::catalog::{capabilities_in, status_of};
use crate::place::HostId;
use crate::remote_access::remote_access;

impl ChatComposer {
    /// Cached capabilities of the chat's active provider.
    pub(super) fn capabilities(&self) -> ProviderCapabilities {
        self.capabilities
    }

    /// Recomputes cached capabilities and setup banner state from `chats.providers()`, and, on
    /// a host, from its record of bringing Koyo's copy of the provider's harness there, returning
    /// whether either changed.
    pub(super) fn sync_provider_state(&mut self, cx: &mut Context<Self>) -> bool {
        let chats = self.chats.read(cx);
        let (providers, on) = (chats.providers().clone(), chats.host());
        let named = crate::hosts::Hosts::global(cx).get(&on).map(crate::hosts::Host::name);
        let host = named.unwrap_or_default().to_owned();
        let bringing = match (on, self.settings.provider.parse::<Harness>()) {
            (HostId::Member(device), Ok(harness)) => {
                remote_access(cx).read(cx).bringing(device, harness).cloned()
            }
            _ => None,
        };
        let statuses = providers.read(cx);
        let capabilities = capabilities_in(statuses, &self.settings.provider);
        let status = status_of(statuses, &self.settings.provider);
        let setup_note = SetupNote::of(&self.settings.provider, status, &host, bringing.as_ref());
        let changed = self.capabilities != capabilities || self.setup_note != setup_note;
        self.capabilities = capabilities;
        self.setup_note = setup_note;
        changed
    }

    /// Follows the pool's records of the harnesses, as remote access keeps them, so a host's
    /// record of bringing the provider's harness there reaches the setup banner as it changes.
    pub(super) fn observe_harness_records(cx: &mut Context<Self>) -> Subscription {
        cx.observe(&remote_access(cx), |this, _, cx| {
            if this.sync_provider_state(cx) {
                cx.notify();
            }
        })
    }

    /// Subscribes to `catalog` so updates close open menus and refresh slash commands.
    pub(super) fn observe_catalog(
        catalog: &Entity<Catalog>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.observe(catalog, |this, _, cx| {
            this.model_menu.close(cx);
            this.effort_menu.close(cx);
            this.search(cx);
            cx.notify();
        })
    }

    /// Pre-warms catalogs for every ready provider while this is still a new chat, and reconciles
    /// the active provider if the host doesn't register it (e.g. `KOYO_AGENT_PROVIDER=fake`).
    pub(super) fn warm_catalogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread.is_some() {
            self.ready_catalogs.clear();
            return;
        }
        let fallback = self
            .chats
            .read(cx)
            .fallback_provider(&self.settings.provider, cx);
        if let Some(provider) = fallback {
            self.apply_provider(&provider, window, cx);
        }
        let ready = self
            .chats
            .update(cx, |chats, cx| chats.ready_catalogs(&self.cwd, cx));
        self.ready_catalogs = ready;
    }

    /// Switches this composer's active catalog to `provider`, reusing a warm catalog when held.
    pub(super) fn switch_catalog(&mut self, provider: &str, cx: &mut Context<Self>) {
        let catalog = self
            .ready_catalogs
            .iter()
            .find(|(id, _)| id == provider)
            .map_or_else(
                || {
                    self.chats
                        .update(cx, |chats, cx| chats.catalog(provider, &self.cwd, cx))
                },
                |(_, entity)| entity.clone(),
            );
        self._catalog = Self::observe_catalog(&catalog, cx);
        self.catalog = catalog;
    }

    /// Transitions an unsent composer to `provider`, syncing its catalog, cached capabilities,
    /// setup banner, placeholder, and tab favicon.
    pub(super) fn apply_provider(
        &mut self,
        provider: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switch_catalog(provider, cx);
        provider.clone_into(&mut self.settings.provider);
        self.sync_provider_state(cx);
        self.settings.plan &= self.capabilities.plan;
        self.effort_menu.close(cx);
        self.update_placeholder(window, cx);
        self.search(cx);
        cx.emit(ComposerEvent::ProviderChanged(provider.to_owned()));
        cx.notify();
    }

    /// Updates the textarea placeholder to reflect what is asked and which provider is active.
    pub(super) fn update_placeholder(&self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = self.asked.placeholder(&self.settings.provider);
        self.text
            .update(cx, |text, cx| text.set_placeholder(placeholder, window, cx));
    }
}
