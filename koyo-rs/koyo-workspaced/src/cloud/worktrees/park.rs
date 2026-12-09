//! A worktree's container parked as the work leaves it for another host (`docs/cloud.md` 3.2,
//! 3.6, `docs/hosts.md` 4.3 step 9): its keeper stands aside and the server's boot no longer
//! starts it, so no restart of the service or the server runs it again; then its copy is parked
//! as any copy is (`crate::moves`), in its own repository, while it still runs, so its chats can
//! be forgotten in it; then its branches are fetched into the server's repository once more and
//! it's stopped. Each step can be taken again, as a move the service's restart cut short is
//! settled once more: the container is started for the steps that run in it, if it stopped.

use std::path::Path;

use koyo_workspace_control::WorktreeId;

use crate::service::Service;

impl Service {
    /// Parks the container `name` of the worktree `worktree` of `project`, with `parked` taking
    /// the steps that park its copy, as the module says.
    pub(crate) fn park_container(
        &self,
        (project, worktree): (&Path, &WorktreeId),
        name: &str,
        parked: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        self.cloud.keepers.stand_aside(name);
        self.set_autostart(name, false)?;
        self.boot(name)?;
        parked()?;
        self.keep_branches(project, worktree, name, false)?;
        self.shut_down(name)
    }
}
