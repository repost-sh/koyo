//! The Environment panel's button (`docs/cloud.md` 6.3), in the header of each chat and terminal
//! of a worktree in Cloud whose agent sets its project's environment up, after the Editor's
//! buttons, where it stays whether the panel is open or not: it opens the worktree's panel, and
//! closes it once it's shown, lit while it is.

use gpui_kit::assets::IconName;
use gpui_kit::{Context, Div, InteractiveElement as _, Stateful, StatefulInteractiveElement as _};

use super::ToggleEnvironment;
use crate::shell::Shell;
use crate::theme::{self, header};

impl Shell {
    /// The button for a pane's header, lit while the panel's shown; none when the selected
    /// worktree has no panel.
    pub(crate) fn environment_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (project, branch) = self.workspace.selected_checkout()?;
        if !self.has_environment((project, branch)) {
            return None;
        }
        let name = "toggle-environment";
        let p = theme::palette(cx);
        let button = header::button(name, IconName::Container, self.environment_panel_open(), p)
            .debug_selector(move || format!("{name}-{project}-{branch}"))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_environment_in((project, branch), cx);
            }));
        Some(header::tip(button, "Environment", Some(Box::new(ToggleEnvironment))))
    }
}
