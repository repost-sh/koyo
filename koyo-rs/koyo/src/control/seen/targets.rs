//! What a resolver finds, as an act takes it: a target holds what its thing is known by, never
//! where it stands in a list, and every act finds it again by that, so a call that waits acts
//! on what it found or on nothing, never on what took its place. Only `seen/` makes one.

use koyo_app_control::ControlError;

use crate::model::{Project, Workspace};
use crate::place::{HostId, Key, Seat};

/// A project, by its key, and the host of the part its operations act on.
#[derive(Clone, Debug)]
pub(crate) struct ProjectAt {
    key: Key,
    host: HostId,
}

/// A worktree, by where it is: its host, and its folder there.
#[derive(Clone, Debug)]
pub(crate) struct WorktreeAt {
    seat: Seat,
}

impl ProjectAt {
    /// `project`, acted on through its part on `host`.
    pub(super) fn of(project: &Project, host: HostId) -> ProjectAt {
        ProjectAt {
            key: project.key.clone(),
            host,
        }
    }

    /// Where it is in `workspace` now, and its main checkout on its part's host.
    pub(super) fn find(&self, workspace: &Workspace) -> Result<(usize, Seat), ControlError> {
        let at = workspace.project_index(&self.key).ok_or_else(|| went("The project"))?;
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

    /// Where it is in `workspace` now, as `(project, branch)`.
    pub(super) fn find(&self, workspace: &Workspace) -> Result<(usize, usize), ControlError> {
        workspace.unit_at(&self.seat).ok_or_else(|| went("The worktree"))
    }
}

/// `what` was found, and isn't there now: it went while the call waited.
pub(super) fn went(what: &str) -> ControlError {
    ControlError::not_found(format!("{what} went while this call waited."))
}
