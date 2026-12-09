//! A worktree's row while its container is made (`docs/cloud.md` 6.1), under its branch's line:
//! the step under way, "Making monorepo's environment…", "Making the container…", "Installing
//! dependencies…", "Starting…"; the step that failed, "Couldn't install dependencies", or a later
//! start that did, "Couldn't start: start exited with 1.", with **Try Again**; nothing once it
//! runs.

use gpui_kit::{
    Div, ElementId, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use koyo_workspace_control::ContainerState;

use super::TryContainerAgain;
use crate::model::BranchUnit;
use crate::theme::Palette;

/// What the row of a worktree whose container is made, or failed, says, and whether it offers
/// **Try Again**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    pub line: String,
    pub try_again: bool,
}

/// What the row of `unit`, a worktree of the project called `project`, says of its container:
/// nothing while it runs, or it has none.
pub(crate) fn said(unit: &BranchUnit, project: &str) -> Option<Said> {
    let container = unit.container.as_ref()?;
    Some(Said {
        line: container.sentence(project)?,
        try_again: matches!(container, ContainerState::Failed { .. }),
    })
}

/// The lines under the row of `unit`, a worktree of the project called `project` and the `at`th
/// of its project's listed, while its container is made or failed, in the quiet of the row's
/// host name, **Try Again** in the accent.
pub(crate) fn lines(unit: &BranchUnit, project: &str, at: (usize, usize), p: Palette) -> Option<Div> {
    let said = said(unit, project)?;
    let (project, branch) = at;
    let try_again = said.try_again.then(|| {
        let id = ElementId::from(SharedString::from(format!(
            "sidebar-container-{project}-{branch}-try-again"
        )));
        let worktree = unit.id.clone();
        div()
            .id(id)
            .debug_selector(move || format!("sidebar-container-try-again-{project}-{branch}"))
            .text_color(p.accent)
            .cursor_pointer()
            .hover(gpui_kit::Styled::underline)
            .child("Try Again")
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(Box::new(TryContainerAgain(worktree.clone())), cx);
            })
    });
    let line = div()
        .debug_selector(move || format!("sidebar-container-{project}-{branch}"))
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
            .children(try_again.map(|button| div().flex().child(button))),
    )
}
