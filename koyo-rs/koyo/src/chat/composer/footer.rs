//! The composer's footer (`docs/chat.md` 5.3), as the phone's composer has it: attach, what the
//! chat is set to, each a chip that changes it, how full the conversation is, and the send
//! button. On glass, attach and each chip stand on a capsule of glass of their own (`Pane`).
//!
//! What shows is what the thread says, so it's what the agent runs with: a change goes to the
//! host, and shows when the host says so, which is sooner than a person can tell. A chat with no
//! thread yet holds what it will start with.

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, ClickEvent, Context, Div, Focusable as _, Hsla,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, SharedString,
    Styled as _, Window, div, px,
};
use koyo_agent::client::ClientError;
use koyo_agent::methods::{Catalog, ThreadParams, ThreadsUpdate, TurnsCompact, UpdateParams};
use koyo_agent::model::Mode;
use koyo_agent::words::{context_window_label, mode_label, model_name};

use super::ChatComposer;
use super::model_menu::OpenModelMenu;
use crate::chat::chosen::Settings;
use crate::menu::{self, MenuItem};
use crate::providers;
use crate::shell::glass::Pane;
use crate::shell::glass;
use crate::theme::Palette;

/// The composer's context, where the keys that are its own all the time are bound.
pub(super) const COMPOSER: &str = "ChatComposer";
/// How wide the composer is before each of the chips says what it is, from the first: they're all
/// marks alone in a narrow pane, and the last of them goes first as one narrows.
pub(super) const ROOM_FOR_LABELS: [f32; 3] = [340., 420., 480.];

/// How much the agent may do without asking is now this.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = chat, no_json)]
pub(super) struct SetPermission(pub(super) Mode);

/// How many chips say what they are in a composer `width` wide.
pub(super) fn labels_fitting(width: Pixels) -> usize {
    ROOM_FOR_LABELS
        .iter()
        .filter(|room| width >= px(**room))
        .count()
}

fn mode_mark(mode: Mode) -> IconName {
    match mode {
        Mode::Ask => IconName::Hand,
        Mode::AcceptEdits => IconName::FilePen,
        Mode::Auto => IconName::WandSparkles,
        Mode::FullAccess => IconName::ShieldAlert,
    }
}

/// The modes on offer, with a check in place of the mark of the one the chat is in.
fn permission_rows(current: Mode, can_auto: bool) -> Vec<MenuItem> {
    let offered = Mode::ALL
        .into_iter()
        .filter(|mode| *mode != Mode::Auto || can_auto);
    offered
        .map(|mode| {
            let icon = if mode == current {
                IconName::Check
            } else {
                mode_mark(mode)
            };
            MenuItem::new(Some(icon), mode_label(mode), Box::new(SetPermission(mode)))
        })
        .collect()
}

fn chip_base(id: &'static str, color: Hsla, cx: &App) -> Button {
    glass(id, color, cx).small().rounded_full().tab_stop(false)
}

/// One thing the chat is set to, and what changes it.
pub(super) fn chip(
    id: &'static str,
    mark: IconName,
    label: Option<SharedString>,
    color: Hsla,
    cx: &App,
) -> Button {
    chip_base(id, color, cx)
        .icon(mark)
        .when_some(label, Button::label)
}

impl ChatComposer {
    /// Changes what the chat is set to.
    pub(super) fn change_settings(
        &mut self,
        change: impl FnOnce(&mut Settings),
        cx: &mut Context<Self>,
    ) {
        let mut changed = self.settings.clone();
        change(&mut changed);
        if changed == self.settings {
            return;
        }
        let Some(thread) = &self.thread else {
            self.settings = changed;
            cx.notify();
            return;
        };
        let params = self
            .settings
            .changes(&changed, thread.read(cx).id().clone());
        self.update_thread(params, cx);
    }

    /// Asks the host to change the thread, after anything else asked of it.
    pub(super) fn update_thread(&mut self, params: UpdateParams, cx: &mut Context<Self>) {
        #[cfg(test)]
        self.updated.push(params.clone());
        self.ask::<ThreadsUpdate>(params, cx);
    }

    /// Whatever `asked` said back is no one's business, but why it didn't happen is a person's.
    pub(super) fn when_said<T: 'static>(
        &mut self,
        asked: impl Future<Output = Result<T, ClientError>> + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.error.take().is_some() {
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            if let Err(why) = asked.await {
                log::warn!("what was asked of a chat: {why}");
                this.update(cx, |this, cx| {
                    this.error = Some(this.chats.read(cx).why(&why, cx));
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    /// Asks the agent to summarize the conversation so far, if supported by its provider.
    pub(super) fn compact(&mut self, cx: &mut Context<Self>) {
        if !self.capabilities().compact {
            return;
        }
        if let Some(thread_id) = self.thread_id(cx) {
            self.ask::<TurnsCompact>(ThreadParams { thread_id }, cx);
        }
    }

    /// What the model goes by, or its id if the catalog doesn't list it: the chat's own, or else
    /// the one the agent's settings run.
    pub(super) fn model_label(&self, catalog: &Catalog) -> SharedString {
        let model = self.settings.model.as_deref();
        match (self.settings.model_in(catalog), catalog.model_id(model)) {
            (Some(model), _) => {
                let name = model_name(model);
                let extra = self
                    .settings
                    .context_window_on(model)
                    .filter(|window| Some(*window) != model.default_context_window());
                match extra {
                    Some(window) => format!("{name} · {}", context_window_label(window)).into(),
                    None => name.to_owned().into(),
                }
            }
            (None, Some(id)) => id.to_owned().into(),
            (None, None) => "Model".into(),
        }
    }

    fn attach_chip(&self, p: Palette, cx: &Context<Self>) -> Button {
        chip("chat-attach", IconName::Plus, None, p.muted, cx)
            .tooltip("Attach files or images")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.choose_files(cx)))
    }

    fn model_chip(&self, catalog: &Catalog, p: Palette, cx: &Context<Self>) -> AnyElement {
        let labelled = self.labels >= 1;
        let label = labelled.then(|| self.model_label(catalog));
        let button = if self.settings.fast {
            chip("chat-model", IconName::Zap, label, p.muted, cx)
        } else {
            chip_base("chat-model", p.muted, cx).child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(providers::icon(&self.settings.provider, 13., cx))
                    .when_some(label, gpui_kit::ParentElement::child),
            )
        }
        .dropdown_caret(labelled)
        .tooltip_with_action("Model", &OpenModelMenu, None);
        let pressed = cx.listener(|this, _, window, cx| this.toggle_model_menu(window, cx));
        self.model_menu.wraps(button, pressed).into_any_element()
    }

    fn permission_chip(
        &self,
        catalog: &Catalog,
        p: Palette,
        cx: &App,
    ) -> Option<impl IntoElement + use<>> {
        let mode = self.settings.mode(catalog)?;
        let color = if mode == catalog.default_mode.unwrap_or(Mode::Ask) {
            p.muted
        } else {
            p.text
        };
        let labelled = self.labels >= 3;
        let can_auto = self.settings.can_auto(catalog);
        let trigger = chip(
            "chat-permission",
            mode_mark(mode),
            labelled.then(|| mode_label(mode).into()),
            color,
            cx,
        )
        .dropdown_caret(labelled)
        .tooltip("What the agent may do without asking");
        Some(menu::dropdown(
            "chat-permission-menu",
            trigger,
            self.focus_handle(cx),
            move |_| permission_rows(mode, can_auto),
        ))
    }

    pub(super) fn toggle_plan(&mut self, cx: &mut Context<Self>) {
        if !self.capabilities().plan {
            return;
        }
        self.change_settings(|settings| settings.plan = !settings.plan, cx);
    }

    /// The footer, attach and its chips raised on `pane`.
    pub(super) fn footer(
        &self,
        typed: &str,
        pane: &Pane,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let catalog = self.catalog.read(cx);
        let effort = self.effort_chip(catalog, p, cx);
        let permission = self.permission_chip(catalog, p, cx);
        div()
            .flex()
            .items_center()
            .gap_1p5()
            .child(pane.raise(self.attach_chip(p, cx)))
            .child(pane.raise(self.model_chip(catalog, p, cx)))
            .children(effort.map(|chip| pane.raise(chip)))
            .children(permission.map(|chip| pane.raise(chip)))
            .child(div().flex_1())
            .children(self.context_ring(p, cx))
            .child(self.send_or_stop(typed, p, cx))
    }

    /// `column`, which hears what the footer's keys, chips and menus say.
    pub(super) fn hears_footer(column: Div, cx: &mut Context<Self>) -> Div {
        column
            .on_action(
                cx.listener(|this, permission: &SetPermission, _: &mut Window, cx| {
                    let mode = permission.0;
                    this.change_settings(|settings| settings.permission = Some(mode), cx);
                }),
            )
    }
}
