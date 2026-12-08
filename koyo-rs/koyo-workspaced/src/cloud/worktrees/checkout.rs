//! A worktree's checkout in its container (`docs/cloud.md` 3.2, 3.5): its base fetched from the
//! server's repository of the project, shared in read-only, into the container's own repository,
//! which the container's environment holds, and the checkout made there on its branch, recorded
//! with the worktree's id; then the refs its base came under let go on both sides. Then the
//! ignored files that came along (C7, E2), read out of the making's own repository on the server,
//! never the project's shared one, and written into the checkout through Incus, never over a file
//! that is there; the making's repository goes once they're written.

use std::io;
use std::path::{Path, PathBuf};

use koyo_git::{NewWorktree, Place, Repo};
use koyo_place::Container;
use koyo_workspace_control::{WorkspaceDir, WorktreeId};

use crate::record::{Record, State};
use crate::service::Service;
use crate::store::Making;
use crate::wire;

/// The repository of the making of `worktree`'s own, in the service's folder `dir`.
pub fn own_repository(dir: &WorkspaceDir, worktree: &WorktreeId) -> PathBuf {
    dir.making_repositories().join(format!("{worktree}.git"))
}

/// Removes the making's own repository at `folder`, if it's there.
pub fn remove_own(folder: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

impl Service {
    /// Makes `making`'s checkout in `container`, at `checkout`, unless it's there: the base
    /// fetched into the container's repository, the checkout made from it and recorded; then the
    /// base's refs let go here and there.
    pub(super) fn check_out(
        &self,
        making: &Making,
        container: &Container,
        checkout: &str,
    ) -> Result<(), String> {
        let place = Place::Container(container.clone());
        let repository = self.cloud.layout.repository();
        let own = Repo::open(&place, Path::new(&repository)).map_err(|error| error.message)?;
        let listed = own.worktrees().map_err(|error| error.message)?;
        if !listed.iter().any(|worktree| worktree.path == Path::new(checkout)) {
            let tip = (own.take_base(&making.project, &making.fetch.0))
                .map_err(|error| error.message)?;
            let new = NewWorktree {
                name: making.called.clone(),
                start: wire::start(making.start.clone()),
                parent: PathBuf::from(&self.cloud.layout.work),
            };
            (own.create_worktree_in(&new, Path::new(checkout), &tip))
                .map_err(|error| error.message)?;
        }
        let git_dir = koyo_git::git_dir(&place, Path::new(checkout)).map_err(|error| error.message)?;
        let record = Record {
            id: making.worktree.clone(),
            state: State::Current,
            moves: 0,
            parked: Vec::new(),
        };
        (self.records.bring(&place, &git_dir, &record)).map_err(|error| error.to_string())?;
        own.forget_base(&making.fetch.0).map_err(|error| error.message)?;
        let server = self.open(&making.project).map_err(|failure| failure.message)?;
        server.forget_base(&making.fetch.0).map_err(|error| error.message)
    }

    /// Writes the ignored files that came along with `making` into its checkout at `checkout`, in
    /// `container`, then removes the making's own repository they came to.
    pub(super) fn write_carried(
        &self,
        making: &Making,
        container: &Container,
        checkout: &str,
    ) -> Result<(), String> {
        let folder = own_repository(self.store.lock().dir(), &making.worktree);
        if making.files {
            let own = Repo::open(&Place::Here, &folder).map_err(|error| error.message)?;
            let carried = own.sent_files(&making.fetch.0).map_err(|error| error.message)?;
            let place = Place::Container(container.clone());
            (koyo_git::write_files(&place, Path::new(checkout), &carried))
                .map_err(|error| error.message)?;
        }
        remove_own(&folder).map_err(|error| format!("Couldn't remove {}: {error}", folder.display()))
    }
}
