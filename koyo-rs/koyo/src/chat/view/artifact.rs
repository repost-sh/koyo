//! Artifact preview and review overlay over a chat: shows a structured Markdown artifact written
//! by the agent with "Open in tab", plus "Approve & Proceed" / "Request Changes" when the agent
//! requested feedback. Esc or × closes it.

use std::path::PathBuf;

use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, KeyBinding, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, Window, actions, deferred, div, px,
};
use koyo_agent::ids::MessageId;
use koyo_agent::methods::Delivery;
use koyo_agent::model::Prompt;
use koyo_agent::swarm::Artifact;

use super::{ChatView, ChatViewEvent};
use crate::chat::rows::word_button;
use crate::shell::{cut_to_fit, icon_button};
use crate::theme::{self, Palette};

actions!(chat, [CloseArtifact]);

const KEYS: &str = "ChatArtifact";
const ROUND: f32 = 16.;
const HEAD: f32 = 44.;

pub(in crate::chat) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseArtifact, Some(KEYS))]);
}

/// State of the Artifact preview overlay while open over a chat.
pub(in crate::chat) struct ArtifactOverlay {
    focus: FocusHandle,
    path: String,
}

impl ChatView {
    /// Opens the artifact at `path` over the chat.
    pub(in crate::chat) fn open_artifact(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.artifact = Some(ArtifactOverlay { focus, path });
        cx.notify();
    }

    /// Closes the artifact overlay and restores focus to the chat.
    pub(super) fn close_artifact(
        &mut self,
        _: &CloseArtifact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.artifact = None;
        window.focus(&self.focus_handle(cx), cx);
        cx.notify();
    }

    /// The artifact overlay over the chat, if open.
    pub(super) fn artifact_over(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let overlay = self.artifact.as_ref()?;
        let replica = self.showing()?.thread.read(cx).replica()?;
        let artifact = replica
            .thread
            .artifacts
            .iter()
            .find(|item| item.path == overlay.path)?;
        let p = theme::palette(cx);
        let head = self.artifact_head(artifact, p, cx);
        let body = artifact
            .content
            .clone()
            .unwrap_or_else(|| artifact.summary.clone().unwrap_or_default());
        let over = div()
            .id("chat-artifact")
            .debug_selector(|| "chat-artifact".into())
            .track_focus(&overlay.focus)
            .key_context(KEYS)
            .on_action(cx.listener(Self::close_artifact))
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .bg(p.card)
            .child(head)
            .child(
                div()
                    .id("chat-artifact-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(ROUND))
                    .text_sm()
                    .text_color(p.text)
                    .child(TextView::markdown("chat-artifact-markdown", body)),
            )
            .when(artifact.request_feedback, |panel| {
                panel.child(self.artifact_review_bar(p, cx))
            });
        Some(deferred(over).with_priority(1).into_any_element())
    }

    fn artifact_head(&self, artifact: &Artifact, p: Palette, cx: &Context<Self>) -> Div {
        let path = PathBuf::from(&artifact.path);
        let open_tab = path.is_absolute().then(|| {
            word_button("chat-artifact-open-tab", "Open in tab", p).on_click(cx.listener(
                move |this, _: &ClickEvent, window, cx| {
                    this.close_artifact(&CloseArtifact, window, cx);
                    cx.emit(ChatViewEvent::OpenFile(path.clone()));
                },
            ))
        });
        let close = icon_button("chat-artifact-close", IconName::X, "Close", cx)
            .small()
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_artifact(&CloseArtifact, window, cx);
            }));
        div()
            .h(px(HEAD))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap_2()
            .pl(px(ROUND))
            .pr_2()
            .border_b_1()
            .border_color(p.hairline)
            .child(cut_to_fit(artifact.title.clone()).flex_1().min_w_0().text_sm().text_color(p.text))
            .children(open_tab)
            .child(close)
    }

    fn artifact_review_bar(&self, p: Palette, cx: &Context<Self>) -> Div {
        let approve = word_button("chat-artifact-approve", "Approve & Proceed", p).on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| {
                if let Some(id) = this.showing().map(|shown| shown.id.clone()) {
                    let prompt = Prompt {
                        message_id: MessageId::fresh(),
                        text: "Approved. Proceed.".to_owned(),
                        attachments: Vec::new(),
                    };
                    let sending = this.chats.read(cx).send(&id, prompt, Delivery::Auto);
                    cx.spawn(async move |_, _| {
                        if let Err(error) = sending.await {
                            log::warn!("approving artifact failed: {error}");
                        }
                    })
                    .detach();
                }
                this.close_artifact(&CloseArtifact, window, cx);
            }),
        );
        let feedback = word_button("chat-artifact-changes", "Request Changes", p).on_click(
            cx.listener(|this, _: &ClickEvent, window, cx| {
                this.close_artifact(&CloseArtifact, window, cx);
            }),
        );
        div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .gap_2()
            .px(px(ROUND))
            .py_2p5()
            .border_t_1()
            .border_color(p.hairline)
            .child(feedback)
            .child(approve)
    }
}
