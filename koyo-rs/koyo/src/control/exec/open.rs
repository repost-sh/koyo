//! Opening a pane of any kind on a checkout, as the New Tab menu would, for `tab_open`,
//! `pane_split`, `file_open` and `changes_open`: a terminal, new or one the daemon runs
//! already; a browser page, in responsive mode at the size its call or the person's default
//! says (`page_mode`); the checkout's Editor, on a file at a line and column, or on what changed
//! in its Source Control, a picture, a drawing or a PDF in a viewer's tab instead; a chat.
//! Shown, or out of sight with the window kept where it was (`kept`).

use std::path::{Path, PathBuf};

use gpui_kit::{App, AsyncApp, Context, Task, Window};
use koyo_app_control::ops::shared::{OpenKind, PaneSpec};
use koyo_app_control::{ControlError, ErrorCode};
use koyo_term_control::Handle;
use koyo_term_control::terminal::{is_terminal_name, login_shell_line};
use serde_json::Value;

use super::super::{Caller, policy};
use super::kept::Kept;
use super::{Exec, browser};
use crate::browser::BrowserView;
use crate::browser::Responsive;
use crate::browser::agent::{self, SetBy};
use crate::browser::profiles::By;
use crate::editor::{At, Place, Show};
use crate::model::{Content, NewPane, Pane, Tab};
use crate::shell::{Shared, Shell};

/// A pane opened: now, or once the terminal daemon has answered.
pub(crate) enum Opened {
    Now(Result<u64, ControlError>),
    Later(Task<Result<u64, ControlError>>),
}

/// Selects the checkout at `(project, branch)` in the window and shows it: its folder.
pub(crate) fn show_worktree(
    shell: &mut Shell,
    (project, branch): (usize, usize),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> PathBuf {
    let by = shell.win;
    shell.shared.update(cx, |shared, cx| {
        shared.workspace.select_branch(by, project, branch);
        cx.notify();
    });
    shell.follow_selection(window, cx);
    (shell.shared.read(cx).workspace.projects[project].branches[branch])
        .worktree
        .path
        .clone()
}

/// Runs `opening` on the checkout at `(project, branch)`, which an opening goes through as
/// the person's menus do: selected, and its checkout held when `shown`. Not `shown`, the window
/// is put back as it was before anything is drawn ([`Kept`]), and a checkout the person never
/// looked at isn't held unless the opening needs it, as a viewer does.
pub(crate) fn on_checkout<T>(
    shell: &mut Shell,
    (project, branch): (usize, usize),
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
    opening: impl FnOnce(&mut Shell, &Path, &mut Window, &mut Context<Shell>) -> T,
) -> T {
    let kept = (!shown).then(|| Kept::of(shell, (project, branch), window, cx));
    let root = if shown {
        show_worktree(shell, (project, branch), window, cx)
    } else {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.select_branch(by, project, branch);
            cx.notify();
            (shared.workspace.projects[project].branches[branch])
                .worktree
                .path
                .clone()
        })
    };
    let opened = opening(shell, &root, window, cx);
    if let Some(kept) = kept {
        kept.restore(shell, window, cx);
    }
    opened
}

/// Opens the pane `spec` describes for `caller` on the checkout at `at`, as [`open`] does:
/// shown, the window switching to it, or out of sight, the window kept where it was; a page
/// in the mode its `viewport` or the person's default for agents' pages says. Fields its kind
/// doesn't take, or a `viewport` no page takes, are refused before anything opens.
pub(crate) fn open_on(
    shell: &mut Shell,
    caller: &Caller,
    at: (usize, usize),
    spec: &PaneSpec,
    (beside, shown): (bool, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<Opened, ControlError> {
    check(spec)?;
    let mode = page_mode(caller, spec, window, cx)?;
    Ok(on_checkout(
        shell,
        at,
        shown,
        window,
        cx,
        |shell, root, window, cx| open(shell, root, spec, mode, (beside, shown), window, cx),
    ))
}

/// The responsive mode the page `spec` opens for `caller` starts in, in `window`: as its
/// `viewport` asks, else as the person set pages agents open to; `None` when it fills its
/// pane, or isn't a page.
pub(crate) fn page_mode(
    caller: &Caller,
    spec: &PaneSpec,
    window: &Window,
    cx: &App,
) -> Result<Option<Responsive>, ControlError> {
    if spec.kind != OpenKind::Browser {
        return Ok(None);
    }
    let asked = (spec.viewport.as_ref())
        .map(browser::opening_change)
        .transpose()?;
    let default = policy::pages_open_at(cx).size();
    let by = SetBy::Agent(caller.label());
    agent::opening(asked.as_ref(), default, window.scale_factor(), &by)
        .map_err(ControlError::invalid_input)
}

/// Browser pane `pane`, which an agent's call just made, is an agent's page from its making:
/// its profile goes by that, agents' pages being kept apart from the person's or not
/// (`docs/browser.md` 15.7), so it's no page of the person's to ask them for, and the pages it
/// opens are an agent's too.
pub(crate) fn agents_page_made(shell: &mut Shell, pane: u64, cx: &mut Context<Shell>) {
    shell.shared.update(cx, |shared, cx| {
        let pane = shared.workspace.pane_mut(pane);
        let Some(Content::Browser(made)) = pane.map(|pane| &mut pane.content) else {
            return;
        };
        made.by = By::Agent;
        if let Some(view) = made.view().cloned() {
            view.update(cx, |view, _| view.made_by(By::Agent));
        }
        cx.notify();
    });
}

/// Opens browser pane `pane`'s page, which an agent placed, in the browser engine: the
/// browser tools reach a page only once it's open. A tab `window` shows and draws opens it as
/// it's drawn, at its pane's size; any other page opens at once, as a window minimized or on
/// another desktop draws nothing. A page `opener` made is then the one its next call without
/// a `pane` means.
pub(crate) fn open_agents_page(
    shell: &mut Shell,
    opener: Option<&Caller>,
    pane: u64,
    window: &Window,
    cx: &mut Context<Shell>,
) {
    let workspace = &shell.shared.read(cx).workspace;
    let Some((at, _)) = workspace.find_pane(|found| found.id == pane) else {
        return;
    };
    let view = (workspace.projects[at.0].branches[at.1].pane(pane))
        .and_then(|found| found.view().cloned());
    let Some(view) = view else {
        return;
    };
    let seen = shell.window_shows(window, cx);
    let drawn =
        (shell.shared.read(cx).tab_seen(shell.win, seen)).is_some_and(|tab| tab.has_pane(pane));
    if !drawn {
        view.update(cx, BrowserView::open_out_of_sight);
    }
    if let Some(opener) = opener {
        browser::acted(opener, pane, cx);
    }
}

impl Opened {
    /// The operation's answer: `then` given the pane, once it's open.
    pub(crate) fn then(
        self,
        cx: &mut App,
        then: impl FnOnce(u64, &mut App) -> Result<Value, ControlError> + 'static,
    ) -> Exec {
        match self {
            Opened::Now(Ok(pane)) => Exec::Ready(then(pane, cx)),
            Opened::Now(Err(error)) => Exec::Ready(Err(error)),
            Opened::Later(opening) => Exec::Later(cx.spawn(async move |cx: &mut AsyncApp| {
                let pane = opening.await?;
                cx.update(|cx| then(pane, cx))
            })),
        }
    }
}

/// Refuses fields of `spec` its kind doesn't take.
fn check(spec: &PaneSpec) -> Result<(), ControlError> {
    let terminal = spec.terminal.is_some() || spec.name.is_some() || spec.command.is_some();
    let file = spec.file.is_some() || spec.line.is_some() || spec.column.is_some();
    let page = spec.url.is_some() || spec.viewport.is_some();
    let stray = match spec.kind {
        OpenKind::Terminal => (spec.terminal.is_some()
            && (spec.name.is_some() || spec.command.is_some()))
        .then_some("`terminal` (an existing terminal) with `name` or `command` (a new one)")
        .or_else(|| (page || file).then_some("`url`, `viewport`, `file`, `line` or `column`")),
        OpenKind::Browser => (terminal || file).then_some("terminal or file fields"),
        OpenKind::Editor => (terminal || page).then_some("terminal fields, `url` or `viewport`"),
        OpenKind::Chat | OpenKind::Desktop | OpenKind::Device | OpenKind::Launcher => {
            (terminal || file || page).then_some("terminal, file or browser fields")
        }
    };
    let positional = spec.file.is_none() && (spec.line.is_some() || spec.column.is_some());
    match stray {
        Some(fields) => Err(ControlError::invalid_input(format!(
            "A {} pane takes no {fields}.",
            spec.kind.id()
        ))),
        None if positional => Err(ControlError::invalid_input(
            "`line` and `column` need a `file`.",
        )),
        None => match &spec.name {
            Some(name) if !is_terminal_name(name) => Err(ControlError::invalid_input(format!(
                "“{name}” isn't a terminal name: lowercase letters, digits and dashes, up to 32, \
                 starting with a letter or digit."
            ))),
            _ => Ok(()),
        },
    }
}

/// Opens the pane `spec` describes on the selected checkout, at `root`, in a tab of its own:
/// after the shown tab when `beside`, else after the last; a page starting in `mode`; the
/// checkout's one Editor, or one viewer's tab for each file, where they are. Unless `shown`,
/// a terminal's or the Editor's tab comes without being shown and without the keyboard, the
/// window being put back by whoever opens it out of sight.
fn open(
    shell: &mut Shell,
    root: &Path,
    spec: &PaneSpec,
    mode: Option<Responsive>,
    (beside, shown): (bool, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Opened {
    match spec.kind {
        OpenKind::Terminal => terminal(shell, root, spec, shown, window, cx),
        OpenKind::Browser => Opened::Now(
            shell
                .open_browser_tab(spec.url.clone(), (false, beside), mode, window, cx)
                .ok_or_else(|| {
                    ControlError::not_found("No checkout is selected to open a page on.")
                }),
        ),
        OpenKind::Editor => Opened::Now(if let Some(file) = &spec.file {
            open_file(shell, root, file, (spec.line, spec.column), shown, window, cx)
        } else {
            let at = shell.shared.read(cx).place(shell.win, shown);
            (shell.editor_pane_at(at, cx)).ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open the Editor on.")
            })
        }),
        OpenKind::Desktop => {
            let by = shell.win;
            let pane = (shell.shared).update(cx, |shared, cx| shared.desktop_pane(by, shown, cx));
            Opened::Now(pane.ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open the agent desktop on.")
            }))
        }
        OpenKind::Chat => {
            let pane = shell.shared.update(cx, Shared::chat_pane);
            Opened::Now(Ok(push(shell, pane, beside, cx)))
        }
        OpenKind::Launcher => {
            let pane = Pane::new(NewPane::Launcher);
            Opened::Now(Ok(push(shell, pane, beside, cx)))
        }
        OpenKind::Device => {
            let by = shell.win;
            let pane = shell.shared.update(cx, |shared, cx| {
                let pane = shared.device_pane(by, None, shown, cx);
                cx.notify();
                pane
            });
            Opened::Now(pane.ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open a device's tab on.")
            }))
        }
    }
}

/// Opens the terminal `spec` names in a tab of the selected checkout, at `root`, as [`open`]
/// does: the one it names, which the daemon runs, or a new one running its command.
fn terminal(
    shell: &mut Shell,
    root: &Path,
    spec: &PaneSpec,
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Opened {
    if let Some(handle) = &spec.terminal {
        let (by, handle) = (shell.win, Handle(handle.clone()));
        let revealed =
            (shell.shared).update(cx, |shared, cx| shared.reveal_terminal(by, &handle, cx));
        return Opened::Now(revealed.ok_or_else(|| {
            ControlError::new(
                ErrorCode::TerminalNotFound,
                format!(
                    "Koyo runs no terminal {}; terminal_list lists them.",
                    handle.0
                ),
            )
        }));
    }
    let command = (spec.command.clone())
        .map(login_shell_line)
        .unwrap_or_default();
    let opening = shell.open_terminal(
        root.to_path_buf(),
        spec.name.clone().into(),
        command,
        None,
        shown,
        cx,
    );
    Opened::Later(cx.spawn_in(window, async move |this, cx| {
        let pane = opening.await.ok_or_else(|| {
            ControlError::new(
                ErrorCode::Unsupported,
                "Koyo couldn't reach its terminal daemon to open a terminal.",
            )
        })?;
        this.update(cx, |shell, cx| {
            let workspace = &shell.shared.read(cx).workspace;
            let terminal = (workspace.find_pane(|found| found.id == pane)).and_then(|(at, _)| {
                workspace.projects[at.0].branches[at.1]
                    .pane(pane)?
                    .terminal()
            });
            if let Some(terminal) = terminal {
                shell.terminal_view(terminal, cx);
            }
        })
        .ok();
        Ok(pane)
    }))
}

/// Adds `pane` in a tab of its own on the selected checkout and shows it.
fn push(shell: &mut Shell, pane: Pane, beside: bool, cx: &mut Context<Shell>) -> u64 {
    let (id, by) = (pane.id, shell.win);
    shell.shared.update(cx, |shared, cx| {
        if beside {
            shared.workspace.open_beside_shown(by, Tab::Single(pane));
        } else {
            shared.workspace.push_tab(by, Tab::Single(pane));
        }
        cx.notify();
    });
    id
}

/// Opens the file at `file`, relative to the selected checkout at `root` unless it's
/// absolute, at a line and a column counted from 1 (`Shell::open_file`): in the checkout's
/// Editor, or a picture, a drawing or a PDF in a viewer's tab; shown with the keyboard when
/// `shown`, else out of sight. Its pane.
pub(crate) fn open_file(
    shell: &mut Shell,
    root: &Path,
    file: &str,
    (line, column): (Option<u32>, Option<u32>),
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    let path = root.join(file);
    if !path.is_file() {
        return Err(ControlError::not_found(format!(
            "No file is at {}.",
            path.display()
        )));
    }
    let place = Place {
        path: path.clone(),
        at: line.map(|line| At { line, column }),
    };
    let at = shell.shared.read(cx).place(shell.win, shown);
    (shell.open_file_at(place, at, shown, window, cx))
        .ok_or_else(|| ControlError::internal(format!("{} didn't open.", path.display())))
}

/// Shows what the selected checkout changed in its Editor's Source Control: shown with the
/// keyboard when `shown`, else out of sight. The Editor's pane.
pub(crate) fn open_changes(
    shell: &mut Shell,
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    let at = shell.shared.read(cx).place(shell.win, shown);
    (shell.edit_at(Some(Show::Changes), at, shown, window, cx))
        .ok_or_else(|| ControlError::not_found("No checkout is selected to show the changes of."))
}
