//! A worktree's row while its container is made (`docs/cloud.md` 6.1), under its branch's line, a
//! line of a checklist (`shell::checklist`): the step under way beside a spinner, "Making
//! monorepo's environment", "Making the container", "Installing dependencies", "Starting", or, in
//! the worktree an agent sets its project's environment up in, its container being made as its
//! Environment panel says it, "Making monorepo's container", whatever the step (4.2); the step
//! that failed beside an X where the spinner turned, its words where they stood, "Couldn't
//! install dependencies", or a later start that did, "Couldn't start: start exited with 1.", with
//! **Try Again** under them; nothing once it runs.

use gpui_kit::{
    Div, ElementId, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use koyo_workspace_control::{ContainerState, Setting};

use super::TryContainerAgain;
use crate::checklist::{Line, Mark};
use crate::model::BranchUnit;
use crate::right_panel::environment::sets_up;
use crate::shell::checklist::{self, Scale};
use crate::theme::Palette;

/// What the row of `unit`, a worktree of the project called `project`, says of its container:
/// the step under way, beside a spinner, or for the setup's worktree its container being made;
/// or the step that failed, beside an X, which offers **Try Again**; nothing while it runs, or it
/// has none.
pub(crate) fn said(unit: &BranchUnit, project: &str) -> Option<Line> {
    let container = unit.container.as_ref()?;
    match container {
        ContainerState::Working { .. } if sets_up(Some(container), &unit.worktree.head) => {
            Some(Line::marked(Mark::Working, Setting::Container.sentence(project)))
        }
        ContainerState::Working { .. } => {
            Some(Line::marked(Mark::Working, container.sentence(project)?))
        }
        ContainerState::Failed { .. } => {
            Some(Line::marked(Mark::Failed, container.sentence(project)?))
        }
        ContainerState::Running => None,
    }
}

/// The lines under the row of `unit`, a worktree of the project called `project` and the `at`th
/// of its project's listed, while its container is made or failed, in the quiet of the row's
/// host name: its line, and under its words **Try Again** in the accent once a step failed.
pub(crate) fn lines(unit: &BranchUnit, project: &str, at: (usize, usize), p: Palette) -> Option<Div> {
    let said = said(unit, project)?;
    let (project, branch) = at;
    let try_again = (said.mark == Some(Mark::Failed)).then(|| {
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
    let line = checklist::line(&said, Scale::Small, p);
    let line = line.debug_selector(move || format!("sidebar-container-{project}-{branch}"));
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
            .children(try_again.map(|button| {
                div().pl(px(Scale::Small.indent())).flex().child(button)
            })),
    )
}
