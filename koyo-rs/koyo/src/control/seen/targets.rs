//! What a resolver finds, as an act takes it: a target holds what its thing is known by, never
//! where it stands in a list, and every act finds it again by that, so a call that waits acts
//! on what it found or on nothing, never on what took its place. Only `seen/` makes one.

use std::path::PathBuf;

use koyo_agent::protocol::ids::ThreadId;
use koyo_app_control::ControlError;
use koyo_term_control::Handle;

use super::resolve::TabAt;
use super::sight::{sees_at, seat_unit};
use crate::control::caller::Sight;
use crate::model::{Project, Workspace};
use crate::place::{HostId, Key, Seat, WorktreeId};

/// A project, by its key, and the host of the part its operations act on.
#[derive(Clone, Debug)]
pub(crate) struct ProjectAt {
    key: Key,
    host: HostId,
}

/// A worktree, by where it is: its host, and its folder there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorktreeAt {
    seat: Seat,
}

/// A pane of a worktree's tab, by its id.
#[derive(Clone, Copy, Debug)]
pub(crate) struct PaneAt {
    id: u64,
}

/// A terminal Koyo runs, by its host and its handle in that host's daemon.
#[derive(Clone, Debug)]
pub(crate) struct TerminalAt {
    host: HostId,
    handle: Handle,
}

/// A chat, by its host and its id there, and the folder it's of, which it never leaves.
#[derive(Clone, Debug)]
pub(crate) struct ChatAt {
    host: HostId,
    id: ThreadId,
    folder: PathBuf,
}

/// A worktree's tab closed lately, by the worktree it was closed from and the pane it showed
/// first, which it keeps closed.
#[derive(Clone, Debug)]
pub(crate) struct ClosedAt {
    worktree: WorktreeId,
    pane: u64,
}

impl ProjectAt {
    /// `project`, acted on through its part on `host`.
    pub(super) fn of(project: &Project, host: HostId) -> ProjectAt {
        ProjectAt {
            key: project.key.clone(),
            host,
        }
    }

    /// Where it is in `workspace` now, and its main checkout on its part's host, while it's in
    /// `sight`: a seat's own project, through its part on the seat's host.
    pub(super) fn find(&self, workspace: &Workspace, sight: &Sight) -> Result<(usize, Seat), ControlError> {
        let at = workspace.project_index(&self.key).ok_or_else(|| went("The project"))?;
        if let Some(held) = sight.held()
            && (self.host != held.seat.host || seat_unit(workspace, held)?.0 != at)
        {
            return Err(went("The project"));
        }
        let part = workspace.projects[at].part(&self.host);
        let seat = part.map(|part| part.seat.clone()).ok_or_else(|| went("The project's checkout on its host"))?;
        Ok((at, seat))
    }
}

impl WorktreeAt {
    /// The worktree at `seat`.
    pub(super) fn at(seat: Seat) -> WorktreeAt {
        WorktreeAt { seat }
    }

    /// Where it is in `workspace` now, as `(project, branch)`, while it's in `sight`.
    pub(super) fn find(&self, workspace: &Workspace, sight: &Sight) -> Result<(usize, usize), ControlError> {
        if sight.held().is_some_and(|held| held.seat != self.seat) {
            return Err(went("The worktree"));
        }
        workspace.unit_at(&self.seat).ok_or_else(|| went("The worktree"))
    }

    /// Its seat, while `workspace` lists it in `sight`.
    pub(super) fn found(&self, workspace: &Workspace, sight: &Sight) -> Result<Seat, ControlError> {
        self.find(workspace, sight).map(|_| self.seat.clone())
    }
}

impl ChatAt {
    /// `host`'s chat `id`, of `folder`.
    pub(super) fn of(host: HostId, id: ThreadId, folder: PathBuf) -> ChatAt {
        ChatAt { host, id, folder }
    }

    /// Whether it's in `sight`: a seat's chats are its worktree's on its host.
    pub(super) fn in_sight(&self, sight: &Sight) -> bool {
        sight.held().is_none_or(|held| self.host == held.seat.host && self.folder == held.seat.path)
    }

    /// The host it's on.
    pub(super) fn host(&self) -> &HostId {
        &self.host
    }

    /// Its id there.
    pub(super) fn id(&self) -> &ThreadId {
        &self.id
    }
}

impl PaneAt {
    /// Pane `id`.
    pub(super) fn of(id: u64) -> PaneAt {
        PaneAt { id }
    }

    /// Its id.
    pub(super) fn id(self) -> u64 {
        self.id
    }

    /// Where its tab is in `workspace` now, while the tab is in `sight`.
    pub(super) fn find(self, workspace: &Workspace, sight: &Sight) -> Result<TabAt, ControlError> {
        (workspace.find_pane(|pane| pane.id == self.id))
            .map(|(at, _)| at)
            .filter(|at| sees_at(workspace, sight, *at))
            .ok_or_else(|| went("The pane"))
    }
}

impl TerminalAt {
    /// `host`'s terminal `handle`.
    pub(super) fn of(host: HostId, handle: Handle) -> TerminalAt {
        TerminalAt { host, handle }
    }

    /// The host it runs on.
    pub(super) fn host(&self) -> HostId {
        self.host
    }

    /// Its handle in the daemon.
    pub(super) fn handle(&self) -> &Handle {
        &self.handle
    }
}

impl ClosedAt {
    /// The tab closed from `worktree` that showed `pane` first.
    pub(super) fn of(worktree: WorktreeId, pane: u64) -> ClosedAt {
        ClosedAt { worktree, pane }
    }

    /// The worktree it was closed from, and the pane it showed first.
    pub(super) fn known_by(&self) -> (&WorktreeId, u64) {
        (&self.worktree, self.pane)
    }
}

/// `what` was found, and isn't there now: it went while the call waited.
pub(super) fn went(what: &str) -> ControlError {
    ControlError::not_found(format!("{what} went while this call waited."))
}
