//! The composer while its chat's worktree moves to another host (`docs/hosts.md` 4.3, 6.3): from
//! the moment the move holds the worktree's chats until it ends no turn starts and no chat is
//! made there, and the composer is closed, a new chat's too, saying where the worktree goes
//! beside a spinner, as the worktree's row does.

use gpui_kit::{
    Context, Div, InteractiveElement as _, ParentElement as _, SharedString, Styled as _, div,
    px,
};

use super::{ChatComposer, RADIUS};
use crate::checklist::{Line, Mark};
use crate::shell::checklist::{self, Scale};
use crate::theme::{self, Palette};

/// How the move of the chat's worktree stands, as far as the composer goes.
pub(super) struct Moving {
    /// Whether a move holds the chats of the composer's folder (`folder.held`).
    held: bool,
    /// The host the worktree is under way to, as the window names it, while it is.
    to: Option<SharedString>,
}

impl Moving {
    /// Of a composer whose folder's chats a move holds, as `held` says, or doesn't.
    pub(super) fn new(held: bool) -> Self {
        Moving { held, to: None }
    }
}

impl ChatComposer {
    /// The chat's worktree is under way to the host the window calls `to`, or isn't.
    pub(in crate::chat) fn set_moving(&mut self, to: Option<SharedString>, cx: &mut Context<Self>) {
        if self.moving.to != to {
            self.moving.to = to;
            cx.notify();
        }
    }

    /// Follows whether a move holds the chats of its folder, as their host said.
    pub(super) fn follow_hold(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.moving.held != held {
            self.moving.held = held;
            cx.notify();
        }
    }

    /// What the composer says while it's closed: "Moving to buildbox", under way.
    pub(super) fn closed(&self) -> Option<Line> {
        self.moving.held.then(|| match &self.moving.to {
            Some(to) => Line::marked(Mark::Working, format!("Moving to {to}")),
            None => Line::marked(Mark::Working, "Moving"),
        })
    }
}

/// The composer closed, saying `says` beside its mark.
pub(super) fn closed_card(says: &Line, p: Palette) -> Div {
    let card = div()
        .relative()
        .w_full()
        .px_4()
        .py_3()
        .text_sm()
        .text_color(p.muted)
        .debug_selector(|| "chat-composer-closed".to_owned());
    let says = checklist::line(says, Scale::Text, p);
    div().w_full().px_6().child(theme::frosted::card(card, px(RADIUS), p).child(says))
}
