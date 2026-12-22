//! What's listed of the tabs: each worktree's, their layouts and panes, and the person's pages.

use koyo_proto::app::v1 as pb;
use koyo_rpc::call::{Invalid, required};
use koyo_rpc::said_as;

use crate::convert::{all, enumerated, enumeration, given, read_all};
use crate::ops::shared::{Axis, GroupedTerminal, OpenKind, PaneInfo, PaneTree};
use crate::ops::tab::{PersonsTabs, TabInfo, TabListInput, TabListOutput, WorktreeTabs};

enumeration!(Axis { Row, Column });

impl TryFrom<pb::PaneKind> for OpenKind {
    type Error = Invalid;

    fn try_from(value: pb::PaneKind) -> Result<Self, Invalid> {
        Ok(match value {
            pb::PaneKind::Terminal => OpenKind::Terminal,
            pb::PaneKind::Browser => OpenKind::Browser,
            pb::PaneKind::Editor => OpenKind::Editor,
            pb::PaneKind::Chat => OpenKind::Chat,
            pb::PaneKind::Desktop => OpenKind::Desktop,
            pb::PaneKind::Device => OpenKind::Device,
            pb::PaneKind::Launcher => OpenKind::Launcher,
            pb::PaneKind::Viewer | pb::PaneKind::TerminalGroup | pb::PaneKind::Unspecified => {
                return Err(Invalid("no new pane is of that kind".to_owned()));
            }
        })
    }
}

impl From<PaneTree> for pb::PaneTree {
    fn from(value: PaneTree) -> Self {
        pb::PaneTree {
            node: Some(match value {
                PaneTree::Pane { pane } => pb::pane_tree::Node::Pane(pane),
                PaneTree::Split {
                    axis,
                    ratio,
                    first,
                    second,
                } => pb::pane_tree::Node::Split(Box::new(pb::Split {
                    axis: i32::from(pb::Axis::from(axis)),
                    ratio,
                    first: Some(Box::new((*first).into())),
                    second: Some(Box::new((*second).into())),
                })),
            }),
        }
    }
}

impl TryFrom<pb::PaneTree> for PaneTree {
    type Error = Invalid;

    fn try_from(value: pb::PaneTree) -> Result<Self, Invalid> {
        Ok(match required(value.node, "a layout")? {
            pb::pane_tree::Node::Pane(pane) => PaneTree::Pane { pane },
            pb::pane_tree::Node::Split(split) => PaneTree::Split {
                axis: enumerated::<pb::Axis, _>(split.axis, "a split's axis")?,
                ratio: split.ratio,
                first: Box::new((*required(split.first, "a split's first side")?).try_into()?),
                second: Box::new((*required(split.second, "a split's second side")?).try_into()?),
            },
        })
    }
}

impl From<PaneInfo> for pb::Pane {
    fn from(value: PaneInfo) -> Self {
        pb::Pane {
            id: value.pane,
            kind: i32::from(pb::PaneKind::from(value.kind)),
            title: value.title,
            url: value.url.unwrap_or_default(),
            file: value.file.unwrap_or_default(),
            terminal: value.terminal.unwrap_or_default(),
            chat: value.chat.unwrap_or_default(),
            focused: value.focused,
            terminals: all(value.terminals),
        }
    }
}

said_as!(GroupedTerminal { terminal; title } in GroupedTerminal);

impl TryFrom<pb::Pane> for PaneInfo {
    type Error = Invalid;

    fn try_from(value: pb::Pane) -> Result<Self, Invalid> {
        Ok(PaneInfo {
            pane: value.id,
            kind: enumerated::<pb::PaneKind, _>(value.kind, "a pane's kind")?,
            title: value.title,
            url: given(value.url),
            file: given(value.file),
            terminal: given(value.terminal),
            chat: given(value.chat),
            focused: value.focused,
            terminals: read_all(value.terminals)?,
        })
    }
}

impl From<TabInfo> for pb::Tab {
    fn from(value: TabInfo) -> Self {
        pb::Tab {
            index: value.index,
            selected: value.selected,
            layout: Some(value.layout.into()),
            panes: all(value.panes),
            current: value.current,
        }
    }
}

impl TryFrom<pb::Tab> for TabInfo {
    type Error = Invalid;

    fn try_from(value: pb::Tab) -> Result<Self, Invalid> {
        Ok(TabInfo {
            index: value.index,
            selected: value.selected,
            layout: required(value.layout, "a tab's layout")?.try_into()?,
            panes: read_all(value.panes)?,
            current: value.current,
        })
    }
}

impl From<TabListOutput> for pb::Tabs {
    fn from(value: TabListOutput) -> Self {
        pb::Tabs {
            worktrees: (value.worktrees.into_iter())
                .map(|worktree| pb::WorktreeTabs {
                    path: worktree.path,
                    tabs: all(worktree.tabs),
                    worktree: worktree.worktree,
                })
                .collect(),
            persons: value.persons.map(|persons| pb::PersonsTabs {
                pinned: all(persons.pinned),
                loose: all(persons.loose),
            }),
        }
    }
}

impl TryFrom<pb::Tabs> for TabListOutput {
    type Error = Invalid;

    fn try_from(value: pb::Tabs) -> Result<Self, Invalid> {
        Ok(TabListOutput {
            worktrees: (value.worktrees.into_iter())
                .map(|worktree| {
                    Ok(WorktreeTabs {
                        path: worktree.path,
                        tabs: read_all(worktree.tabs)?,
                        worktree: worktree.worktree,
                    })
                })
                .collect::<Result<_, Invalid>>()?,
            persons: (value.persons)
                .map(|persons| -> Result<PersonsTabs, Invalid> {
                    Ok(PersonsTabs {
                        pinned: read_all(persons.pinned)?,
                        loose: read_all(persons.loose)?,
                    })
                })
                .transpose()?,
        })
    }
}

said_as!(TabListOutput => tabs in ListTabsResponse, FollowTabsResponse);

said_as!(
    TabListInput {
        worktree: Option::unwrap_or_default, given;
        all: Option::unwrap_or_default, given;
        persons
    } in ListTabsRequest, FollowTabsRequest
);
