//! A host's repositories of a project (`docs/hosts.md` 3.3): those of the host's projects known
//! by the project's key, and the bare one the service makes in its own folder for a project that
//! first comes to the host, with a move's arrival or a new worktree whose base another host reads
//! (6.4). It's made with the remote URL the project has where it came from, and recorded as one
//! of the host's projects at once, so that whatever else of the project comes meanwhile comes to
//! it too; it goes, with the project, when what it was made for is undone and nothing else came
//! to it.

use std::io;
use std::path::{Path, PathBuf};

use koyo_git::Repo;
use koyo_workspace_control::{Code, Failure, Key, MoveId};

use crate::service::{Service, stored};
use crate::wire;

impl Service {
    /// The host's repositories of the project known by `key`, as git lists their checkouts now,
    /// those with a main checkout first. One git can't read is passed over.
    pub(super) fn repositories(&self, key: &Key) -> Vec<(Repo, Vec<koyo_git::Worktree>)> {
        let paths: Vec<PathBuf> = (self.store.lock().projects())
            .filter(|(_, known)| *known == key)
            .map(|(path, _)| path.to_owned())
            .collect();
        let mut listed: Vec<_> = (paths.iter())
            .filter_map(|path| {
                (self.open_listing(path))
                    .inspect_err(|failure| {
                        log::warn!("couldn't list {}: {}", path.display(), failure.message);
                    })
                    .ok()
            })
            .collect();
        listed.sort_by_key(|(_, worktrees)| !worktrees.iter().any(|checkout| checkout.is_main));
        listed
    }

    /// Where a bare repository made for a project called `name` goes: a folder of its own in
    /// the service's.
    pub(super) fn new_repository(&self, name: &str) -> Result<PathBuf, Failure> {
        let root = self.store.lock().dir().repositories();
        let root = real_folder(&root).map_err(|error| made(&root, &error))?;
        let slug = koyo_worktree_names::slugify(name);
        let free =
            koyo_git::free_folder(&slug, |folder| root.join(format!("{folder}.git")).exists())
                .ok_or_else(|| {
                    Failure::new(Code::Internal, format!("No folder is free for {name}."))
                })?;
        Ok(root.join(format!("{free}.git")))
    }

    /// Makes the bare repository at `project`, its remote at `origin` if the project has one,
    /// as a project of the host's known by `key`; the projects' followers hear of it.
    pub(super) fn make_repository(
        &self,
        project: &Path,
        origin: Option<&str>,
        key: &Key,
    ) -> Result<Repo, Failure> {
        let repo =
            Repo::init_bare(&self.places.of(project), project, origin).map_err(wire::git)?;
        let mut store = self.store.lock();
        if (store.adopt(repo.path(), key)).map_err(|error| stored(&error))? {
            self.follows.tell_projects(&store);
        }
        Ok(repo)
    }

    /// Removes the repository at `project`, made for a project the host hadn't, and the
    /// project, unless a checkout is in it or a move to here not settled, other than `but`,
    /// arrives in it.
    pub(super) fn unmake_repository(
        &self,
        project: &Path,
        but: Option<&MoveId>,
    ) -> Result<(), Failure> {
        if let Ok(repo) = self.open(project)
            && !repo.worktrees().map_err(wire::git)?.is_empty()
        {
            return Ok(());
        }
        let mut store = self.store.lock();
        if (store.arriving().iter())
            .any(|other| other.project == *project && Some(&other.coming.id) != but)
        {
            return Ok(());
        }
        if store.remove(project).map_err(|error| stored(&error))? {
            self.follows.tell_projects(&store);
        }
        drop(store);
        match std::fs::remove_dir_all(project) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Failure::new(
                Code::Internal,
                format!("Couldn't remove {}: {error}", project.display()),
            )),
            _ => Ok(()),
        }
    }
}

/// `folder`, made if it isn't there, as the system spells it, which is how git lists it.
pub(super) fn real_folder(folder: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    folder.canonicalize()
}

pub(super) fn made(folder: &Path, error: &io::Error) -> Failure {
    Failure::new(
        Code::Internal,
        format!("Couldn't make {}: {error}", folder.display()),
    )
}
