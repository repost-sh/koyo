//! The worktree's terminal group in the Mac's app of the phone's tests (`mac.rs`), as its tabs
//! change: a terminal of its own put in it, one of it taken out into a tab of its own, and a tab
//! of a chat beside it as the person at the Mac opens one.

use koyo_app_api::ControlError;
use koyo_app_api::ops::shared::{Axis, GroupedTerminal, PaneInfo, PaneKind, PaneTree};
use koyo_app_api::ops::tab::TabInfo;

/// What the Mac calls a terminal group's pane, whichever terminal it shows.
pub const GROUP_TITLE: &str = "Terminals";

/// A pane of `kind` titled `title`, showing nothing yet: every pane the stand-in lays out starts
/// so.
pub fn pane(pane: u64, kind: PaneKind, title: &str) -> PaneInfo {
    PaneInfo {
        pane,
        kind,
        title: title.to_owned(),
        url: None,
        file: None,
        terminal: None,
        chat: None,
        focused: false,
        terminals: Vec::new(),
    }
}

/// A tab of one pane, `pane`, showing the terminal `handle`, titled `title`, on its own.
pub fn own_tab(pane: u64, handle: &str, title: &str) -> TabInfo {
    TabInfo {
        index: 0,
        selected: false,
        layout: PaneTree::Pane { pane },
        panes: vec![PaneInfo {
            terminal: Some(handle.to_owned()),
            ..self::pane(pane, PaneKind::Terminal, title)
        }],
        current: pane,
    }
}

/// A tab of the chat `thread-2`, pane `chat`, beside the worktree's terminal group, pane `group`,
/// of `zsh`, `web` and `tests`, in that order, showing `zsh`.
pub fn group_tab(chat: u64, group: u64) -> TabInfo {
    let terminals: Vec<GroupedTerminal> = (["zsh", "web", "tests"].into_iter())
        .map(|title| GroupedTerminal {
            terminal: format!("term_{title}"),
            title: title.to_owned(),
        })
        .collect();
    TabInfo {
        index: 0,
        selected: false,
        layout: PaneTree::Split {
            axis: Axis::Row,
            ratio: 0.5,
            first: Box::new(PaneTree::Pane { pane: chat }),
            second: Box::new(PaneTree::Pane { pane: group }),
        },
        panes: vec![
            PaneInfo {
                chat: Some("thread-2".to_owned()),
                ..pane(chat, PaneKind::Chat, "Review the docs")
            },
            PaneInfo {
                terminal: terminals.first().map(|shown| shown.terminal.clone()),
                terminals,
                ..pane(group, PaneKind::TerminalGroup, GROUP_TITLE)
            },
        ],
        current: chat,
    }
}

/// `group`, the worktree's terminal group, or the pane that becomes it, holding `grouped` last
/// and showing it.
pub fn group_shows(group: &mut PaneInfo, grouped: GroupedTerminal) {
    group.kind = PaneKind::TerminalGroup;
    GROUP_TITLE.clone_into(&mut group.title);
    group.terminal = Some(grouped.terminal.clone());
    group.terminals.push(grouped);
}

/// Takes the terminal `handle` out of `group`, the worktree's terminal group, which shows the one
/// before it, or the next for the first, if it showed that one, as the Mac's group does: the terminal taken; or, the group's
/// only terminal, none, `group` the terminal's pane of its own. Refused for a terminal the group
/// doesn't hold.
pub fn group_leaves(
    group: &mut PaneInfo,
    handle: &str,
) -> Result<Option<GroupedTerminal>, ControlError> {
    let at = (group.terminals.iter()).position(|grouped| grouped.terminal == handle);
    let at = at.ok_or_else(|| {
        ControlError::invalid_input(format!("The terminal group holds no {handle}."))
    })?;
    if let [only] = group.terminals.as_slice() {
        group.kind = PaneKind::Terminal;
        group.title.clone_from(&only.title);
        group.terminals.clear();
        return Ok(None);
    }
    let gone = group.terminals.remove(at);
    if group.terminal.as_deref() == Some(handle) {
        let shown = group.terminals.get(at.saturating_sub(1));
        group.terminal = shown.map(|shown| shown.terminal.clone());
    }
    Ok(Some(gone))
}
