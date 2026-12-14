//! What the host said deleting a worktree loses and what runs in it, as the dialog lays it out:
//! the uncommitted changes, the commits on no branch, the ignored files, the terminals that stop
//! and the copies parked on other hosts that go too, each in the words every client says them in
//! (`koyo_workspace_control::words::deleting`).

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};
use koyo_workspace_control::{Loss, Terminal};
use koyo_workspace_control::words::deleting;

use crate::modal::{LINE, SMALL_LINE, small_line};
use crate::shell::{cut_to_fit, icon};
use crate::theme::Palette;

/// What the host said, as the dialog names it.
pub(super) struct Said {
    /// What deleting loses, which is what deleting is held to.
    pub loss: Loss,
    /// The terminals that run in the worktree, which deleting stops, as the host said them.
    pub terminals: Vec<Terminal>,
    /// What it says of the worktree's copies parked on the pool's other hosts.
    pub copies: Vec<SharedString>,
}

impl Said {
    /// The height of what it says, from the changes to the last copy.
    pub(super) fn height(&self) -> f32 {
        let changes = if self.loss.changes.is_empty() {
            LINE
        } else {
            let listed = deleting::listed_changes(&self.loss).len();
            let lines = listed + usize::from(deleting::unlisted_changes(&self.loss).is_some());
            26. + LINE + 4. + lines as f32 * SMALL_LINE
        };
        let commits = if deleting::commits(&self.loss).is_some() {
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
        div()
            .flex()
            .flex_col()
            .child(self.changes(p))
            .when_some(deleting::commits(&self.loss), |said, commits| {
                said.child(warning(p).mt(px(8.)).child(commits))
            })
            .when_some(deleting::ignored(&self.loss), |said, ignored| {
                said.child(div().mt(px(8.)).child(ignored_line(ignored, p)))
            })
            .when_some(deleting::terminals(&self.terminals), |said, terminals| {
                said.child(div().mt(px(8.)).child(terminals_line(terminals, p)))
            })
            .children(self.copies.iter().map(|copy| {
                let line = small_line().gap_2().text_color(p.muted);
                let line = line.child(icon(IconName::Copy, 12.)).child(cut_to_fit(copy.clone()));
                div().mt(px(8.)).debug_selector(|| "delete-worktree-copies".to_owned()).child(line)
            }))
    }

    fn changes(&self, p: Palette) -> impl IntoElement {
        let said = deleting::changes(&self.loss);
        if self.loss.changes.is_empty() {
            return div()
                .h(px(LINE))
                .flex()
                .items_center()
                .gap_2()
                .text_color(p.muted)
                .child(icon(IconName::CircleCheck, 14.))
                .child(said);
        }
        div()
            .p(px(12.))
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(p.hairline)
            .bg(p.raised)
            .child(warning(p).mb(px(4.)).child(said))
            .children(deleting::listed_changes(&self.loss).iter().map(|file| {
                small_line()
                    .pl(px(22.))
                    .font_family(p.mono)
                    .text_color(p.muted)
                    .child(file.clone())
            }))
            .when_some(deleting::unlisted_changes(&self.loss), |list, more| {
                list.child(small_line().pl(px(22.)).text_color(p.muted).child(more))
            })
    }
}

/// The line that names the ignored files that go with the folder, as `said` says them.
fn ignored_line(said: String, p: Palette) -> impl IntoElement {
    small_line()
        .gap_2()
        .text_color(p.muted)
        .child(icon(IconName::EyeOff, 12.))
        .child(said)
}

/// The line that names the terminals that stop with the worktree, as `said` says them.
fn terminals_line(said: String, p: Palette) -> impl IntoElement {
    small_line()
        .gap_2()
        .text_color(p.muted)
        .child(icon(IconName::SquareTerminal, 12.))
        .child(cut_to_fit(said))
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
