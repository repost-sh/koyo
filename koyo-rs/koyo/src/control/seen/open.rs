//! Opening a pane of any kind on a checkout, as the New Tab menu would, for `tab_open`,
//! `pane_split` and `file_open`: a terminal, new or one the daemon runs already; a browser
//! page, in responsive mode at the size its call or the person's default says
//! (`page_mode`); a file in an editor, at a line and column; the checkout's Changes; a chat.
//! Shown, or out of sight with the window kept where it was (`kept`).

use std::path::Path;

use gpui_kit::{App, Context, Window};
use koyo_app_control::ops::shared::{PaneKind, PaneSpec};
use koyo_app_control::{ControlError, ErrorCode};
use koyo_term_control::terminal::is_terminal_name;
use koyo_term_control::{Naming, Program};

use super::super::{Caller, policy};
use super::kept::Kept;
use super::resolve::no_terminal;
use super::targets::TerminalAt;
use crate::control::exec::browser;
use crate::browser::BrowserView;
use crate::browser::Responsive;
use crate::browser::agent::{self, SetBy};
use crate::browser::profiles::By;
use crate::files::{At, Place};
use crate::model::{self, Content, Pane, Tab};
use crate::place::Seat;
use crate::shell::Shell;

/// Selects the checkout at `(project, branch)` in the window and shows it: where it is.
pub(crate) fn show_worktree(
    shell: &mut Shell,
    (project, branch): (usize, usize),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Seat {
    shell.workspace.select_branch(project, branch);
    shell.follow_selection(window, cx);
    shell.workspace.projects[project].branches[branch].seat()
}

/// Runs `opening` on the checkout at `(project, branch)`, where it is, which an opening goes through as
/// the person's menus do: selected, and followed by the right panel when the opening reads
/// it there (`panel`: a file, the Changes) or shows. Not `shown`, the window is put back as it
/// was before anything is drawn ([`Kept`]), and a checkout the person never looked at gets no
/// panels unless the opening needs them.
pub(crate) fn on_checkout<T>(
    shell: &mut Shell,
    (project, branch): (usize, usize),
    (shown, panel): (bool, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
    opening: impl FnOnce(&mut Shell, &Seat, &mut Window, &mut Context<Shell>) -> T,
) -> T {
    let kept = (!shown).then(|| Kept::of(shell, (project, branch), window, cx));
    let seat = if shown || panel {
        show_worktree(shell, (project, branch), window, cx)
    } else {
        shell.workspace.select_branch(project, branch);
        shell.workspace.projects[project].branches[branch].seat()
    };
    let opened = opening(shell, &seat, window, cx);
    if let Some(kept) = kept {
        kept.restore(shell, window, cx);
    }
    opened
}

/// Opens the pane `spec` describes for `caller` on the checkout at `at`, as [`open`] does,
/// `terminal` the one its `terminal` names: shown, the window switching to it, or out of
/// sight, the window kept where it was; a page in the mode its `viewport` or the person's
/// default for agents' pages says, a `viewport` no page takes refused before anything opens.
/// Its fields were checked against its kind ([`check`]).
pub(super) fn open_on(
    shell: &mut Shell,
    (caller, at): (&Caller, (usize, usize)),
    (spec, terminal): (&PaneSpec, Option<&TerminalAt>),
    (beside, shown): (bool, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    let mode = page_mode(caller, spec, window, cx)?;
    let held = caller.sight.held().is_some();
    let panel = spec.kind == PaneKind::Changes || spec.file.is_some();
    on_checkout(
        shell,
        at,
        (shown, panel),
        window,
        cx,
        |shell, seat, window, cx| {
            open(shell, seat, (spec, terminal, held), mode, (beside, shown), window, cx)
        },
    )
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
    if spec.kind != PaneKind::Browser {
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
    let Some(Content::Browser(made)) = shell.workspace.pane_mut(pane).map(|pane| &mut pane.content)
    else {
        return;
    };
    made.by = By::Agent;
    if let Some(view) = made.view().cloned() {
        view.update(cx, |view, _| view.made_by(By::Agent));
    }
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
    let workspace = &shell.workspace;
    let Some((at, _)) = workspace.find_pane(|found| found.id == pane) else {
        return;
    };
    let view = (workspace.projects[at.0].branches[at.1].pane(pane))
        .and_then(|found| found.view().cloned());
    let Some(view) = view else {
        return;
    };
    let drawn = (shell.tab_seen(window, cx)).is_some_and(|tab| tab.has_pane(pane));
    if !drawn {
        view.update(cx, BrowserView::open_out_of_sight);
    }
    if let Some(opener) = opener {
        browser::acted(opener, pane, cx);
    }
}

/// Refuses fields of `spec` its kind doesn't take.
pub(super) fn check(spec: &PaneSpec) -> Result<(), ControlError> {
    let terminal = spec.terminal.is_some() || spec.name.is_some() || spec.command.is_some();
    let file = spec.file.is_some() || spec.line.is_some() || spec.column.is_some();
    let page = spec.url.is_some() || spec.viewport.is_some();
    let stray = match spec.kind {
        PaneKind::Terminal => (spec.terminal.is_some()
            && (spec.name.is_some() || spec.command.is_some()))
        .then_some("`terminal` (an existing terminal) with `name` or `command` (a new one)")
        .or_else(|| (page || file).then_some("`url`, `viewport`, `file`, `line` or `column`")),
        PaneKind::Browser => (terminal || file).then_some("terminal or file fields"),
        PaneKind::Editor => (terminal || page).then_some("terminal fields, `url` or `viewport`"),
        PaneKind::Changes
        | PaneKind::Chat
        | PaneKind::Desktop
        | PaneKind::Device
        | PaneKind::Launcher => {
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

/// Opens the pane `spec` describes on the selected checkout, at `seat`, in a tab of its own:
/// after the shown tab when `beside`, else after the last; a page starting in `mode`. Unless
/// `shown`, a terminal's tab
/// comes without being shown and a file's editor without the keyboard, the window being
/// put back by whoever opens it out of sight. A new terminal opened for a `held` seat counts
/// against its worktree's bound in its host's daemon.
fn open(
    shell: &mut Shell,
    seat: &Seat,
    (spec, terminal, held): (&PaneSpec, Option<&TerminalAt>, bool),
    mode: Option<Responsive>,
    (beside, shown): (bool, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    match spec.kind {
        PaneKind::Terminal => {
            if let Some(terminal) = terminal {
                let handle = terminal.handle();
                return (shell.reveal_terminal(terminal.host(), handle, cx)).ok_or_else(|| no_terminal(handle));
            }
            let name = (spec.name.clone()).map_or(Naming::Shell, Naming::Exactly);
            let program = (spec.command.clone()).map_or(Program::Shell, Program::Line);
            let opened = shell.open_terminal(seat, name, program, None, (shown, held), cx);
            let pane = opened.ok_or_else(|| {
                ControlError::new(
                    ErrorCode::Unsupported,
                    "Koyo couldn't reach its terminal daemon to open a terminal.",
                )
            })?;
            let terminal = (shell.workspace.find_pane(|found| found.id == pane)).and_then(
                |((project, branch, _), _)| {
                    let unit = &shell.workspace.projects[project].branches[branch];
                    unit.pane(pane)?.terminal()
                },
            );
            if let Some(terminal) = terminal {
                shell.terminal_view(terminal, window, cx);
            }
            Ok(pane)
        }
        PaneKind::Browser => shell
            .open_browser_tab(spec.url.clone(), (false, beside), mode, window, cx)
            .ok_or_else(|| ControlError::not_found("No checkout is selected to open a page on.")),
        PaneKind::Editor => match &spec.file {
            Some(file) => open_file(
                shell,
                seat,
                file,
                (spec.line, spec.column),
                (true, shown),
                window,
                cx,
            ),
            None => Ok(push(
                shell,
                Pane::new(model::PaneKind::Editor),
                beside,
                cx,
            )),
        },
        PaneKind::Changes => open_changes(shell, window, cx),
        PaneKind::Desktop => {
            let pane = shell.desktop_pane(shown, cx).ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open the agent desktop on.")
            });
            cx.notify();
            pane
        }
        PaneKind::Chat => {
            let pane = shell.chat_pane(cx);
            Ok(push(shell, pane, beside, cx))
        }
        PaneKind::Launcher => {
            let pane = Pane::new(model::PaneKind::Launcher);
            Ok(push(shell, pane, beside, cx))
        }
        PaneKind::Device => {
            let pane = shell.device_pane(None, shown, cx).ok_or_else(|| {
                ControlError::not_found("No checkout is selected to open a device's tab on.")
            });
            cx.notify();
            pane
        }
    }
}

/// Adds `pane` in a tab of its own on the selected checkout and shows it.
fn push(shell: &mut Shell, pane: Pane, beside: bool, cx: &mut Context<Shell>) -> u64 {
    let id = pane.id;
    if beside {
        shell.workspace.open_beside_shown(Tab::Single(pane));
    } else {
        shell.workspace.push_tab(Tab::Single(pane));
    }
    cx.notify();
    id
}

/// Shows the file at `file`, relative to the selected checkout at `seat` unless it's
/// absolute, as the tree does, at a line and a column counted from 1, kept open unless
/// `kept` is false and previews are on, its editor taking the keyboard when `focus`; its
/// pane. Files are opened on this machine's checkouts alone (`docs/remote.md` D8).
pub(crate) fn open_file(
    shell: &mut Shell,
    seat: &Seat,
    file: &str,
    (line, column): (Option<u32>, Option<u32>),
    (kept, focus): (bool, bool),
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    let root = seat.local().ok_or_else(|| {
        ControlError::not_found("That's on another host: Koyo opens files on this machine's.")
    })?;
    let path = root.join(file);
    if !path.is_file() {
        return Err(ControlError::not_found(format!(
            "No file is at {}.",
            path.display()
        )));
    }
    let at = line.map(|line| {
        at(
            &path,
            line.saturating_sub(1),
            column.map(|column| column.saturating_sub(1)),
        )
    });
    shell.open_file(
        Place {
            path: path.clone(),
            at,
        },
        kept,
        focus,
        window,
        cx,
    );
    shown_file(shell, &path, cx)
        .ok_or_else(|| ControlError::internal(format!("{} didn't open.", path.display())))
}

/// Where line `line` and column `column` of the file at `path` are, both counted from 0, the
/// column in characters: bytes of its text when it can be read, else the line's start.
fn at(path: &Path, line: u32, column: Option<u32>) -> At {
    let Some(column) = column else {
        return At::Line(line);
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return At::Line(line);
    };
    let start = (text.split_inclusive('\n'))
        .take(usize::try_from(line).unwrap_or(usize::MAX))
        .map(str::len)
        .sum::<usize>();
    let rest = text.get(start..).unwrap_or_default();
    let in_line = rest.split('\n').next().unwrap_or_default();
    let offset = (in_line.char_indices())
        .nth(usize::try_from(column).unwrap_or(usize::MAX))
        .map_or(in_line.len(), |(offset, _)| offset);
    At::Bytes(start + offset..start + offset)
}

/// The pane on the selected checkout showing the file at `path`.
fn shown_file(shell: &Shell, path: &Path, cx: &App) -> Option<u64> {
    let unit = shell.workspace.branch()?;
    let mut panes = unit.tabs().iter().flat_map(Tab::panes);
    panes
        .find(|pane| pane.file().is_some_and(|file| file.read(cx).path == path))
        .map(|pane| pane.id)
}

/// Shows the selected checkout's Changes tab, opening it if it isn't open; its pane.
pub(crate) fn open_changes(
    shell: &mut Shell,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> Result<u64, ControlError> {
    let panel = shell.changes_panel(window, cx).ok_or_else(|| {
        ControlError::not_found("No checkout is selected to show the changes of.")
    })?;
    shell.show_changes(&panel, cx);
    let unit = shell
        .workspace
        .branch()
        .ok_or_else(|| ControlError::not_found("No checkout is selected."))?;
    (unit.tabs().iter().flat_map(Tab::panes))
        .find(|pane| pane.shows_changes())
        .map(|pane| pane.id)
        .ok_or_else(|| ControlError::internal("The Changes tab didn't open."))
}
