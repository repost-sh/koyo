//! The model menu (`docs/chat.md` 5.3): grouped by provider for new chats (with each provider's
//! icon in front of every model and dividers between groups), and locked to the chat's starting
//! provider once its thread exists. Below the models sits Fast's switch when the active model
//! supports it.

use gpui_kit::assets::IconName;
use gpui_kit::{
    Action, App, Context, Div, Focusable as _, InteractiveElement as _, KeyBinding, SharedString,
    Window, actions,
};
use koyo_agent::methods::{Catalog, Model};
use koyo_agent::words::{context_window_label, row_name};

use super::footer::COMPOSER;
use super::{ChatComposer, ComposerEvent};
use crate::chat::chosen::Settings;
use crate::menu::MenuItem;
use crate::providers;

actions!(chat, [OpenModelMenu, ToggleFast]);

/// The chat is now on `model` of `provider`.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = chat, no_json)]
pub(super) struct SetModel {
    pub(super) provider: String,
    pub(super) model: String,
}

/// The chat's context window is now `0` tokens.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = chat, no_json)]
pub(super) struct SetContextWindow(pub(super) u64);

pub(super) fn bind_keys(cx: &mut App) {
    let always = format!("{COMPOSER} > Input");
    cx.bind_keys([KeyBinding::new(
        "ctrl-m",
        OpenModelMenu,
        Some(always.as_str()),
    )]);
}

/// What a model's row says.
fn row_label(model: &Model) -> SharedString {
    row_name(model).into()
}

/// Builds the model menu items across borrowed `groups` (one group for a started chat, all ready
/// providers for a new chat), each model preceded by its provider's icon, plus Fast when supported.
pub(in crate::chat) fn grouped_rows(
    groups: &[(&str, &Catalog)],
    settings: &Settings,
    dark: bool,
) -> (Vec<MenuItem>, usize) {
    let total: usize = groups.iter().map(|(_, catalog)| catalog.models.len()).sum();
    let mut items = Vec::with_capacity(total + 1);
    let mut active_index = 0usize;
    let active_model = groups
        .iter()
        .find(|(provider, _)| *provider == settings.provider)
        .and_then(|(_, catalog)| settings.model_in(catalog));
    for (group_index, (provider, catalog)) in groups.iter().enumerate() {
        let icon = providers::favicon(provider, dark);
        for (model_index, model) in catalog.models.iter().enumerate() {
            let chosen = *provider == settings.provider
                && active_model.is_some_and(|current| current.id == model.id);
            if chosen {
                active_index = items.len();
            }
            let item = MenuItem::new(
                None,
                row_label(model),
                Box::new(SetModel {
                    provider: (*provider).to_owned(),
                    model: model.id.clone(),
                }),
            )
            .image(icon.clone())
            .checked(chosen)
            .apart(group_index > 0 && model_index == 0);
            items.push(item);
        }
    }
    if active_model.is_some_and(|model| model.fast) {
        items.push(
            MenuItem::new(Some(IconName::Zap), "Fast", Box::new(ToggleFast))
                .switch(settings.fast)
                .apart(true),
        );
    }
    if let Some(model) =
        active_model.filter(|model| !model.selectable_context_windows().is_empty())
    {
        let active_window = settings.context_window_on(model);
        for (index, &tokens) in model.selectable_context_windows().iter().enumerate() {
            let label: SharedString = format!("{} context", context_window_label(tokens)).into();
            items.push(
                MenuItem::new(None, label, Box::new(SetContextWindow(tokens)))
                    .checked(active_window == Some(tokens))
                    .apart(index == 0),
            );
        }
    }
    (items, active_index)
}

impl ChatComposer {
    /// Providers offered by the model menu right now (only the chat's own provider once started).
    #[cfg(test)]
    pub(super) fn menu_providers(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<String> {
        if self.thread.is_none() {
            self.warm_catalogs(window, cx);
        }
        self.borrow_menu_groups(cx)
            .into_iter()
            .map(|(provider, _)| provider.to_owned())
            .collect()
    }

    fn borrow_menu_groups<'a>(&'a self, cx: &'a App) -> Vec<(&'a str, &'a Catalog)> {
        if self.thread.is_some() {
            let catalog = self.catalog.read(cx);
            return if catalog.models.is_empty() {
                Vec::new()
            } else {
                vec![(self.settings.provider.as_str(), catalog)]
            };
        }
        let mut groups: Vec<(&str, &Catalog)> = Vec::new();
        for (provider, entity) in &self.ready_catalogs {
            let catalog = entity.read(cx);
            if !catalog.models.is_empty() {
                groups.push((provider.as_str(), catalog));
            }
        }
        if !groups
            .iter()
            .any(|(provider, _)| *provider == self.settings.provider)
        {
            let active = self.catalog.read(cx);
            if !active.models.is_empty() {
                groups.insert(0, (self.settings.provider.as_str(), active));
            }
        }
        groups
    }

    /// Opens the menu on the model the chat is on, or closes it.
    pub(super) fn toggle_model_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model_menu.is_open(cx) {
            self.model_menu.close(cx);
            return;
        }
        if self.thread.is_none() {
            self.warm_catalogs(window, cx);
        }
        let (items, at) = {
            let groups = self.borrow_menu_groups(cx);
            if groups.is_empty() {
                return;
            }
            grouped_rows(&groups, &self.settings, providers::dark(cx))
        };
        self.suggest = None;
        let target = self.focus_handle(cx);
        self.model_menu
            .toggle(|_| items, Some(at), &target, window, cx);
        window.focus(&target, cx);
        cx.notify();
    }

    fn set_model(&mut self, provider: &str, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let switching = provider != self.settings.provider;
        if switching {
            if self.thread.is_some() {
                return;
            }
            self.switch_catalog(provider, cx);
        }
        let catalog = self.catalog.read(cx);
        let default_mode = catalog.default_mode;
        let Some(model) = catalog.model(Some(id)).cloned() else {
            return;
        };
        if switching {
            provider.clone_into(&mut self.settings.provider);
            self.sync_provider_state(cx);
        }
        let can_plan = self.capabilities.plan;
        self.change_settings(
            |settings| {
                settings.with_model(&model, default_mode);
                if switching {
                    settings.plan &= can_plan;
                }
            },
            cx,
        );
        if switching {
            self.effort_menu.close(cx);
            self.update_placeholder(window, cx);
            self.search(cx);
            cx.emit(ComposerEvent::ProviderChanged(provider.to_owned()));
            cx.notify();
        }
    }

    fn toggle_fast(&mut self, cx: &mut Context<Self>) {
        let model = self.settings.model_in(self.catalog.read(cx));
        if model.is_some_and(|model| model.fast) {
            self.change_settings(|settings| settings.fast = !settings.fast, cx);
        }
    }

    fn set_context_window(&mut self, tokens: u64, cx: &mut Context<Self>) {
        let model = self.settings.model_in(self.catalog.read(cx));
        if model.is_some_and(|model| model.context_windows.contains(&tokens)) {
            self.change_settings(|settings| settings.context_window = Some(tokens), cx);
        }
    }

    /// `column`, which hears what the menu and its key say.
    pub(super) fn hears_model_menu(column: Div, cx: &mut Context<Self>) -> Div {
        column
            .on_action(cx.listener(|this, _: &OpenModelMenu, window, cx| {
                this.toggle_model_menu(window, cx);
            }))
            .on_action(cx.listener(|this, set: &SetModel, window, cx| {
                this.set_model(&set.provider, &set.model, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleFast, _, cx| this.toggle_fast(cx)))
            .on_action(cx.listener(|this, set: &SetContextWindow, _, cx| {
                this.set_context_window(set.0, cx);
            }))
    }
}
