//! The window's projects, worktrees, tabs and panes as the operations' outputs describe them.

use gpui_kit::{App, Window};
use koyo_app_control::ops::tab::{PersonsTabs, TabInfo, TabListOutput, WorktreeTabs};
use koyo_app_control::ControlError;
use koyo_app_control::ops::shared::{
    Axis, PaneInfo, PaneKind, PanePlace, PaneTree, ProjectInfo, WorktreeInfo,
};
use koyo_git::Head;

use super::resolve::{self, TabAt};
use super::sight::{project_path as seen_path, seen_index, sees_tab, sees_unit};
use crate::control::caller::Sight;
use crate::model::{BranchUnit, Content, Editor, EditorFile, Pane, Project, SplitAxis, Tab};
use crate::shell::Shell;

/// The path `project` is named by: its main checkout's, on this machine when it holds it, else
/// on the first host that does.
pub(crate) fn project_path(project: &Project) -> String {
    project.first_part().seat.path.display().to_string()
}

/// Project `at` as `project_list` lists it to `sight`: its worktrees in that sight.
pub(crate) fn project(shell: &Shell, at: usize, sight: &Sight) -> Option<ProjectInfo> {
    let workspace = &shell.workspace;
    let project = workspace.projects.get(at)?;
    let selected = Some(at) == workspace.active_project();
    Some(ProjectInfo {
        path: seen_path(project, sight),
        name: project.name.to_string(),
        selected,
        error: project.error().map(ToString::to_string),
        worktrees: (project.branches.iter().enumerate())
            .filter(|(_, unit)| sees_unit(sight, unit))
            .map(|(branch, unit)| {
                worktree(shell, unit, selected && branch == project.active_branch)
            })
            .collect(),
    })
}

/// The checkout of `unit`, selected when `selected`.
pub(crate) fn worktree(shell: &Shell, unit: &BranchUnit, selected: bool) -> WorktreeInfo {
    let (branch, detached) = match &unit.worktree.head {
        Head::Branch(branch) => (Some(branch.clone()), false),
        Head::Detached(_) => (None, true),
    };
    WorktreeInfo {
        path: unit.worktree.path.display().to_string(),
        branch,
        detached,
        main: unit.is_main(),
        selected,
        tabs: count(unit.tabs().len()),
        terminals: count((unit.local()).map_or(0, |path| shell.terminals.running_in(path))),
    }
}

/// The checkout at `(project, branch)`, as `worktree` describes it.
pub(crate) fn worktree_at(
    shell: &Shell,
    (project, branch): (usize, usize),
) -> Option<WorktreeInfo> {
    let workspace = &shell.workspace;
    let unit = workspace.projects.get(project)?.branches.get(branch)?;
    let selected = workspace.active_project() == Some(project)
        && workspace.projects[project].active_branch == branch;
    Some(worktree(shell, unit, selected))
}

/// What kind of pane `content` makes.
pub(crate) fn kind(content: &Content) -> PaneKind {
    match content {
        Content::Chat(_) | Content::CliChat(_) => PaneKind::Chat,
        Content::Terminal(_) => PaneKind::Terminal,
        Content::Browser(_) => PaneKind::Browser,
        Content::Editor(Editor::Untitled | Editor::File(_)) => PaneKind::Editor,
        Content::Editor(Editor::Changes(_)) => PaneKind::Changes,
        Content::Desktop(_) => PaneKind::Desktop,
        Content::Device(_) => PaneKind::Device,
        Content::Launcher => PaneKind::Launcher,
    }
}

/// Pane `pane`, the one with the keyboard when `focused`: what it is, and what it shows, a
/// page's address, a file's path whether it's open or waits for its tab to be shown and
/// whether it has unsaved edits once open, a terminal's handle.
pub(crate) fn pane(shell: &Shell, pane: &Pane, focused: bool, cx: &App) -> PaneInfo {
    let of = || PaneInfo {
        pane: pane.id,
        kind: kind(&pane.content),
        title: pane.title.to_string(),
        url: None,
        file: None,
        unsaved: None,
        terminal: None,
        focused,
    };
    match &pane.content {
        Content::CliChat(chat) => PaneInfo {
            terminal: terminal_handle(shell, chat.terminal, cx),
            ..of()
        },
        Content::Terminal(id) => PaneInfo {
            terminal: id.and_then(|id| terminal_handle(shell, id, cx)),
            ..of()
        },
        Content::Browser(browser) => PaneInfo {
            url: browser.address().map(str::to_owned),
            ..of()
        },
        Content::Editor(Editor::File(file)) => PaneInfo {
            file: Some(file.path(cx).display().to_string()),
            unsaved: match file {
                EditorFile::Open(file) => Some(file.read(cx).is_dirty()),
                EditorFile::Unopened(_) => None,
            },
            ..of()
        },
        Content::Chat(_)
        | Content::Editor(Editor::Untitled | Editor::Changes(_))
        | Content::Desktop(_)
        | Content::Device(_)
        | Content::Launcher => of(),
    }
}

/// Terminal `id`'s handle in the daemon: its view's, once it's made, else the one it was
/// brought back or opened with.
fn terminal_handle(shell: &Shell, id: u64, cx: &App) -> Option<String> {
    let shown = shell.terminals.view(id);
    let handle = shown.as_ref().and_then(|view| view.read(cx).handle().cloned());
    handle.or_else(|| shell.terminals.handle(id).cloned()).map(|handle| handle.to_string())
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

/// Where pane `id` is: its tab's index and its checkout, as a caller of this Mac finds it.
pub(crate) fn place(shell: &Shell, id: u64) -> Result<PanePlace, ControlError> {
    let at = resolve::pane(&shell.workspace, id)?;
    Ok(place_at(shell, id, at, &Sight::Whole))
}

/// Pane `id` in the tab at `at`, its tab numbered among those `sight` sees.
pub(crate) fn place_at(shell: &Shell, id: u64, (project, branch, tab): TabAt, sight: &Sight) -> PanePlace {
    let unit = &shell.workspace.projects[project].branches[branch];
    PanePlace {
        pane: id,
        tab: count(seen_index(sight, unit, tab)),
        worktree: unit.worktree.path.display().to_string(),
    }
}

/// A count as the outputs carry it.
pub(crate) fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The tabs of the worktrees at `units` in `sight`, the person's own pages listed apart to a
/// caller of this Mac, as `tab_list` lists them.
pub(crate) fn tabs(
    shell: &Shell,
    (units, sight): (&[(usize, usize)], &Sight),
    window: &Window,
    cx: &App,
) -> TabListOutput {
    let workspace = &shell.workspace;
    let focused = shell.focused_pane(window, cx);
    let selected =
        (workspace.active_project()).zip(workspace.project().map(|project| project.active_branch));
    let worktrees = (units.iter())
        .map(|&(project, branch)| {
            let unit = &workspace.projects[project].branches[branch];
            let shown = selected == Some((project, branch));
            let tabs = (unit.tabs().iter().enumerate())
                .filter(|(_, tab)| sees_tab(sight, tab))
                .enumerate()
                .map(|(index, (at, tab))| {
                    let focused = focused.filter(|_| shown);
                    tab_info(shell, (index, tab), Some(at) == unit.shown(), focused, cx)
                })
                .collect();
            WorktreeTabs {
                path: unit.worktree.path.display().to_string(),
                tabs,
            }
        })
        .collect();
    let persons = match sight {
        Sight::Whole => persons(shell, focused, cx),
        Sight::Seat(_) => PersonsTabs::default(),
    };
    TabListOutput { worktrees, persons }
}

/// The tab `tab` at `index` where it is, the one shown there when `selected`, its pane
/// `focused` having the keyboard.
fn tab_info(
    shell: &Shell,
    (index, tab): (usize, &Tab),
    selected: bool,
    focused: Option<u64>,
    cx: &App,
) -> TabInfo {
    TabInfo {
        index: count(index),
        selected,
        layout: tree(tab),
        panes: (tab.panes().into_iter())
            .map(|pane| self::pane(shell, pane, focused == Some(pane.id), cx))
            .collect(),
    }
}

/// The person's own pages: the pinned, and every space's loose ones, the one shown in place of
/// the worktree's tab selected, its pane `focused` having the keyboard.
fn persons(shell: &Shell, focused: Option<u64>, cx: &App) -> PersonsTabs {
    let workspace = &shell.workspace;
    let shown = workspace.apart_shown_key();
    let listed = |(index, tab): (usize, &Tab)| {
        let selected = shown == Some(tab.first().id);
        tab_info(shell, (index, tab), selected, focused.filter(|_| selected), cx)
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
