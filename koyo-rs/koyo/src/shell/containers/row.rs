//! A worktree's row while its container is made (`docs/cloud.md` 6.1), under its branch's line, a
//! line of a checklist (`shell::checklist`): the step under way beside a spinner, "Building the
//! environment", "Making the container", "Installing", "Starting services", "Starting", or, in the
//! worktree an agent sets its project's environment up in, its container being made as its
//! Environment panel says it, "Making monorepo's container", whatever the step (4.2); how long the
//! step has taken and what's left beside it, "1m 42s · about 4 min left", and how much of it is
//! done as a bar under it where the tool at work counts that; the step that failed beside an X
//! where the spinner turned, its words where they stood, "Couldn't install dependencies", or a
//! later start that did, "Couldn't start: start exited with 1.", with **Try Again** under them;
//! nothing once it runs.

use gpui_kit::{
    Div, ElementId, InteractiveElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, div, px,
};
use koyo_workspace_control::{ContainerState, Pace, Setting};

use super::TryContainerAgain;
use crate::checklist::{Line, Mark};
use crate::model::BranchUnit;
use crate::right_panel::environment::sets_up;
use crate::shell::checklist::{self, Scale};
use crate::theme::Palette;

/// What the row of `unit`, a worktree of the project called `project`, says of its container at
/// `now`, in seconds since 1970: the step under way, beside a spinner, how long it's taken and
/// what's left beside it, or for the setup's worktree its container being made; or the step that
/// failed, beside an X, which offers **Try Again**; nothing while it runs, or it has none.
pub(crate) fn said(unit: &BranchUnit, project: &str, now: u64) -> Option<Line> {
    let container = unit.container.as_ref()?;
    match container {
        ContainerState::Working { pace, .. } => {
            let words = if sets_up(Some(container), &unit.worktree.head) {
                Setting::Container.sentence(project)
            } else {
                container.sentence()?
            };
            Some(Line::marked(Mark::Working, words).beside(pace.sentence(now)))
        }
        ContainerState::Failed { .. } => {
            Some(Line::marked(Mark::Failed, container.sentence()?))
        }
        ContainerState::Running => None,
    }
}

/// The lines under the row of `unit`, a worktree of the project called `project` and the `at`th
/// of its project's listed, while its container is made or failed, in the quiet of the row's
/// host name: its line, how much of its step is done as a bar under its words where that's
/// counted, and under its words **Try Again** in the accent once a step failed.
pub(crate) fn lines(unit: &BranchUnit, project: &str, at: (usize, usize), p: Palette) -> Option<Div> {
    let said = said(unit, project, Pace::now())?;
    let count = match &unit.container {
        Some(ContainerState::Working { pace, .. }) => pace.count,
        _ => None,
    };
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
            .children(count.map(|count| checklist::bar(count.share(), Scale::Small, p)))
            .children(try_again.map(|button| {
                div().pl(px(Scale::Small.indent())).flex().child(button)
            })),
    )
}
