//! The selected branch's buttons for the right panel, one for each view its panel has: the
//! changes, then the files (`docs/layout.md`, Changes and Files), or a worktree in Cloud's
//! environment as an agent sets it up (`docs/cloud.md` 6.3), in the header of each pane of the
//! tab shown, where they stay whether the panel is open or not. The changes' shows a dot while
//! there are changes, the counts in its tooltip. Each shows the branch's panel on its view, and
//! closes it once that view's shown, lit while it is.

use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, Context, Div, InteractiveElement as _, ParentElement as _, Stateful,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

use super::{ToggleChanges, ToggleEnvironment, ToggleFiles, View};
use crate::place::Seat;
use crate::shell::Shell;
use crate::theme::{self, header};

/// The dot on the changes button while there are changes, and how far in from its corner.
const DOT: f32 = 6.;
const DOT_IN: f32 = 2.;

impl Shell {
    /// The buttons for a pane's header, one for each view the selected branch's panel has, the
    /// one shown lit; none with no branch selected.
    pub(crate) fn panel_buttons(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let (Some(at), Some(unit)) = (self.workspace.selected_checkout(), self.workspace.branch())
        else {
            return Vec::new();
        };
        let seat = unit.seat();
        (self.views_at(at).iter())
            .map(|view| self.panel_button((at, &seat), *view, cx))
            .collect()
    }

    /// The button of `view` for the branch at `at`, as `(project, branch)`, its worktree at
    /// `seat`, lit while its panel's shown on its view.
    fn panel_button(
        &self,
        ((project, branch), seat): ((usize, usize), &Seat),
        view: View,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (name, glyph, says, action, (added, removed)): (_, _, _, Box<dyn Action>, _) =
            match view {
                View::Changes => (
                    "toggle-changes",
                    IconName::FileDiff,
                    "Changes",
                    Box::new(ToggleChanges),
                    seat.local().map_or((0, 0), |root| self.right_panel.totals_in(root)),
                ),
                View::Files => (
                    "toggle-files",
                    IconName::FolderTree,
                    "Files",
                    Box::new(ToggleFiles),
                    (0, 0),
                ),
                View::Environment => (
                    "toggle-environment",
                    IconName::Container,
                    "Environment",
                    Box::new(ToggleEnvironment),
                    (0, 0),
                ),
            };
        let changed = added + removed > 0;
        let shown = self.has_right_panel() && self.right_panel.shows_in(seat, view);
        let p = theme::palette(cx);
        let tip = if changed {
            format!("{says} +{added} −{removed}")
        } else {
            says.to_owned()
        };
        let button = header::button(name, glyph, shown, p)
            .debug_selector(move || format!("{name}-{project}-{branch}"))
            .when(changed, |button| {
                button.child(
                    div()
                        .absolute()
                        .top(px(DOT_IN))
                        .right(px(DOT_IN))
                        .size(px(DOT))
                        .rounded_full()
                        .bg(p.accent),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_in((project, branch), view, cx);
            }));
        header::tip(button, tip, Some(action))
    }
}
