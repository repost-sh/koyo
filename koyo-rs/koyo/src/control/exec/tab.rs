//! Tabs: listed with their panes' layout, the person's own pages, pinned and loose, listed
//! apart; opened of any kind, selected, moved in the strip, closed (refused over a chat at work
//! unless it's discarded, which the person confirms) and reopened.

use gpui_kit::{App, Window};
use koyo_app_api::ControlError;
use koyo_app_api::ops::shared::Closed;
use koyo_app_api::ops::shared::PanePlace;
use koyo_app_api::ops::tab::{
    CloseInput, PersonsTabs, Place, TabInfo, TabListInput, TabListOutput, TabMoveInput,
    TabOpenInput, WorktreeTabs,
};

use super::super::Caller;
use super::super::confirm::Question;
use super::select::{self, TabAt};
use super::{Exec, info, open, try_update_shell};
use crate::model::{Pane, Tab, Workspace};
use crate::place::WorktreeId;
use crate::shell::{Shell, ToAsk};

/// The tabs of the worktree `input` names, or of every worktree's with the person's own pages.
pub(crate) fn list(
    caller: &Caller,
    input: &TabListInput,
    cx: &mut App,
) -> Result<TabListOutput, ControlError> {
    of(&listed(caller, input, cx)?, cx)
}

/// What a listing of tabs lists: every worktree's tabs, with the person's own pages or without,
/// or one worktree's tabs, by its id, wherever it's listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Listed {
    All { persons: bool },
    Worktree(WorktreeId),
}

/// What `input` lists, for `caller`, the worktree it names found now.
pub(crate) fn listed(
    caller: &Caller,
    input: &TabListInput,
    cx: &mut App,
) -> Result<Listed, ControlError> {
    if input.all == Some(true) {
        return Ok(Listed::All {
            persons: input.persons != Some(false),
        });
    }
    try_update_shell(cx, |shell, _, cx| {
        let workspace = &shell.shared.read(cx).workspace;
        let (project, branch) =
            select::worktree(caller, workspace, input.worktree.as_deref(), None)?;
        Ok(Listed::Worktree(workspace.projects[project].branches[branch].id.clone()))
    })
}

/// The tabs `listed` lists now: a worktree that went away is `not_found`.
pub(crate) fn of(listed: &Listed, cx: &mut App) -> Result<TabListOutput, ControlError> {
    try_update_shell(cx, |shell, window, cx| {
        let focused = shell.shared.read(cx).focused_pane(shell.win, window, cx);
        let worktrees = match listed {
            Listed::All { .. } => every_unit(shell, cx),
            Listed::Worktree(id) => vec![unit_of(shell, id, cx).ok_or_else(|| {
                ControlError::not_found(format!("The worktree {id} went away."))
            })?],
        };
        let worktrees = worktrees_tabs(shell, &worktrees, focused, cx);
        let listing_persons = matches!(listed, Listed::All { persons: true });
        let persons = listing_persons.then(|| persons(shell, focused, cx));
        Ok(TabListOutput { worktrees, persons })
    })
}

/// Where the worktree `id` is listed now.
fn unit_of(shell: &Shell, id: &WorktreeId, cx: &App) -> Option<(usize, usize)> {
    (shell.shared.read(cx).workspace.projects.iter().enumerate()).find_map(|(at, project)| {
        (project.branches.iter())
            .position(|unit| unit.id == *id)
            .map(|branch| (at, branch))
    })
}

fn every_unit(shell: &Shell, cx: &App) -> Vec<(usize, usize)> {
    (shell.shared.read(cx).workspace.projects.iter().enumerate())
        .flat_map(|(at, project)| (0..project.branches.len()).map(move |branch| (at, branch)))
        .collect()
}

/// The tabs of the worktrees at `units`, the pane `focused` having the keyboard in the one the
/// window shows.
fn worktrees_tabs(
    shell: &Shell,
    units: &[(usize, usize)],
    focused: Option<u64>,
    cx: &App,
) -> Vec<WorktreeTabs> {
    let workspace = &shell.shared.read(cx).workspace;
    let selected = (workspace.active_project(shell.win)).zip(
        workspace
            .project(shell.win)
            .map(|project| project.active_branch(shell.win)),
    );
    (units.iter())
        .map(|&(project, branch)| {
            let unit = &workspace.projects[project].branches[branch];
            let shown = selected == Some((project, branch));
            let tabs = (unit.tabs().iter().enumerate())
                .map(|(index, tab)| {
                    let focused = focused.filter(|_| shown);
                    tab_info(
                        (index, tab),
                        Some(index) == unit.shown(shell.win),
                        focused,
                        cx,
                    )
                })
                .collect();
            WorktreeTabs {
                path: unit.worktree.path.display().to_string(),
                worktree: unit.id.0.clone(),
                tabs,
            }
        })
        .collect()
}

/// The tab `tab` at `index` where it is, the one shown there when `selected`, its pane
/// `focused` having the keyboard.
fn tab_info(
    (index, tab): (usize, &Tab),
    selected: bool,
    focused: Option<u64>,
    cx: &App,
) -> TabInfo {
    TabInfo {
        index: info::count(index),
        selected,
        layout: info::tree(tab),
        panes: (tab.panes().into_iter())
            .map(|pane| info::pane(pane, focused == Some(pane.id), cx))
            .collect(),
        current: tab.current().id,
    }
}

/// The person's own pages: the pinned, and every space's loose ones, the one shown in place of
/// the worktree's tab selected, its pane `focused` having the keyboard.
fn persons(shell: &Shell, focused: Option<u64>, cx: &App) -> PersonsTabs {
    let workspace = &shell.shared.read(cx).workspace;
    let shown = workspace.apart_shown_key(shell.win);
    let listed = |(index, tab): (usize, &Tab)| {
        let selected = shown == Some(tab.first().id);
        tab_info((index, tab), selected, focused.filter(|_| selected), cx)
    };
    let mut places = std::collections::BTreeMap::<u64, usize>::new();
    PersonsTabs {
        pinned: (workspace.pinned().iter().enumerate())
            .map(|(index, pinned)| listed((index, &pinned.tab)))
            .collect(),
        loose: (workspace.loose_filed())
            .map(|(space, page)| {
                let place = places.entry(space).or_default();
                *place += 1;
                listed((*place - 1, &page.tab))
            })
            .collect(),
    }
}

/// Opens a tab of the kind `input` asks for on its worktree, as the New Tab menu would, or a pane
/// of it beside the one its `split` names: shown when `select` says, else out of sight; a page at
/// the viewport its call or the person's default for agents' pages says. A terminal the window
/// hasn't heard of yet is asked of its daemon first.
pub(crate) fn open(
    caller: &Caller,
    input: &TabOpenInput,
    cx: &mut App,
) -> Result<Exec<PanePlace>, ControlError> {
    let unheard = try_update_shell(cx, |shell, _, cx| {
        let at = opens_on(caller, input, &shell.shared.read(cx).workspace)?;
        open::unheard(shell, at, &input.spec(), cx)
    })?;
    let Some(unheard) = unheard else {
        return open_now(caller, input, cx);
    };
    let (caller, input) = (caller.clone(), input.clone());
    Ok(Exec::Later(cx.spawn(async move |cx| {
        open::hear(unheard, cx).await?;
        match cx.update(|cx| open_now(&caller, &input, cx))? {
            Exec::Ready(opened) => opened,
            Exec::Later(opening) => opening.await,
        }
    })))
}

/// The worktree `input` opens on: the one it names, or the one its split's pane is on.
fn opens_on(
    caller: &Caller,
    input: &TabOpenInput,
    workspace: &Workspace,
) -> Result<(usize, usize), ControlError> {
    let Some(split) = input.split else {
        return select::worktree(caller, workspace, input.worktree.as_deref(), None);
    };
    if input.worktree.is_some() || input.place.is_some() {
        return Err(ControlError::invalid_input(
            "A `split` goes where its pane is: leave `worktree` and `place` out.",
        ));
    }
    select::pane(workspace, split.pane).map(|(project, branch, _)| (project, branch))
}

/// Opens it, the terminal it names known: answered once a remote worktree's host has the file to
/// show, or refused it.
fn open_now(
    caller: &Caller,
    input: &TabOpenInput,
    cx: &mut App,
) -> Result<Exec<PanePlace>, ControlError> {
    let placed = match (input.split, input.place) {
        (Some(_), _) => open::Placed::Split,
        (None, Some(Place::Beside)) => open::Placed::Beside,
        (None, _) => open::Placed::Tab,
    };
    let (place, said) = try_update_shell(cx, |shell, window, cx| {
        let at = opens_on(caller, input, &shell.shared.read(cx).workspace)?;
        let goes = (placed, input.select);
        let (pane, said) = open::open_on(shell, caller, at, &input.spec(), goes, window, cx)?;
        if let Some(split) = input.split {
            let beside = (split.pane, split.edge);
            super::pane::place_beside(shell, pane, beside, input.select, window, cx)?;
        }
        open::agents_page_made(shell, pane, cx);
        open::open_agents_page(shell, Some(caller), pane, window, cx);
        Ok((info::place(shell, pane, cx)?, said))
    })?;
    Ok(match said {
        None => Exec::Ready(Ok(place)),
        Some(said) => Exec::Later(cx.spawn(async move |_| {
            open::refusal_of(said.await)?;
            Ok(place)
        })),
    })
}

/// Shows the tab holding a pane and gives the pane the keyboard.
pub(crate) fn select(pane: u64, cx: &mut App) -> Result<PanePlace, ControlError> {
    try_update_shell(cx, |shell, window, cx| {
        select::pane(&shell.shared.read(cx).workspace, pane)?;
        shell.focus_pane(pane, crate::keyboard::Intent::PaneFocus, window, cx);
        info::place(shell, pane, cx)
    })
}

/// Moves the tab holding a pane to an index of its strip, the last when past it, and shows it.
pub(crate) fn move_to(input: &TabMoveInput, cx: &mut App) -> Result<PanePlace, ControlError> {
    try_update_shell(cx, |shell, _, cx| {
        let by = shell.win;
        shell.shared.update(cx, |shared, cx| {
            let (project, branch, from) = select::pane(&shared.workspace, input.pane)?;
            let Some(unit) = shared.workspace.unit_mut(project, branch) else {
                return Err(ControlError::not_found("The pane's worktree went away."));
            };
            let to = usize::try_from(input.to)
                .unwrap_or(usize::MAX)
                .min(unit.tabs().len() - 1);
            unit.move_tab(by, from, to);
            cx.notify();
            Ok(())
        })?;
        info::place(shell, input.pane, cx)
    })
}

/// Where the tab holding a pane is, and what closing it needs agreed: every pane of the tab
/// when `whole_tab`, else the pane's own.
fn to_ask(
    shell: &Shell,
    pane: u64,
    whole_tab: bool,
    window: &Window,
    cx: &App,
) -> Result<(TabAt, ToAsk), ControlError> {
    let at = select::pane(&shell.shared.read(cx).workspace, pane)?;
    let tab = (shell.shared.read(cx).workspace)
        .tab(at)
        .ok_or_else(|| ControlError::not_found("The pane's tab went away."))?;
    let closing: Vec<&Pane> = (tab.panes().into_iter())
        .filter(|shown| whole_tab || shown.id == pane)
        .collect();
    Ok((
        at,
        (shell.shared.read(cx)).to_ask(shell.win, &closing, window, cx),
    ))
}

/// Closes the tab holding a pane, keeping it to reopen, or with `whole_tab` false takes just
/// the pane out of it, the tab with it when it's the only one; refused with `chat_at_work`
/// when a chat it stops is at work, unless it's discarded. The person closing it on a device of
/// theirs ends its terminals, as closing it in the window does, asked there first; for anyone else
/// they run on while it can be reopened.
pub(crate) fn close(
    caller: &Caller,
    input: &CloseInput,
    whole_tab: bool,
    cx: &mut App,
) -> Result<Closed, ControlError> {
    try_update_shell(cx, |shell, window, cx| {
        let (at, ask) = to_ask(shell, input.pane, whole_tab, window, cx)?;
        if !input.discards() && !ask.chats().is_empty() {
            return Err(ControlError::chat_at_work(ask.chats()));
        }
        if caller.device.is_some() {
            (shell.shared).update(cx, |shared, cx| shared.end_terminals(ask.terminals(), cx));
        }
        let reopen = if whole_tab {
            (shell.shared).update(cx, |shared, cx| shared.close_tab_now(at, cx))
        } else {
            (shell.shared).update(cx, |shared, cx| shared.close_pane_kept(input.pane, cx))
        };
        Ok(Closed { reopen })
    })
}

/// What the person is asked before a close stops chats at work: the tab, or the pane, and the
/// chats.
pub(crate) fn close_question(
    who: &str,
    input: &CloseInput,
    whole_tab: bool,
    cx: &mut App,
) -> Result<Question, ControlError> {
    try_update_shell(cx, |shell, window, cx| {
        let (at, ask) = to_ask(shell, input.pane, whole_tab, window, cx)?;
        let what = if whole_tab { "tab" } else { "pane" };
        let title = (shell.shared.read(cx).workspace.tab(at))
            .and_then(|tab| {
                tab.panes()
                    .into_iter()
                    .find(|pane| whole_tab || pane.id == input.pane)
            })
            .map(|pane| pane.title.to_string())
            .unwrap_or_default();
        let chats = ask.chats();
        let detail = if chats.is_empty() {
            "No chat in it is working.".to_owned()
        } else {
            format!("These chats are working, and stop: {}.", chats.join(", "))
        };
        let losing = "stopping a chat that's working";
        Ok(Question {
            message: format!("“{who}” wants to close the {what} “{title}”, {losing}"),
            detail: Some(detail),
            action: "Close",
        })
    })
}

/// Opens the tab or pane the close `closed` kept again where it was, or else the worktree's tab
/// or pane closed last, and shows it.
pub(crate) fn reopen(closed: Option<u64>, cx: &mut App) -> Result<PanePlace, ControlError> {
    try_update_shell(cx, |shell, window, cx| {
        let pane = shell.reopen_closed_checkout(closed, window, cx).ok_or_else(|| match closed {
            Some(closed) => ControlError::not_found(format!(
                "Koyo keeps no close {closed} to undo any more, or its worktree went away."
            )),
            None => ControlError::not_found("No closed tab is left to reopen."),
        })?;
        info::place(shell, pane, cx)
    })
}
