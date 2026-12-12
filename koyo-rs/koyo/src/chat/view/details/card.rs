//! The chat's card as the window's right sidebar shows it (`shell/chat_details.rs`): a view of
//! its own the chat lends the shell, as it lends its controls to its pane's header, built again
//! as the chat changes while the shell isn't. It fills the sidebar and scrolls where its parts
//! are taller. What git says of where the chat works is read as it's drawn, so a card no
//! sidebar shows asks nothing.

use gpui_kit::{
    Context, Empty, InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
};

use super::super::ChatView;
use super::git_actions::keep_fresh;

pub struct Card {
    view: WeakEntity<ChatView>,
}

impl Card {
    /// The card of `view`.
    pub(in crate::chat) fn new(view: WeakEntity<ChatView>) -> Self {
        Card { view }
    }
}

impl Render for Card {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let drawn = self.view.update(cx, |view, cx| {
            keep_fresh(view, window, cx);
            super::card(view, cx)
        });
        div()
            .id("chat-details")
            .size_full()
            .overflow_y_scroll()
            .child(drawn.unwrap_or_else(|_| Empty.into_any_element()))
    }
}
