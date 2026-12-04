//! The selected branch's buttons for the right panel: the changes, then the files
//! (`docs/layout.md`, Changes and Files), round, floating at the top right of the panes under a
//! chat's own controls, where they stay whether the panel is open or not. The changes' shows a
//! dot alone while there are changes, the counts in its tooltip. Each shows the branch's panel on
//! its view, and closes it once that view's shown, lit while it is.

use std::path::Path;

use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, Context, Div, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement as _, Stateful, StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::{ToggleChanges, ToggleFiles, View};
use crate::shell::{Shell, icon, key_of, row_button};
use crate::theme;

/// How big a round button is across, how far the round buttons sit from the panes' top and
/// right edges, under a chat's controls (`chat::view::details`), and from each other.
const BUTTON: f32 = 30.;
const FLOAT_TOP: f32 = 48.;
const FLOAT_RIGHT: f32 = 12.;
const BETWEEN: f32 = 6.;
/// What a card floating down from the same corner leaves at its right for the buttons' column,
/// a chat's details card: the column and as much again as the buttons have between them.
pub const COLUMN_ROOM: f32 = BUTTON + 2. * BETWEEN;
/// How big a button's glyph is.
const GLYPH: f32 = 14.;
/// The dot on the round changes button while there are changes.
const DOT: f32 = 6.;

impl Shell {
    /// The selected branch's place as `(project, branch)` and its worktree's path; none with no
    /// branch selected.
    fn selected_branch(&self) -> Option<((usize, usize), &Path)> {
        let at = self.workspace.selected_checkout()?;
        Some((at, self.workspace.branch()?.worktree.path.as_path()))
    }

    /// `panes` with the round buttons floating at their top right while a branch is selected,
    /// the one whose panel is shown lit.
    pub(crate) fn with_panel_buttons(
        &self,
        panes: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .child(panes)
            .children(self.panel_buttons(cx))
    }

    /// The round buttons' column; none with no branch selected.
    fn panel_buttons(&self, cx: &mut Context<Self>) -> Option<Div> {
        let branch = self.selected_branch()?;
        let p = theme::palette(cx);
        let buttons = [View::Changes, View::Files].map(|view| {
            theme::frosted::card(div(), theme::frosted::ROUND, p)
                .size(px(BUTTON))
                .child(self.panel_button(branch, view, cx))
        });
        let column = div()
            .absolute()
            .top(px(FLOAT_TOP))
            .right(px(FLOAT_RIGHT))
            .flex()
            .flex_col()
            .gap(px(BETWEEN));
        Some(column.children(buttons))
    }

    /// The round button of `view` for `branch`, its place as `(project, branch)` and its
    /// worktree's path, lit while its panel's shown on its view.
    fn panel_button(
        &self,
        ((project, branch), root): ((usize, usize), &Path),
        view: View,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, icon_name, says, action, (added, removed)): (_, _, _, Box<dyn Action>, _) =
            match view {
                View::Changes => (
                    "toggle-changes",
                    IconName::FileDiff,
                    "Changes",
                    Box::new(ToggleChanges),
                    self.right_panel.totals_in(root),
                ),
                View::Files => (
                    "toggle-files",
                    IconName::FolderTree,
                    "Files",
                    Box::new(ToggleFiles),
                    (0, 0),
                ),
            };
        let changed = added + removed > 0;
        let shown = self.has_right_panel() && self.right_panel.shows_in(root, view);
        let p = theme::palette(cx);
        let tip = if changed {
            format!("{says} +{added} −{removed}")
        } else {
            says.to_owned()
        };
        row_button(ElementId::NamedInteger(name.into(), key_of(root)), p)
            .debug_selector(move || format!("{name}-{project}-{branch}"))
            .relative()
            .size_full()
            .rounded_full()
            .when(shown, |button| button.bg(p.selected))
            .child(icon(icon_name, GLYPH))
            .when(changed, |button| {
                button.child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .right(px(5.))
                        .size(px(DOT))
                        .rounded_full()
                        .bg(p.accent),
                )
            })
            .tooltip(move |window, cx| {
                Tooltip::new(tip.clone())
                    .action(action.as_ref(), None)
                    .build(window, cx)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_in((project, branch), view, cx);
                }),
            )
    }
}
