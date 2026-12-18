//! Opening a pane of any kind on a checkout, as the New Tab menu would, for `tab_open`,
//! `pane_split`, `file_open` and `changes_open`: a terminal, new or one the daemon runs
//! already; a browser page, in responsive mode at the size its call or the person's default
//! says (`page_mode`); the checkout's Editor, on a file at a line and column, or on what changed
//! in its Source Control, a picture, a drawing or a PDF in a viewer's tab instead; a chat, new
//! or one the checkout's host runs already.
//! Shown, or out of sight with the window kept where it was (`kept`).

use std::path::Path;
use std::sync::Arc;

use gpui_kit::{App, AsyncApp, Context, Task, Window};
use koyo_agent::ids::ThreadId;
use koyo_app_api::ops::shared::{OpenKind, PaneSpec};
use koyo_app_api::{ControlError, ErrorCode};
use koyo_term::TermClient;
use koyo_term_control::Handle;
use koyo_term_control::terminal::is_terminal_name;
use koyo_term_control::{Naming, Program};
use koyo_workspace_control::{ClientError, Code};

use super::super::{Caller, policy};
use super::browser;
use super::kept::Kept;
use crate::browser::BrowserView;
use crate::browser::Responsive;
use crate::browser::agent::{self, SetBy};
use crate::browser::profiles::By;
use crate::editor::{At, Place, Show};
use crate::model::{ChatPane, Content, NewPane, Pane, Tab};
use crate::place::{HostId, Seat};
use crate::shell::{Shared, Shell};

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
) -> Result<u64, ControlError> {
    check(spec)?;
    let mode = page_mode(caller, spec, window, cx)?;
    on_checkout(shell, at, shown, window, cx, |shell, seat, window, cx| {
        open(shell, seat, spec, mode, (beside, shown), window, cx)
    })
}

/// If `spec` names an existing terminal on the worktree at `at` whose state the shell hasn't
/// heard yet (because its `Opened` event hasn't arrived or the daemon wasn't being watched),
/// returns its host, handle and client so the caller can fetch it off the main thread first.
pub(crate) fn missing_terminal(
    shell: &Shell,
    at: (usize, usize),
    spec: &PaneSpec,
    cx: &App,
) -> Option<(HostId, Handle, Arc<TermClient>)> {
    if spec.kind != OpenKind::Terminal {
        return None;
    }
    let handle = Handle(spec.terminal.as_ref()?.clone());
    let shared = shell.shared.read(cx);
    let unit = shared.workspace.projects.get(at.0)?.branches.get(at.1)?;
    let host = unit.host;
    if shared.terminals.state(&host, &handle).is_some() {
        return None;
    }
    let client = shared.terminals.client(&host)?;
    Some((host, handle, client))
}

/// Runs `run` immediately when `missing` is `None`, or fetches the unknown terminal from its
/// host's daemon first and then runs `run` on the app thread.
pub(crate) fn with_terminal<T: 'static>(
    missing: Option<(HostId, Handle, Arc<TermClient>)>,
    cx: &mut App,
    run: impl FnOnce(&mut App) -> Result<T, ControlError> + 'static,
) -> super::Exec<T> {
    let Some((host, handle, client)) = missing else {
        return super::Exec::Ready(run(cx));
    };
    super::Exec::Later(cx.spawn(async move |cx| {
        fetch_terminal(host, handle, client, cx).await;
        cx.update(run)
    }))
}

/// Fetches `handle` from `client` on a background thread and teaches the shell about it so a
/// subsequent reveal finds it even before the daemon's `Opened` event lands.
async fn fetch_terminal(host: HostId, handle: Handle, client: Arc<TermClient>, cx: &mut AsyncApp) {
    let found = cx
        .background_executor()
        .spawn(async move {
            let session = client.connection_now().ok()?;
            let listed = session.list_terminals(None, &[]).ok()?;
            listed
                .into_iter()
                .map(|summary| summary.record)
                .find(|record| record.handle == handle)
        })
        .await;
    if let Some(record) = found {
        cx.update(|cx| {
            let _ = super::update_shell(cx, |shell, _, cx| {
                (shell.shared).update(cx, |shared, cx| shared.terminal_heard(host, &record, cx));
            });
        });
    }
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
    let terminal = spec.terminal.is_some() || spec.name.is_some() || spec.command.is_some();
    let file = spec.file.is_some() || spec.line.is_some() || spec.column.is_some();
    let page = spec.url.is_some() || spec.viewport.is_some();
    let chat = spec.chat.is_some();
    let stray = match spec.kind {
        OpenKind::Chat => (terminal || file || page).then_some("terminal, file or browser fields"),
        _ if chat => Some("`chat`"),
        OpenKind::Terminal => (spec.terminal.is_some()
            && (spec.name.is_some() || spec.command.is_some()))
        .then_some("`terminal` (an existing terminal) with `name` or `command` (a new one)")
        .or_else(|| (page || file).then_some("`url`, `viewport`, `file`, `line` or `column`")),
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
        None => match &spec.name {
            Some(name) if !is_terminal_name(name) => Err(ControlError::invalid_input(format!(
                "“{name}” isn't a terminal name: lowercase letters, digits and dashes, up to 32, \
                 starting with a letter or digit."
            ))),
            _ => Ok(()),
        },
    }
}

/// Opens the pane `spec` describes on the selected checkout, at `seat`, in a tab of its own, a
/// terminal it names by its handle being one of `seat.host`'s: after the shown tab when
/// `beside`, else after the last; a page starting in `mode`; the checkout's one Editor, or one
/// viewer's tab for each file, where they are. Unless `shown`, a terminal's or the Editor's tab
/// comes without being shown and without the keyboard, the window being put back by whoever
/// opens it out of sight.
fn open(
    shell: &mut Shell,
    seat: &Seat,
    spec: &PaneSpec,
    mode: Option<Responsive>,
    (beside, shown): (bool, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    match spec.kind {
        OpenKind::Terminal => terminal(shell, seat, spec, shown, cx),
        OpenKind::Browser => shell
            .open_browser_tab(spec.url.clone(), (false, beside), mode, window, cx)
            .ok_or_else(|| ControlError::not_found("No checkout is selected to open a page on.")),
        OpenKind::Editor => {
            if let Some(file) = &spec.file {
                let (pane, said) = open_file(
                    shell,
                    seat,
                    file,
                    (spec.line, spec.column),
                    shown,
                    window,
                    cx,
                )?;
                cx.spawn(async move |_, _| {
                    if let Err(error) = refusal_of(said.await) {
                        log::warn!("the Editor didn't show the file: {error}");
                    }
                })
                .detach();
                Ok(pane)
            } else {
                let at = shell.shared.read(cx).place(shell.win, shown);
                (shell.editor_pane_at(at, cx)).ok_or_else(|| {
                    ControlError::not_found("No checkout is selected to open the Editor on.")
                })
            }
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
                return Ok(push(shell, pane, beside, cx));
            };
            let thread = ThreadId(chat.clone());
            let workspace = &shell.shared.read(cx).workspace;
            if let Some((_, existing)) = workspace.find_chat_pane(seat.host, &thread)
                && workspace
                    .branch(shell.win)
                    .is_some_and(|unit| unit.tab_with(existing).is_some())
            {
                return Ok(existing);
            }
            let pane = shown_chat(shell, seat, chat, cx)?;
            let pane = push(shell, pane, beside, cx);
            shell.shared.update(cx, Shared::follow_chats);
            Ok(pane)
        }
        OpenKind::Launcher => {
            let pane = Pane::new(NewPane::Launcher);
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
    }
}

/// Opens the terminal `spec` names in a tab of the selected checkout, at `seat`, as [`open`]
/// does: the one it names, which `seat.host`'s daemon runs, or a new one running its command.
fn terminal(
    shell: &mut Shell,
    seat: &Seat,
    spec: &PaneSpec,
    shown: bool,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    if let Some(named) = &spec.terminal {
        let (by, host, handle) = (shell.win, seat.host, Handle(named.clone()));
        let revealed = (shell.shared).update(cx, |shared, cx| {
            shared.reveal_terminal(by, host, &handle, shown, cx)
        });
        return revealed.ok_or_else(|| {
            ControlError::new(
                ErrorCode::TerminalNotFound,
                format!("Koyo runs no terminal {named}; terminal_list lists them."),
            )
        });
    }
    let name = (spec.name.clone()).map_or(Naming::Shell, Naming::Exactly);
    let program = (spec.command.clone()).map_or(Program::Shell, Program::Line);
    let opened = shell.open_terminal(seat, name, program, None, shown, cx);
    let pane = opened.ok_or_else(|| {
        ControlError::new(
            ErrorCode::Unsupported,
            "Koyo couldn't reach its terminal daemon to open a terminal.",
        )
    })?;
    let workspace = &shell.shared.read(cx).workspace;
    let terminal = (workspace.find_pane(|found| found.id == pane)).and_then(|(at, _)| {
        workspace.projects[at.0].branches[at.1]
            .pane(pane)?
            .terminal()
    });
    if let Some(terminal) = terminal {
        shell.terminal_view(terminal, cx);
    }
    Ok(pane)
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
/// `shown`, else out of sight. Its pane, and what showing it came to: a remote worktree's file
/// opens in its Editor there, whose host checks it's there.
pub(crate) fn open_file(
    shell: &mut Shell,
    seat: &Seat,
    file: &str,
    (line, column): (Option<u32>, Option<u32>),
    shown: bool,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<(u64, Task<Result<(), ClientError>>), ControlError> {
    let path = seat.path.join(file);
    let place = Place {
        path: path.clone(),
        at: line.map(|line| At { line, column }),
    };
    let at = shell.shared.read(cx).place(shell.win, shown);
    if seat.local().is_none() {
        return (shell.edit_showing(Some(Show::File(place)), at, shown, window, cx))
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
    Ok((pane, Task::ready(Ok(()))))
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
