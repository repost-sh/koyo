//! A worktree's row while it moves (`docs/hosts.md` 6.1), under its branch's line: it waits,
//! "Moves to buildbox when its 2 chats finish", with **Cancel**; it's moving, "Moving to
//! buildbox…"; it couldn't move, "Couldn't move to buildbox" and why, as 4.6 says it, with
//! **Try Again**, and **Discard Its Changes** where a parked copy that changed stopped it.

use gpui_kit::{
    Action, App, Div, ElementId, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use koyo_workspace_control::{MoveState, Moving, Reason};

use super::words::{HostName, Names};
use super::{CancelMove, DiscardItsChanges, TryMoveAgain};
use crate::model::BranchUnit;
use crate::place::WorktreeId;
use crate::theme::Palette;

/// What the row of a worktree that moves says, and what it offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    pub line: String,
    /// Why it couldn't move, under the line.
    pub why: Option<String>,
    pub offers: Vec<Offer>,
}

/// What the row of a worktree that moves offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Offer {
    Cancel,
    TryAgain,
    Discard,
}

impl Offer {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Offer::Cancel => "Cancel",
            Offer::TryAgain => "Try Again",
            Offer::Discard => "Discard Its Changes",
        }
    }

    /// What it asks of the window, for the worktree `worktree`.
    fn action(self, worktree: WorktreeId) -> Box<dyn Action> {
        match self {
            Offer::Cancel => Box::new(CancelMove(worktree)),
            Offer::TryAgain => Box::new(TryMoveAgain(worktree)),
            Offer::Discard => Box::new(DiscardItsChanges(worktree)),
        }
    }
}

/// What the row of `unit` says while it moves; nothing while it doesn't.
pub(crate) fn said(unit: &BranchUnit, cx: &App) -> Option<Said> {
    let Moving { to, state } = unit.moving.as_ref()?;
    let names = Names {
        branch: unit.name().to_string(),
        from: HostName::of(&unit.host, cx),
        to: HostName::of(&crate::hosts::Hosts::global(cx).id_of(*to), cx),
        to_key: *to,
    };
    let there = &names.to.within;
    Some(match state {
        MoveState::Waiting { chats: 1 } => Said {
            line: format!("Moves to {there} when its chat finishes"),
            why: None,
            offers: vec![Offer::Cancel],
        },
        MoveState::Waiting { chats } => Said {
            line: format!("Moves to {there} when its {chats} chats finish"),
            why: None,
            offers: vec![Offer::Cancel],
        },
        MoveState::Moving => Said {
            line: format!("Moving to {there}…"),
            why: None,
            offers: Vec::new(),
        },
        MoveState::Failed(unmovable) => Said {
            line: format!("Couldn't move to {there}"),
            why: Some(names.why(&unmovable.reason)),
            offers: match unmovable.reason {
                Reason::ParkedChanged => vec![Offer::Discard, Offer::TryAgain],
                _ => vec![Offer::TryAgain],
            },
        },
    })
}

/// The lines under the row of `unit`, the `at`th of its project's listed, while it moves, in the
/// quiet of the row's host name, its buttons in the accent.
pub(crate) fn lines(unit: &BranchUnit, at: (usize, usize), p: Palette, cx: &App) -> Option<Div> {
    let said = said(unit, cx)?;
    let (project, branch) = at;
    let buttons = said.offers.into_iter().map(|offer| {
        let label = offer.label();
        let id = ElementId::from(SharedString::from(format!(
            "sidebar-move-{project}-{branch}-{label}"
        )));
        let worktree = unit.id.clone();
        div()
            .id(id)
            .debug_selector(move || format!("sidebar-move-{label}-{project}-{branch}"))
            .text_color(p.accent)
            .cursor_pointer()
            .hover(gpui_kit::Styled::underline)
            .child(label)
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(offer.action(worktree.clone()), cx);
            })
    });
    let line = div()
        .debug_selector(move || format!("sidebar-move-{project}-{branch}"))
        .child(said.line);
    Some(
        div()
            .pl(px(29.))
            .pr(px(8.))
            .pb(px(4.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .text_xs()
            .text_color(p.muted)
            .child(line)
            .children(said.why.map(|why| div().child(why)))
            .child(div().flex().gap_3().children(buttons)),
    )
}
