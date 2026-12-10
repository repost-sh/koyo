//! A worktree's row while it moves (`docs/hosts.md` 6.1), under its branch's line, a line of a
//! checklist (`shell::checklist`), what's under it starting under its words: it waits, "Moves to
//! buildbox when its 2 chats finish", with no mark, and **Cancel**; it's moving, beside a spinner,
//! "Moving to buildbox", or, while the server it moves to makes the environment its project's
//! work needs there, "Making monorepo's environment on vmi3823688" (`docs/cloud.md` 3.6); it
//! couldn't move, beside an X, "Couldn't move to buildbox" and why, as 4.6 says it, with **Try
//! Again**, and **Discard Its Changes** where a parked copy that changed stopped it. The words
//! keep their place as the mark comes, turns or goes.

use gpui_kit::{
    Action, App, Div, ElementId, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use koyo_workspace_control::{MoveState, Moving, Reason};

use super::words::{moved_to, why};
use super::{CancelMove, DiscardItsChanges, TryMoveAgain};
use crate::checklist::{Line, Mark};
use crate::model::BranchUnit;
use crate::place::WorktreeId;
use crate::shell::checklist::{self, Scale};
use crate::theme::Palette;

/// What the row of a worktree that moves says, and what it offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    /// How the move stands: waiting, with no mark; under way, beside a spinner; or failed,
    /// beside an X.
    pub line: Line,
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

/// What the row of `unit`, a worktree of the project called `project`, says while it moves;
/// nothing while it doesn't.
pub(crate) fn said(unit: &BranchUnit, project: &str, cx: &App) -> Option<Said> {
    let Moving { to, state } = unit.moving.as_ref()?;
    let naming = moved_to(unit, *to, cx);
    let there = &naming.to.within;
    Some(match state {
        MoveState::Waiting { chats: 1 } => Said {
            line: Line::said(format!("Moves to {there} when its chat finishes")),
            why: None,
            offers: vec![Offer::Cancel],
        },
        MoveState::Waiting { chats } => Said {
            line: Line::said(format!("Moves to {there} when its {chats} chats finish")),
            why: None,
            offers: vec![Offer::Cancel],
        },
        MoveState::Moving { environment: false } => Said {
            line: Line::marked(Mark::Working, format!("Moving to {there}")),
            why: None,
            offers: Vec::new(),
        },
        MoveState::Moving { environment: true } => Said {
            line: Line::marked(Mark::Working, format!("Making {project}'s environment on {there}")),
            why: None,
            offers: Vec::new(),
        },
        MoveState::Failed { reason } => Said {
            line: Line::marked(Mark::Failed, format!("Couldn't move to {there}")),
            why: Some(why(&naming, reason)),
            offers: match reason {
                Reason::ParkedChanged => vec![Offer::Discard, Offer::TryAgain],
                _ => vec![Offer::TryAgain],
            },
        },
    })
}

/// The lines under the row of `unit`, a worktree of the project called `project` and the `at`th
/// of its project's listed, while it moves, in the quiet of the row's host name: its line, and
/// under its words why it couldn't move and its buttons, in the accent.
pub(crate) fn lines(
    unit: &BranchUnit,
    project: &str,
    at: (usize, usize),
    p: Palette,
    cx: &App,
) -> Option<Div> {
    let said = said(unit, project, cx)?;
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
    let line = checklist::line(&said.line, Scale::Small, p);
    let line = line.debug_selector(move || format!("sidebar-move-{project}-{branch}"));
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
            .children(said.why.map(|why| checklist::line(&Line::said(why), Scale::Small, p)))
            .child(div().pl(px(Scale::Small.indent())).flex().gap_3().children(buttons)),
    )
}

#[cfg(test)]
mod tests;
