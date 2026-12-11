//! What the host said deleting a worktree loses and what runs in it, as the dialog says it: the
//! uncommitted changes, the commits on no branch, the ignored files, the terminals that stop and
//! the copies parked on other hosts that go too.

use std::fmt::Write as _;

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};
use koyo_workspace_control::{Head, Loss};

use crate::modal::{LINE, SMALL_LINE, small_line};
use crate::shell::{cut_to_fit, icon};
use crate::theme::Palette;

/// How many changed files the dialog names before summing up the rest.
const LISTED_CHANGES: usize = 6;
/// How many ignored files and folders it names.
const LISTED_IGNORED: usize = 3;

/// What the host said, as the dialog names it.
pub(super) struct Said {
    /// What deleting loses, which is what deleting is held to.
    pub loss: Loss,
    /// The terminals that run in the worktree, which deleting stops, as the host named them.
    pub terminals: Vec<SharedString>,
    /// What it says of the worktree's copies parked on the pool's other hosts.
    pub copies: Vec<SharedString>,
}

impl Said {
    /// Commits that go with the worktree itself, which only a detached one has.
    fn lost_commits(&self) -> usize {
        match self.loss.head {
            Head::Detached(_) => self.loss.unmerged,
            Head::Branch(_) => 0,
        }
    }

    fn listed_changes(&self) -> usize {
        self.loss.changes.len().min(LISTED_CHANGES)
    }

    fn unlisted_changes(&self) -> usize {
        self.loss.changes.len() - self.listed_changes()
    }

    /// The height of what it says, from the changes to the last copy.
    pub(super) fn height(&self) -> f32 {
        let changes = if self.loss.changes.is_empty() {
            LINE
        } else {
            let lines = self.listed_changes() + usize::from(self.unlisted_changes() > 0);
            26. + LINE + 4. + lines as f32 * SMALL_LINE
        };
        let commits = if self.lost_commits() > 0 {
            8. + LINE
        } else {
            0.
        };
        let ignored = if self.loss.ignored.is_empty() {
            0.
        } else {
            8. + SMALL_LINE
        };
        let terminals = if self.terminals.is_empty() {
            0.
        } else {
            8. + SMALL_LINE
        };
        let copies = self.copies.len() as f32 * (8. + SMALL_LINE);
        changes + commits + ignored + terminals + copies
    }

    /// What it says, from the changes to the last copy.
    pub(super) fn lines(&self, p: Palette) -> gpui_kit::Div {
        let lost_commits = self.lost_commits();
        div()
            .flex()
            .flex_col()
            .child(self.changes(p))
            .when(lost_commits > 0, |said| {
                said.child(warning(p).mt(px(8.)).child(match lost_commits {
                    1 => "1 commit on no branch is lost".to_owned(),
                    count => format!("{count} commits on no branch are lost"),
                }))
            })
            .when(!self.loss.ignored.is_empty(), |said| {
                said.child(div().mt(px(8.)).child(self.ignored(p)))
            })
            .when(!self.terminals.is_empty(), |said| {
                said.child(div().mt(px(8.)).child(self.terminals(p)))
            })
            .children(self.copies.iter().map(|copy| {
                let line = small_line().gap_2().text_color(p.muted);
                let line = line.child(icon(IconName::Copy, 12.)).child(cut_to_fit(copy.clone()));
                div().mt(px(8.)).debug_selector(|| "delete-worktree-copies".to_owned()).child(line)
            }))
    }

    fn changes(&self, p: Palette) -> impl IntoElement {
        let count = self.loss.changes.len();
        if count == 0 {
            return div()
                .h(px(LINE))
                .flex()
                .items_center()
                .gap_2()
                .text_color(p.muted)
                .child(icon(IconName::CircleCheck, 14.))
                .child("Nothing uncommitted is lost.");
        }
        let unlisted = self.unlisted_changes();
        div()
            .p(px(12.))
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(p.hairline)
            .bg(p.raised)
            .child(warning(p).mb(px(4.)).child(match count {
                1 => "1 uncommitted change is lost".to_owned(),
                count => format!("{count} uncommitted changes are lost"),
            }))
            .children(self.loss.changes.iter().take(LISTED_CHANGES).map(|file| {
                small_line()
                    .pl(px(22.))
                    .font_family(p.mono)
                    .text_color(p.muted)
                    .child(file.clone())
            }))
            .when(unlisted > 0, |list| {
                list.child(
                    small_line()
                        .pl(px(22.))
                        .text_color(p.muted)
                        .child(format!("and {unlisted} more")),
                )
            })
    }

    /// Names the ignored files that go with the folder, which git's status leaves out.
    fn ignored(&self, p: Palette) -> impl IntoElement {
        let ignored = &self.loss.ignored;
        let mut names = ignored
            .iter()
            .take(LISTED_IGNORED)
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        if ignored.len() > LISTED_IGNORED {
            let _ = write!(names, " and {} more", ignored.len() - LISTED_IGNORED);
        }
        small_line()
            .gap_2()
            .text_color(p.muted)
            .child(icon(IconName::EyeOff, 12.))
            .child(format!("Ignored files go too: {names}"))
    }

    /// Names the terminals that stop with the worktree.
    fn terminals(&self, p: Palette) -> impl IntoElement {
        let names = self.terminals.join(", ");
        let said = match self.terminals.len() {
            1 => format!("Its terminal stops: {names}"),
            count => format!("Its {count} terminals stop: {names}"),
        };
        small_line()
            .gap_2()
            .text_color(p.muted)
            .child(icon(IconName::SquareTerminal, 12.))
            .child(cut_to_fit(said))
    }
}

/// A line that warns, beside a triangle.
fn warning(p: Palette) -> gpui_kit::Div {
    div()
        .h(px(LINE))
        .flex()
        .items_center()
        .gap_2()
        .text_color(p.danger)
        .child(icon(IconName::TriangleAlert, 14.))
}
