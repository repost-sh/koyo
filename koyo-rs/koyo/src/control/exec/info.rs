//! The window's projects, worktrees, tabs and panes as the operations' outputs describe them.

use gpui_kit::App;
use koyo_app_api::ControlError;
use koyo_app_api::ops::shared::{
    self,
    Axis, GroupedTerminal, PaneInfo, PaneKind, PanePlace, PaneTree, ProjectInfo, ProjectKey,
    WorktreeInfo,
};
use koyo_git::Head;

use super::select::{self, TabAt};
use crate::model::{BranchUnit, Content, Pane, Project, SplitAxis, Tab, TermRef};
use crate::place::Key;
use crate::shell::Shell;

/// The path `project` is named by: its main checkout's, on this machine when it holds it, else
/// on the first host that does.
pub(crate) fn project_path(project: &Project) -> String {
    project.first_part().seat.path.display().to_string()
}

/// Project `at` as `project_list` lists it.
pub(crate) fn project(shell: &Shell, at: usize, cx: &App) -> Option<ProjectInfo> {
    let workspace = &shell.shared.read(cx).workspace;
    let project = workspace.projects.get(at)?;
    let selected = Some(at) == workspace.active_project(shell.win);
    Some(ProjectInfo {
        path: project_path(project),
        name: project.name.to_string(),
        selected,
        error: project.error().map(ToString::to_string),
        worktrees: (project.branches.iter().enumerate())
            .map(|(branch, unit)| {
                worktree(
                    shell,
                    unit,
                    selected && branch == project.active_branch(shell.win),
                    cx,
                )
            })
            .collect(),
        key: project_key(&project.key),
    })
}

/// `key` as the operations' outputs say it.
pub(crate) fn project_key(key: &Key) -> ProjectKey {
    match key {
        Key::Remote { remote } => ProjectKey::Remote {
            remote: remote.clone(),
        },
        Key::Minted { id } => ProjectKey::Minted { id: id.clone() },
    }
}

/// The checkout of `unit`, selected when `selected`.
pub(crate) fn worktree(shell: &Shell, unit: &BranchUnit, selected: bool, cx: &App) -> WorktreeInfo {
    WorktreeInfo {
        id: unit.id.0.clone(),
        path: unit.worktree.path.display().to_string(),
        head: match &unit.worktree.head {
            Head::Branch(branch) => shared::Head::Branch(branch.clone()),
            Head::Detached(commit) => shared::Head::Detached(commit.clone()),
        },
        main: unit.is_main(),
        selected,
        tabs: count(unit.tabs().len()),
        terminals: count(
            (shell.shared.read(cx))
                .terminals
                .running_in(&unit.host, &unit.worktree.path),
        ),
    }
}

/// The checkout at `(project, branch)`, as `worktree` describes it.
pub(crate) fn worktree_at(
    shell: &Shell,
    (project, branch): (usize, usize),
    cx: &App,
) -> Option<WorktreeInfo> {
    let workspace = &shell.shared.read(cx).workspace;
    let unit = workspace.projects.get(project)?.branches.get(branch)?;
    let selected = workspace.active_project(shell.win) == Some(project)
        && workspace.projects[project].active_branch(shell.win) == branch;
    Some(worktree(shell, unit, selected, cx))
}

/// Pane `pane`, the one with the keyboard when `focused`: what it is, and what it shows, a
/// page's address, a viewer's file whether it's open or waits for its tab to be shown, a
/// terminal's handle, a terminal group's terminals, a chat's id, once it has one, and its CLI's terminal when it runs in one.
/// What the Editor shows is the workbench's own, and isn't said.
pub(crate) fn pane(pane: &Pane, focused: bool, cx: &App) -> PaneInfo {
    let of = |kind| PaneInfo {
        pane: pane.id,
        kind,
        title: pane.title.to_string(),
        url: None,
        file: None,
        terminal: None,
        chat: None,
        focused,
        terminals: Vec::new(),
    };
    match &pane.content {
        Content::Chat(chat) => PaneInfo {
            chat: chat.thread.as_ref().map(|thread| thread.0.clone()),
            ..of(PaneKind::Chat)
        },
        Content::CliChat(chat) => PaneInfo {
            terminal: chat.terminal.as_ref().map(handle_of),
            chat: Some(chat.chat.id.clone()),
            ..of(PaneKind::Chat)
        },
        Content::Terminal(terminal) => PaneInfo {
            terminal: Some(handle_of(terminal)),
            ..of(PaneKind::Terminal)
        },
        Content::TerminalGroup(group) => PaneInfo {
            terminal: Some(handle_of(&group.shown().terminal)),
            terminals: (group.terminals().iter())
                .map(|grouped| GroupedTerminal {
                    terminal: handle_of(&grouped.terminal),
                    title: grouped.title.to_string(),
                })
                .collect(),
            ..of(PaneKind::TerminalGroup)
        },
        Content::Browser(browser) => PaneInfo {
            url: browser.address().map(str::to_owned),
            ..of(PaneKind::Browser)
        },
        Content::Editor(_) => of(PaneKind::Editor),
        Content::Viewer(file) => PaneInfo {
            file: Some(file.path(cx).display().to_string()),
            ..of(PaneKind::Viewer)
        },
        Content::Desktop(_) => of(PaneKind::Desktop),
        Content::Device(_) => of(PaneKind::Device),
        Content::Launcher => of(PaneKind::Launcher),
    }
}

/// `terminal`'s handle in its daemon, as app control names it.
fn handle_of(terminal: &TermRef) -> String {
    terminal.handle.to_string()
}

/// `value` as its shortest decimal, as a person would write it: 0.3, not the
/// 0.30000001192092896 its binary expansion reads as a wider float.
pub(crate) fn decimal(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

/// How `tab` lays its panes out.
pub(crate) fn tree(tab: &Tab) -> PaneTree {
    match tab {
        Tab::Single(pane) => PaneTree::Pane { pane: pane.id },
        Tab::Split(split) => PaneTree::Split {
            axis: match split.axis {
                SplitAxis::Row => Axis::Row,
                SplitAxis::Column => Axis::Column,
            },
            ratio: decimal(split.ratio),
            first: Box::new(tree(&split.first)),
            second: Box::new(tree(&split.second)),
        },
    }
}

/// Where pane `id` is: its tab's index and its checkout.
pub(crate) fn place(shell: &Shell, id: u64, cx: &App) -> Result<PanePlace, ControlError> {
    let (project, branch, tab) = select::pane(&shell.shared.read(cx).workspace, id)?;
    Ok(place_at(shell, id, (project, branch, tab), cx))
}

/// Pane `id` in the tab at `at`.
pub(crate) fn place_at(
    shell: &Shell,
    id: u64,
    (project, branch, tab): TabAt,
    cx: &App,
) -> PanePlace {
    let unit = &shell.shared.read(cx).workspace.projects[project].branches[branch];
    PanePlace {
        pane: id,
        tab: count(tab),
        worktree: unit.worktree.path.display().to_string(),
    }
}

/// A count as the outputs carry it.
pub(crate) fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
