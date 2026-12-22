//! What the phone's home holds, as the phone's tests (`tests/phone`) and the fixtures look for it:
//! the home an update hands on, its worktrees space by space, and its sessions row by row.

use std::path::Path;

use koyo_phone::{Home, HomeRow, HomeSession, HomeWorktree, Update};

/// The home `update` hands on; none for another update.
pub fn of(update: &Update) -> Option<&Home> {
    match update {
        Update::Home(home) => Some(home),
        _ => None,
    }
}

/// The worktree of `home` at `path`, as it lists it.
pub fn at<'a>(home: &'a Home, path: &Path) -> Option<&'a HomeWorktree> {
    home.worktrees()
        .find(|worktree| worktree.worktree.checkout.path == path)
}

/// Each session of `home`, row by row, with the move its row offers back in a terminal group.
pub fn sessions(home: &Home) -> Vec<(&HomeSession, bool)> {
    (home.worktrees().flat_map(|worktree| &worktree.rows))
        .flat_map(|row| match row {
            HomeRow::Tab(tab) => tab.sessions.iter().map(|session| (session, false)).collect(),
            HomeRow::Session { session, to_group } => vec![(session, to_group.is_some())],
        })
        .collect()
}

/// What `session` is known by: a chat's id, a terminal's handle.
pub fn named(session: &HomeSession) -> &str {
    match session {
        HomeSession::Chat { thread, .. } => &thread.summary.id.0,
        HomeSession::Terminal { terminal, .. } => &terminal.summary.record.handle.0,
    }
}

/// Whether `session` is the chat `id`.
pub fn is_chat(session: &HomeSession, id: &str) -> bool {
    matches!(session, HomeSession::Chat { .. }) && named(session) == id
}

/// Whether `session` is the terminal `handle`.
pub fn is_terminal(session: &HomeSession, handle: &str) -> bool {
    matches!(session, HomeSession::Terminal { .. }) && named(session) == handle
}
