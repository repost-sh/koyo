//! **Restart Container** (`worktrees.restart`, `docs/cloud.md` 3.5), how a change to a worktree's
//! `.koyo/` reaches its container: its keeper (`keeper`) stops watching, the container is let
//! shut down for 30 seconds, then stopped outright if it hasn't, started again, and runs its
//! start sequence, its row saying it's starting from the moment it's asked until it runs or says
//! why its start failed. Refused while its container is being made, or starting. A container is
//! stopped the same way as its worktree is parked (`park`).

use std::path::Path;
use std::time::Duration;

use koyo_incus::StateChange;
use koyo_workspace_control::{Code, Failure, WorktreeId};

use crate::cloud::prepare::WORKTREES;
use crate::service::Service;

/// How long a restart lets the container shut down before it stops it outright.
const SHUTDOWN: Duration = Duration::from_secs(30);

impl Service {
    /// **Restart Container** of the worktree `worktree` of `project`.
    pub(crate) fn restart_container(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(), Failure> {
        self.listed(project)?;
        let making = self.store.lock().makings().iter().any(|making| making.worktree == *worktree);
        if making {
            return Err(Failure::new(Code::Refused, "Its container is being made."));
        }
        let kept = self.cloud.keepers.of(project, worktree).ok_or_else(|| {
            let host = &self.host.name;
            Failure::new(Code::NotFound, format!("No container of {worktree} runs on {host}."))
        })?;
        kept.restart()?;
        self.follows.changed(project);
        Ok(())
    }

    /// Stops the container `name`, letting it shut down first, then starts it again.
    pub(super) fn restart(&self, name: &str) -> Result<(), String> {
        self.shut_down(name)?;
        let client = self.cloud.client(WORKTREES);
        (client.change_state(name, StateChange::Start)).map_err(|error| error.to_string())
    }

    /// Stops the container `name`, unless it's stopped: lets it shut down for [`SHUTDOWN`], then
    /// stops it outright if it hasn't.
    pub(crate) fn shut_down(&self, name: &str) -> Result<(), String> {
        let client = self.cloud.client(WORKTREES);
        let incus = |error: koyo_incus::IncusError| error.to_string();
        let (instance, _) = client.instance(name).map_err(incus)?;
        if instance.status == "Running" {
            let shut = client.change_state(name, StateChange::Stop { timeout: SHUTDOWN });
            if let Err(error) = shut {
                log::info!("{name} didn't shut down: {error}");
                client.change_state(name, StateChange::ForceStop).map_err(incus)?;
            }
        }
        Ok(())
    }
}
