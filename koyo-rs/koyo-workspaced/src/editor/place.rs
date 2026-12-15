//! Where a worktree whose Editor is asked for is, and a file shown in it.

use std::path::Path;

use koyo_place::Exec;
use koyo_workspace_control::{Code, ContainerState, Failure, WorktreeId};

use super::Where;
use crate::cloud::worktrees::InContainer;
use crate::rpc::no_file;
use crate::service::Service;

impl Service {
    /// Where the worktree `worktree` of `project` is, and whether its container runs, as one on
    /// this host always does. Refused `NOT_FOUND` for a worktree the project doesn't have.
    pub(crate) fn editor_place(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<(Where, bool), Failure> {
        let listing = self.list(project)?;
        let found = (listing.worktrees.into_iter())
            .find(|each| each.id == *worktree)
            .ok_or_else(|| {
                let words = format!("{} has no worktree {worktree}.", project.display());
                Failure::new(Code::NotFound, words)
            })?;
        let Some(state) = found.container else {
            return Ok((Where::Here { path: found.path }, true));
        };
        let name = match self.in_container(project, worktree)? {
            Some(InContainer::Made(name)) => name,
            Some(InContainer::Making(making)) => making.name,
            None => return Err(self.no_container(worktree)),
        };
        let running = matches!(state, ContainerState::Running);
        Ok((Where::Contained { name, path: found.path }, running))
    }

    /// Whether `path` is a file where the worktree at `place` is: refused `NOT_FOUND` when it
    /// isn't.
    pub(crate) fn editor_file(&self, place: &Where, path: &Path) -> Result<(), Failure> {
        let there = match place {
            Where::Here { .. } => path.is_file(),
            Where::Contained { name, .. } => {
                let argv = ["test", "-f"].map(str::to_owned).into_iter();
                let argv: Vec<String> = argv.chain([path.to_string_lossy().into_owned()]).collect();
                let exec = Exec {
                    argv: &argv,
                    cwd: "/",
                    environment: &koyo_incus::Config::new(),
                };
                let container = self.places.container(name);
                let run = container.run(&exec).map_err(|error| {
                    Failure::new(Code::Internal, format!("Couldn't look in {name}: {error}"))
                })?;
                run.process.wait().is_ok_and(|status| status == 0)
            }
        };
        if there { Ok(()) } else { Err(no_file(path)) }
    }
}
