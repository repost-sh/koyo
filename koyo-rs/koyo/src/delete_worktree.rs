//! Deleting a worktree. Its host first says what deleting would lose: uncommitted changes,
//! ignored files, and commits that no branch, remote branch or tag holds. The dialog opens at
//! once, and until the host answers says it checks what deleting loses, a spinner turning beside
//! that, **Delete** off; then it says what the host said before anything is deleted, and only
//! offers to take the branch along by default when nothing goes with it. The host checks again
//! just before deleting, and refuses if more would go by then. The terminals that run in the
//! worktree are named too, and the host stops them first, so no program is left in a folder
//! that's gone. With the pool's other hosts holding parked copies of it, the dialog says those go
//! too, and that a host offline loses its copy when it's back (`docs/hosts.md` 6.5).

use std::path::{Path, PathBuf};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyWindowHandle, App, Context, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, WeakEntity, Window, div, px,
};
use koyo_workspace_control::{Copies, Inspected, Loss, Removed, Terminal};

use crate::checklist::{Line, Mark};
use crate::modal::{self, Button, LINE, SMALL_LINE, Tone, small_line};
use crate::place::{Seat, WorktreeId};
use crate::shell::Shell;
use crate::shell::checklist::{self, Scale};
use crate::theme;
use crate::toggle::Toggle;
use crate::workspace_service::display_on;

mod copies;
mod removal;
mod said;
#[cfg(test)]
mod tests;

pub(crate) use removal::{delete, inspect};
use removal::copies;
use said::Said;

const WIDTH: f32 = 420.;
const GAP: f32 = 16.;
/// What it says until the host answers, a spinner turning beside it.
pub(crate) const CHECKING: &str = "Checking what deleting it loses";

/// Asks the person over `over` about deleting the worktree `worktree`, checked out at `path`, of
/// the project its host knows by its main checkout at `project`, saying what its host says
/// deleting would lose and what runs in it.
pub fn open(
    shell: WeakEntity<Shell>,
    project: Seat,
    (worktree, path): (WorktreeId, PathBuf),
    over: AnyWindowHandle,
    cx: &mut App,
) {
    ask(shell, project, (worktree, path), None, over, cx);
}

/// Opens the dialog over `parent`, saying `notice` if set, once the window that asked is done
/// with what it was doing.
fn ask(
    shell: WeakEntity<Shell>,
    project: Seat,
    (worktree, path): (WorktreeId, PathBuf),
    notice: Option<SharedString>,
    parent: AnyWindowHandle,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        parent
            .update(cx, |_, window, cx| {
                let doomed = (worktree, path);
                let asking = DeleteWorktreeDialog::asking(shell, (project, doomed), notice, parent);
                let height = asking.height(window);
                modal::open(WIDTH, height, window, cx, |_, cx| asking.asked(cx));
            })
            .ok();
    })
    .detach();
}

/// What the host answered of what deleting the worktree loses.
enum Answer {
    /// Nothing yet: the dialog says it checks.
    Awaited,
    Said(Said),
    /// That it couldn't say, which the footer gives.
    Unsaid,
}

pub(crate) struct DeleteWorktreeDialog {
    shell: WeakEntity<Shell>,
    project: Seat,
    path: PathBuf,
    /// The worktree, which deleting names.
    worktree: WorktreeId,
    /// What the host answered of what deleting loses and what runs in it.
    answer: Answer,
    /// The window the dialog sits over, which hears how deleting went even if the dialog was
    /// closed meanwhile.
    parent: AnyWindowHandle,
    delete_branch: bool,
    deleting: bool,
    error: Option<SharedString>,
    /// The height the dialog was last fitted to.
    fitted: f32,
}

impl DeleteWorktreeDialog {
    /// The dialog about deleting `doomed`, a worktree of `project`, over `parent`, saying `notice`
    /// if set, before its host is asked.
    fn asking(
        shell: WeakEntity<Shell>,
        (project, (worktree, path)): (Seat, (WorktreeId, PathBuf)),
        notice: Option<SharedString>,
        parent: AnyWindowHandle,
    ) -> Self {
        DeleteWorktreeDialog {
            shell,
            project,
            path,
            worktree,
            answer: Answer::Awaited,
            parent,
            delete_branch: false,
            deleting: false,
            error: notice,
            fitted: 0.,
        }
    }

    /// The dialog, its host asked what deleting the worktree loses and what runs in it, and the
    /// copies parked elsewhere: it says so once both answer.
    fn asked(self, cx: &mut Context<Self>) -> Self {
        let inspecting = inspect(self.project.clone(), self.worktree.clone(), cx);
        let copying = copies(self.project.clone(), self.worktree.clone(), cx);
        cx.spawn(async move |this, cx| {
            let (inspected, copies) = (inspecting.await, copying.await);
            let answer = inspected.and_then(|inspected| Ok((inspected, copies?)));
            this.update(cx, |this, cx| this.answered(answer, cx)).ok();
        })
        .detach();
        self
    }

    /// The host answered `answer`: what deleting loses, what runs in the worktree and the copies
    /// parked elsewhere, or why it couldn't say. The branch goes along by default when nothing
    /// goes with it.
    fn answered(&mut self, answer: Result<(Inspected, Copies), String>, cx: &mut Context<Self>) {
        match answer {
            Ok((Inspected { loss, terminals }, copies)) => {
                self.delete_branch = loss.made_here && loss.unmerged == 0;
                self.answer = Answer::Said(Said {
                    loss,
                    terminals: terminals.iter().map(named).collect(),
                    copies: copies::lines(&copies, cx).into_iter().map(Into::into).collect(),
                });
            }
            Err(error) => {
                self.answer = Answer::Unsaid;
                let why = format!("Couldn't read the worktree: {error}");
                modal::fail(&mut self.error, "read the worktree", why);
            }
        }
        cx.notify();
    }

    /// Whether the host answered what deleting loses.
    #[cfg(feature = "visual-check")]
    pub fn answered_yet(&self) -> bool {
        self.said().is_some()
    }

    /// The terminals the dialog says stop: none until the host answers.
    #[cfg(feature = "visual-check")]
    pub fn named_terminals(&self) -> &[SharedString] {
        self.said().map_or(&[], |said| &said.terminals)
    }

    /// What the dialog says of the worktree's copies parked on other hosts: nothing until the
    /// host answers.
    #[cfg(feature = "visual-check")]
    pub fn named_copies(&self) -> &[SharedString] {
        self.said().map_or(&[], |said| &said.copies)
    }

    /// Deletes, as the Delete button does.
    #[cfg(feature = "visual-check")]
    pub fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.delete(window, cx);
    }

    fn title(&self) -> SharedString {
        format!("Delete {}?", folder_name(&self.path)).into()
    }

    /// What the host said deleting loses and what runs in it, once it has.
    fn said(&self) -> Option<&Said> {
        match &self.answer {
            Answer::Said(said) => Some(said),
            Answer::Awaited | Answer::Unsaid => None,
        }
    }

    /// What it says under the path until the host answers: that it checks, beside a spinner.
    fn waiting(&self) -> Option<Line> {
        matches!(self.answer, Answer::Awaited).then(|| Line::marked(Mark::Working, CHECKING))
    }

    /// The window height that fits what the dialog says, its title as it wraps.
    fn height(&self, window: &Window) -> f32 {
        let title = modal::heading_height(&self.title(), WIDTH, window) + SMALL_LINE;
        let said = match &self.answer {
            Answer::Awaited => GAP + LINE,
            Answer::Said(said) => {
                let branch = match said.loss.head.branch() {
                    Some(_) => GAP + LINE + SMALL_LINE,
                    None => 0.,
                };
                GAP + said.height() + branch
            }
            Answer::Unsaid => 0.,
        };
        2. * modal::PADDING + title + said + GAP + 4. + modal::FOOTER
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(said) = self.said().filter(|_| !self.deleting) else {
            return;
        };
        let (project, loss) = (self.project.clone(), said.loss.clone());
        self.deleting = true;
        self.error = None;
        cx.notify();
        let doomed = (self.worktree.clone(), self.path.clone());
        let (shell, parent, delete_branch) = (self.shell.clone(), self.parent, self.delete_branch);
        let deleting = delete(
            shell.clone(),
            project.clone(),
            self.worktree.clone(),
            loss,
            delete_branch,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let deleted = deleting.await;
            this.update_in(cx, |_, window, cx| modal::dismiss(window, cx))
                .ok();
            parent
                .update(cx, |_, window, cx| match deleted {
                    Ok(Removed { branch_kept: None }) => {}
                    Ok(Removed {
                        branch_kept: Some(why),
                    }) => modal::alert("The worktree is gone, its branch isn't", why, window, cx),
                    Err(error) => {
                        log::warn!("couldn't delete the worktree: {error}");
                        ask(shell, project, doomed, Some(error.into()), parent, cx);
                    }
                })
                .ok();
        })
        .detach();
    }

    /// The toggle that takes the branch `branch` along, and what goes with it, as `loss` says.
    fn branch_switch(
        &self,
        (branch, loss): (&str, &Loss),
        p: theme::Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (note, warn) = match (loss.unmerged, loss.made_here) {
            (0, true) => (
                "Every commit on it is on another branch too.".to_owned(),
                false,
            ),
            (0, false) => ("It was here before the worktree.".to_owned(), false),
            (1, _) => ("Its last commit is on no other branch.".to_owned(), true),
            (count, _) => (
                format!("{count} of its commits are on no other branch."),
                true,
            ),
        };
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .h(px(LINE))
                            .flex()
                            .items_center()
                            .gap_1()
                            .child("Delete branch")
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(p.mono)
                                    .child(branch.to_owned()),
                            ),
                    )
                    .child(
                        small_line()
                            .text_color(if warn && self.delete_branch {
                                p.danger
                            } else {
                                p.muted
                            })
                            .child(note),
                    ),
            )
            .child(
                Toggle::for_view(
                    "delete-worktree-branch",
                    self.delete_branch,
                    cx,
                    |dialog, on| {
                        dialog.delete_branch = on;
                    },
                )
                .enabled(!self.deleting),
            )
    }
}

/// A terminal that deleting stops, as the dialog names it: by its name, or the provider whose CLI
/// it runs as a chat, and what it's doing.
fn named(terminal: &Terminal) -> SharedString {
    let name = match &terminal.chat {
        Some(provider) => crate::providers::display_name(provider),
        None => terminal.name.as_str(),
    };
    let status = terminal.status.words();
    if terminal.reason.is_empty() {
        format!("{name} ({status})").into()
    } else {
        format!("{name} ({status}, {})", terminal.reason).into()
    }
}

/// The folder's name, for the title.
fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl Render for DeleteWorktreeDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fits = self.height(window);
        if (fits - self.fitted).abs() >= 0.5 {
            self.fitted = fits;
            modal::fit_height(fits, window, cx);
        }
        let p = theme::palette(cx);
        let path = div()
            .h(px(SMALL_LINE))
            .line_height(px(SMALL_LINE))
            .text_xs()
            .font_family(p.mono)
            .text_color(p.muted)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis_start()
            .child(display_on(&self.project.host, &self.path, cx));
        let said = self.said().map(|said| {
            let branch = said.loss.head.branch().map(|branch| (branch, &said.loss));
            div()
                .mt(px(GAP))
                .child(said.lines(p))
                .when_some(branch, |said, branch| {
                    said.child(div().mt(px(GAP)).child(self.branch_switch(branch, p, cx)))
                })
        });
        let waiting = self.waiting().map(|line| {
            div().mt(px(GAP)).child(checklist::line(&line, Scale::Text, p))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(modal::heading(self.title()))
            .child(path)
            .children(waiting)
            .children(said)
            .child(div().flex_1())
            .child(
                modal::footer(self.error.clone(), p)
                    .child(modal::cancel("delete-worktree-cancel"))
                    .child(
                        Button::new("delete-worktree-confirm", "Delete", Tone::Danger)
                            .disabled(self.said().is_none())
                            .busy(self.deleting)
                            .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                    ),
            )
    }
}
