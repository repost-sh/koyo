//! The server's worktrees as their containers hold them (`docs/cloud.md` 3.2, 3.6): the branch
//! each has, which no other worktree on the server may have checked out, read whether the
//! container is current or parked, running or stopped, with the branch of each worktree being
//! made or arriving, whose container has no checkout yet; Koyo's record of a worktree in its own
//! container, found by the worktree's id, and the worktree's copy there, parked or current; a
//! worktree a move leaves, found in its folder here or in its container, with what it's called;
//! and the repository a checkout is a worktree of, the project's here or the container's own.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use koyo_git::Repo;
use koyo_incus::Instance;
use koyo_place::{Container, Place};
use koyo_workspace_control::{Code, Failure, Head, Key, Worktree, WorktreeId};

use super::list::head_in;
use super::{CALLED, InContainer, PROJECT_KEY, WORKTREE_ID, key_value};
use crate::cloud::exec::container;
use crate::cloud::prepare::WORKTREES;
use crate::record::Record;
use crate::service::Service;
use crate::wire;

/// A worktree current here, as a move from here finds it.
pub(crate) struct Checkout {
    /// The repository its checkout is a worktree of: the project's, or its container's own.
    pub repo: Repo,
    pub worktree: Worktree,
    /// What it's called, which a checkout it arrives in elsewhere is named after: its folder's
    /// name, or, in a container, the name the container keeps ([`CALLED`]).
    pub called: String,
}

/// A worktree's copy in a container of its own on the server, and Koyo's record of it.
pub(crate) struct ContainerCopy {
    /// The container's name.
    pub name: String,
    /// Its checkout's folder, as the host names it.
    pub folder: PathBuf,
    pub record: Record,
}

impl Service {
    /// The branches the worktrees of the project known by `key` on the server have, but
    /// `but`'s: each container's, current or parked, as its checkout's `HEAD` says; and those of
    /// the worktrees being made, and arriving, as they're to be.
    pub(crate) fn heads(&self, key: &Key, but: &WorktreeId) -> Result<Vec<String>, Failure> {
        let mut heads = Vec::new();
        let mut coming = HashSet::new();
        {
            let store = self.store.lock();
            for making in store.makings() {
                coming.insert(making.name.clone());
                if making.key == *key && making.worktree != *but {
                    heads.push(making.branch.clone());
                }
            }
            for arriving in store.arriving() {
                let Some(name) = arriving.folder.file_name() else {
                    continue;
                };
                coming.insert(name.to_string_lossy().into_owned());
                if arriving.coming.key == *key && arriving.coming.worktree != *but {
                    heads.push(arriving.coming.branch.clone());
                }
            }
        }
        let value = key_value(key);
        let client = self.cloud.client(WORKTREES);
        for instance in self.containers()? {
            let of = |config: &str| instance.config.get(config);
            let other = of(WORKTREE_ID).is_some_and(|worktree| *worktree != but.0);
            if of(PROJECT_KEY) != Some(&value) || !other || coming.contains(&instance.name) {
                continue;
            }
            let container = container(&client, &self.cloud.layout, &instance.name)
                .map_err(|error| unread(&instance.name, &error))?;
            let head = head_in(&container, &self.cloud.layout)
                .map_err(|error| unread(&instance.name, &error))?;
            if let Head::Branch(branch) = head {
                heads.push(branch);
            }
        }
        Ok(heads)
    }

    /// Koyo's record of the worktree `worktree` in its container on the server, current or
    /// parked, running or stopped; none when it has no container, or one with no record yet.
    pub(crate) fn container_record(
        &self,
        worktree: &WorktreeId,
    ) -> Result<Option<Record>, Failure> {
        let found = (self.containers()?.into_iter())
            .find(|instance| instance.config.get(WORKTREE_ID) == Some(&worktree.0));
        match found {
            Some(instance) => self.record_in(&instance.name),
            None => Ok(None),
        }
    }

    /// The copy of the worktree `worktree` of the project known by `key` in its container on
    /// the server, current or parked, running or stopped, with Koyo's record of it; none when
    /// it has no container, or one with no record yet.
    pub(crate) fn container_copy(
        &self,
        key: &Key,
        worktree: &WorktreeId,
    ) -> Result<Option<ContainerCopy>, Failure> {
        let value = key_value(key);
        let found = self.containers()?.into_iter().find(|instance| {
            instance.config.get(WORKTREE_ID) == Some(&worktree.0)
                && instance.config.get(PROJECT_KEY) == Some(&value)
        });
        let Some(Instance { name, .. }) = found else {
            return Ok(None);
        };
        let record = self.record_in(&name)?;
        Ok(record.map(|record| ContainerCopy {
            folder: self.folder_of(&name),
            name,
            record,
        }))
    }

    /// The worktree `worktree` of `project`, current here: in a folder here, as git lists it
    /// now, or in a container of its own on the server, as it's listed. Refused while its
    /// container is being made.
    pub(crate) fn checkout(
        &self,
        project: &Path,
        worktree: &WorktreeId,
    ) -> Result<Checkout, Failure> {
        let unlisted = match self.listed_worktree(project, worktree) {
            Err(failure) if failure.code == Code::NotFound => failure,
            Err(failure) => return Err(failure),
            Ok((repo, listed)) => {
                let called = (listed.path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                return Ok(Checkout {
                    repo,
                    worktree: listed,
                    called,
                });
            }
        };
        let name = match self.in_container(project, worktree)? {
            Some(InContainer::Made(name)) => name,
            Some(InContainer::Making(_)) => {
                return Err(Failure::new(Code::Refused, "Its container is being made."));
            }
            None => return Err(unlisted),
        };
        let (instance, _) = (self.cloud.client(WORKTREES).instance(&name))
            .map_err(|error| unread(&name, &error))?;
        let listed = (self.made_listed(&instance))
            .map_err(|error| unread(&name, &error))?
            .ok_or(unlisted)?;
        let called = (instance.config.get(CALLED).cloned()).ok_or_else(|| {
            Failure::new(Code::Internal, format!("The container {name} keeps no name."))
        })?;
        Ok(Checkout {
            repo: self.checkout_repository(project, &listed.path)?,
            worktree: listed,
            called,
        })
    }

    /// The repository the checkout at `folder` of `project` is a worktree of: the project's,
    /// for a checkout here; its container's own, for one in a container.
    pub(crate) fn checkout_repository(
        &self,
        project: &Path,
        folder: &Path,
    ) -> Result<Repo, Failure> {
        match self.places.of(folder) {
            Place::Here => self.open(project),
            Place::Container(container) => self.container_repository(container),
        }
    }

    /// The repository of `container`, its own, which its checkout is a worktree of.
    pub(crate) fn container_repository(&self, container: Container) -> Result<Repo, Failure> {
        let repository = self.cloud.layout.repository();
        Repo::open(&Place::Container(container), Path::new(&repository)).map_err(wire::git)
    }

    /// Koyo's record of the worktree in the container `name`; none when it has none yet.
    fn record_in(&self, name: &str) -> Result<Option<Record>, Failure> {
        let layout = &self.cloud.layout;
        let container = container(&self.cloud.client(WORKTREES), layout, name)
            .map_err(|error| unread(name, &error))?;
        let git_dir = format!("{}/worktrees/{name}", layout.repository());
        let place = Place::Container(container);
        (self.records.existing(&place, Path::new(&git_dir))).map_err(|error| unread(name, &error))
    }

    /// The containers of the server's worktrees, made or not.
    fn containers(&self) -> Result<Vec<Instance>, Failure> {
        self.cloud.client(WORKTREES).instances().map_err(|error| {
            Failure::new(Code::Internal, format!("Couldn't list the containers: {error}"))
        })
    }
}

/// Why the container `name` couldn't be read.
fn unread(name: &str, error: &impl std::fmt::Display) -> Failure {
    Failure::new(Code::Internal, format!("Couldn't read the container {name}: {error}"))
}
