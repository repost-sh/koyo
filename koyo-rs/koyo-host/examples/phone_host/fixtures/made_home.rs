//! A home no live run gives (`phone_host fixtures`), made of the live one's chat and terminal and
//! serialized as the C boundary carries it: the Mac's spaces, the project in the one shown, and
//! its main checkout's rows as a Mac's tabs arrange them, a split of the terminal and the chat on
//! one row, a terminal group of its own on another, and a terminal alone in its tab, which offers
//! to move it back in the group; and its hosts as the live one lists them.

use std::sync::Arc;

use koyo_app_api::ops::shared::{Axis, GroupedTerminal, PaneInfo, PaneKind, PaneTree};
use koyo_app_api::ops::tab::TabInfo;
use koyo_phone::{Home, HomeRow, HomeSession, HomeSpace, HomeTab, LaidTab, TabShape, ToGroup, Update};
use koyo_term_control::Handle;

use crate::groups::{self, GROUP_TITLE};
use crate::homes::named;
use crate::host::Failed;

/// The home of `alone`'s main checkout, its chat and its terminal, arranged by a Mac's tabs.
pub fn home(alone: &Home) -> Result<Update, Failed> {
    let mut project = (alone.projects())
        .find(|project| project.worktrees.iter().any(|worktree| worktree.worktree.checkout.main))
        .cloned()
        .ok_or("the home has no main checkout")?;
    let worktree = (project.worktrees.iter_mut())
        .find(|worktree| worktree.worktree.checkout.main)
        .ok_or("the project has no main checkout")?;
    let sessions: Vec<HomeSession> = (worktree.rows.iter())
        .filter_map(|row| match row {
            HomeRow::Session { session, .. } => Some(session.clone()),
            HomeRow::Tab(_) => None,
        })
        .collect();
    let chat = sessions.iter().find(|session| matches!(session, HomeSession::Chat { .. }));
    let terminal = sessions.iter().find(|session| matches!(session, HomeSession::Terminal { .. }));
    let (Some(chat), Some(terminal)) = (chat.cloned(), terminal.cloned()) else {
        return Err("the main checkout hasn't a chat and a terminal".into());
    };
    let mac = worktree.worktree.host;
    let grouped = renamed(&terminal, "term_grouped");
    let lone = renamed(&terminal, "term_alone");
    worktree.rows = vec![
        HomeRow::Tab(HomeTab {
            mac,
            place: 0,
            tabs: 3,
            tab: split(named(&terminal).to_owned(), named(&chat).to_owned()),
            sessions: vec![terminal, chat],
            group: None,
        }),
        HomeRow::Tab(HomeTab {
            mac,
            place: 1,
            tabs: 3,
            tab: group("term_grouped"),
            sessions: vec![grouped],
            group: Some(GROUP_TITLE.to_owned()),
        }),
        HomeRow::Session {
            session: lone,
            to_group: Some(ToGroup {
                mac,
                pane: 5,
                terminal: "term_alone".to_owned(),
            }),
        },
    ];
    let space = |id, name: &str, shown, projects| HomeSpace {
        id: Some(id),
        name: Some(name.to_owned()),
        shown,
        projects,
    };
    let spaces = vec![space(1, "Work", true, vec![project]), space(2, "Side", false, vec![])];
    Ok(Update::Home(Box::new(Home {
        picked: alone.picked,
        spaces,
        hosts: alone.hosts.clone(),
    })))
}

/// `terminal`, a terminal's session, as the terminal `handle`.
fn renamed(terminal: &HomeSession, handle: &str) -> HomeSession {
    let mut renamed = terminal.clone();
    if let HomeSession::Terminal { terminal, .. } = &mut renamed {
        Arc::make_mut(terminal).summary.record.handle = Handle(handle.to_owned());
    }
    renamed
}

/// A Mac's tab of `panes`, titled nothing, laid out as `layout`, as the home draws it.
fn drawn(layout: PaneTree, panes: Vec<PaneInfo>) -> TabShape {
    let laid = LaidTab::from(TabInfo {
        index: 0,
        selected: false,
        current: panes[0].pane,
        layout,
        panes,
    });
    TabShape {
        layout: laid.layout,
        pages: laid.pages,
    }
}

/// The tab split between the terminal `terminal` on the left and the chat `chat` on the right.
fn split(terminal: String, chat: String) -> TabShape {
    let layout = PaneTree::Split {
        axis: Axis::Row,
        ratio: 0.5,
        first: Box::new(PaneTree::Pane { pane: 1 }),
        second: Box::new(PaneTree::Pane { pane: 2 }),
    };
    let left = PaneInfo {
        terminal: Some(terminal),
        ..groups::pane(1, PaneKind::Terminal, "")
    };
    let right = PaneInfo {
        chat: Some(chat),
        ..groups::pane(2, PaneKind::Chat, "")
    };
    drawn(layout, vec![left, right])
}

/// The tab of a terminal group, `Terminals`, holding the terminal `terminal`.
fn group(terminal: &str) -> TabShape {
    let grouped = GroupedTerminal {
        terminal: terminal.to_owned(),
        title: String::new(),
    };
    let group = PaneInfo {
        terminals: vec![grouped],
        ..groups::pane(3, PaneKind::TerminalGroup, GROUP_TITLE)
    };
    drawn(PaneTree::Pane { pane: 3 }, vec![group])
}