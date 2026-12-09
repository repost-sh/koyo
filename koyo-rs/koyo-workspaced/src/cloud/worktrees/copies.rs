//! The server's worktrees as their containers hold them (`docs/cloud.md` 3.2, 3.6): the branch
//! each has, which no other worktree on the server may have checked out, read whether the
//! container is current or parked, running or stopped, with the branch of each worktree being
//! made or arriving, whose container has no checkout yet; and Koyo's record of a worktree in its
//! own container, found by the worktree's id.

use std::collections::HashSet;
use std::path::Path;

use koyo_incus::Instance;
use koyo_workspace_control::{Code, Failure, Head, Key, WorktreeId};

use super::list::head_in;
use super::{PROJECT_KEY, WORKTREE_ID, key_value};
use crate::cloud::exec::container;
use crate::cloud::prepare::WORKTREES;
use crate::record::Record;
use crate::service::Service;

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
        let Some(instance) = found else {
            return Ok(None);
        };
        let layout = &self.cloud.layout;
        let container = container(&self.cloud.client(WORKTREES), layout, &instance.name)
            .map_err(|error| unread(&instance.name, &error))?;
        let git_dir = format!("{}/worktrees/{}", layout.repository(), instance.name);
        let place = koyo_place::Place::Container(container);
        (self.records.existing(&place, Path::new(&git_dir)))
            .map_err(|error| unread(&instance.name, &error))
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
