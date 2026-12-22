//! Opening a pane of any kind on a checkout, as the New Tab menu would, for `tab_open` and
//! `changes_open`: a terminal the daemon runs; a browser page, in responsive mode at the size its call or the person's default
//! says (`page_mode`); the checkout's Editor, on a file at a line and column, or on what changed
//! in its Source Control, a picture, a drawing or a PDF in a viewer's tab instead; a chat, new
//! or one the checkout's host runs already.
//! Shown, or out of sight with the window kept where it was (`kept`).

use std::path::Path;

use gpui_kit::{App, Context, Task, Window};
use koyo_agent::ids::ThreadId;
use koyo_app_api::ControlError;
use koyo_app_api::ops::shared::{OpenKind, PaneSpec};
use koyo_workspace_control::{ClientError, Code};

use super::super::{Caller, policy};
use super::browser;
use super::kept::Kept;
use crate::browser::BrowserView;
use crate::browser::Responsive;
use crate::browser::agent::{self, SetBy};
use crate::browser::profiles::By;
use crate::editor::{At, Place, Show};
use crate::model::{ChatPane, Content, Pane, Tab};
use crate::place::Seat;
use crate::shell::{Shared, Shell};

mod terminal;

use terminal::terminal;
pub(crate) use terminal::{Placed, hear, unheard};

/// What a remote worktree's host says of a file it was asked to show.
pub(crate) type Said = Task<Result<(), ClientError>>;

/// Selects the checkout at `(project, branch)` in the window and shows it: where it is.
pub(crate) fn show_worktree(
    shell: &mut Shell,
    (project, branch): (usize, usize),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Seat {
    let by = shell.win;
    shell.shared.update(cx, |shared, cx| {
        shared.workspace.select_branch(by, project, branch);
        cx.notify();
    });
    shell.follow_selection(window, cx);
    shell.shared.read(cx).workspace.projects[project].branches[branch].seat()
}

/// Runs `opening` on the checkout at `(project, branch)`, where it is, which an opening goes
/// through as the person's menus do: selected, and its checkout held when `shown`. Not `shown`,
/// the window is put back as it was before anything is drawn ([`Kept`]), and a checkout the
/// person never looked at isn't held unless the opening needs it, as a viewer does.
pub(crate) fn on_checkout<T>(
    shell: &mut Shell,
    (project, branch): (usize, usize),
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
    opening: impl FnOnce(&mut Shell, &Seat, &mut Window, &mut Context<Shell>) -> T,
) -> T {
    let kept = (!shown).then(|| Kept::of(shell, (project, branch), window, cx));
    let seat = if shown {
        show_worktree(shell, (project, branch), window, cx)
    } else {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            shared.workspace.select_branch(by, project, branch);
            cx.notify();
            shared.workspace.projects[project].branches[branch].seat()
        })
    };
    let opened = opening(shell, &seat, window, cx);
    if let Some(kept) = kept {
        kept.restore(shell, window, cx);
    }
    opened
}

/// Opens the pane `spec` describes for `caller` on the checkout at `at`, as [`open`] does:
/// shown, the window switching to it, or out of sight, the window kept where it was; a page
/// in the mode its `viewport` or the person's default for agents' pages says. Its pane, and what
/// showing its file came to, when a remote worktree's host shows it. Fields its kind doesn't
/// take, or a `viewport` no page takes, are refused before anything opens.
pub(crate) fn open_on(
    shell: &mut Shell,
    caller: &Caller,
    at: (usize, usize),
    spec: &PaneSpec,
    (placed, shown): (Placed, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<(u64, Option<Said>), ControlError> {
    check(spec)?;
    let mode = page_mode(caller, spec, window, cx)?;
    on_checkout(shell, at, shown, window, cx, |shell, seat, window, cx| {
        open(shell, seat, spec, mode, (placed, shown), window, cx)
    })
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

/// Refuses fields of `spec` its kind doesn't take.
fn check(spec: &PaneSpec) -> Result<(), ControlError> {
    let terminal = spec.terminal.is_some();
    let file = spec.file.is_some() || spec.line.is_some() || spec.column.is_some();
    let page = spec.url.is_some() || spec.viewport.is_some();
    let chat = spec.chat.is_some();
    let stray = match spec.kind {
        OpenKind::Chat => (terminal || file || page).then_some("terminal, file or browser fields"),
        _ if chat => Some("`chat`"),
        OpenKind::Terminal => {
            (page || file).then_some("`url`, `viewport`, `file`, `line` or `column`")
        }
        OpenKind::Browser => (terminal || file).then_some("terminal or file fields"),
        OpenKind::Editor => (terminal || page).then_some("terminal fields, `url` or `viewport`"),
        OpenKind::Desktop | OpenKind::Device | OpenKind::Launcher => {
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
        None => Ok(()),
    }
}

/// Opens the pane `spec` describes on the selected checkout, at `seat`, in a tab of its own, a
/// terminal it names by its handle being one of `seat.host`'s: after the shown tab when
/// `placed` beside it, else after the last, a terminal in its checkout's terminal group unless
/// it's to be placed in a split; a page starting in `mode`; the checkout's one Editor, or one
/// viewer's tab for each file, where they are. Unless `shown`, a terminal's or the Editor's tab
/// comes without being shown and without the keyboard, the window being put back by whoever
/// opens it out of sight.
fn open(
    shell: &mut Shell,
    seat: &Seat,
    spec: &PaneSpec,
    mode: Option<Responsive>,
    (placed, shown): (Placed, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<(u64, Option<Said>), ControlError> {
    if let (OpenKind::Editor, Some(file)) = (spec.kind, &spec.file) {
        return open_file(shell, seat, file, (spec.line, spec.column), shown, window, cx);
    }
    let beside = placed == Placed::Beside;
    let pane = match spec.kind {
        OpenKind::Terminal => terminal(shell, seat, spec, (placed, shown), cx),
        OpenKind::Browser => shell
            .open_browser_tab(spec.url.clone(), (false, beside), mode, window, cx)
            .ok_or_else(|| ControlError::not_found("No checkout is selected to open a page on.")),
        OpenKind::Editor => {
            let at = shell.shared.read(cx).place(shell.win, shown);
            (shell.editor_pane_at(at, cx)).ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open the Editor on.")
            })
        }
        OpenKind::Desktop => {
            let by = shell.win;
            let pane = (shell.shared).update(cx, |shared, cx| shared.desktop_pane(by, shown, cx));
            pane.ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open the agent desktop on.")
            })
        }
        OpenKind::Chat => {
            let Some(chat) = &spec.chat else {
                let pane = shell.shared.update(cx, Shared::chat_pane);
                return Ok((push(shell, pane, beside, cx), None));
            };
            let thread = ThreadId(chat.clone());
            let workspace = &shell.shared.read(cx).workspace;
            if let Some((_, existing)) = workspace.find_chat_pane(seat.host, &thread)
                && workspace
                    .branch(shell.win)
                    .is_some_and(|unit| unit.tab_with(existing).is_some())
            {
                return Ok((existing, None));
            }
            let pane = shown_chat(shell, seat, chat, cx)?;
            let pane = push(shell, pane, beside, cx);
            shell.shared.update(cx, Shared::follow_chats);
            Ok(pane)
        }
        OpenKind::Launcher => {
            let pane = Pane::of(Content::Launcher);
            Ok(push(shell, pane, beside, cx))
        }
        OpenKind::Device => {
            let by = shell.win;
            let pane = shell.shared.update(cx, |shared, cx| {
                let pane = shared.device_pane(by, None, shown, cx);
                cx.notify();
                pane
            });
            pane.ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open a device's tab on.")
            })
        }
    }?;
    Ok((pane, None))
}

/// A pane showing chat `id`, one the host of the checkout at `seat` runs in that checkout.
fn shown_chat(
    shell: &Shell,
    seat: &Seat,
    id: &str,
    cx: &Context<Shell>,
) -> Result<Pane, ControlError> {
    let thread = ThreadId(id.to_owned());
    let chats = shell.shared.read(cx).chats_on(&seat.host).ok_or_else(|| {
        ControlError::not_found("Koyo's window hasn't heard the chats of that worktree's host yet.")
            .retryable(true)
    })?;
    let summary = chats.read(cx).summary(&thread).ok_or_else(|| {
        ControlError::not_found(format!("Koyo has no chat {id}; chat_list lists them."))
    })?;
    if Path::new(&summary.cwd) != seat.path {
        return Err(ControlError::invalid_input(format!(
            "Chat {id} works in {}, not in this worktree.",
            summary.cwd
        )));
    }
    let chat = ChatPane::of(thread, summary.provider.clone());
    Ok(Pane::of(Content::Chat(chat)))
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

/// Opens the file at `file`, relative to the selected checkout at `seat` unless it's
/// absolute, at a line and a column counted from 1 (`Shell::open_file`): in the checkout's
/// Editor, or a picture, a drawing or a PDF in a viewer's tab; shown with the keyboard when
/// `shown`, else out of sight. Its pane, and for a remote worktree's file, which opens in its
/// Editor there, what its host says of it.
fn open_file(
    shell: &mut Shell,
    seat: &Seat,
    file: &str,
    (line, column): (Option<u32>, Option<u32>),
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<(u64, Option<Said>), ControlError> {
    let path = seat.path.join(file);
    let place = Place {
        path: path.clone(),
        at: line.map(|line| At { line, column }),
    };
    let at = shell.shared.read(cx).place(shell.win, shown);
    if seat.local().is_none() {
        return (shell.edit_showing(Some(Show::File(place)), at, shown, window, cx))
            .map(|(pane, said)| (pane, Some(said)))
            .ok_or_else(|| ControlError::internal(format!("{} didn't open.", path.display())));
    }
    if !path.is_file() {
        return Err(ControlError::not_found(format!(
            "No file is at {}.",
            path.display()
        )));
    }
    let pane = (shell.open_file_at(place, at, shown, window, cx))
        .ok_or_else(|| ControlError::internal(format!("{} didn't open.", path.display())))?;
    Ok((pane, None))
}

/// What a remote worktree's host said of a file shown in its Editor, as a tool's refusal.
pub(crate) fn refusal_of(said: Result<(), ClientError>) -> Result<(), ControlError> {
    match said {
        Ok(()) => Ok(()),
        Err(ClientError::Failed(failure)) if failure.code == Code::NotFound => {
            Err(ControlError::not_found(failure.message))
        }
        Err(error) => Err(ControlError::internal(error.to_string())),
    }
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
