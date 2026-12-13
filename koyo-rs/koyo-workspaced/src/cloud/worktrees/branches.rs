//! A worktree's container's branches in the server's repository of its project (`docs/cloud.md`
//! 3.2, E6), so another worktree can be based on its work and nothing is lost with it: every
//! branch the container has under `refs/koyo/worktrees/<id>/`, those it no longer has pruned, and
//! the one it has checked out, read from its `HEAD`, as itself too while no other worktree on the
//! server has it checked out. The server's repository fetches them from the container's own,
//! which `koyo container exec` serves from the checkout, so its `HEAD` is the checkout's, handed
//! the protocol the fetch asks for in a file of the service's own folder. They're
//! fetched each time the container's git settles after a change, and once more, with the commit
//! it has checked out held, as its removal is counted and carried out. One fetch at a time, so
//! two never race for the repository's refs. A saved environment's commit comes from the
//! container the same way (`environment::save`).

use std::ffi::OsStr;
use std::path::Path;

use koyo_place::Config;
use koyo_place::container_exec::{CWD, END, ENVIRONMENT, EXEC, Given, PLAIN, SUBCOMMAND};
use koyo_workspace_control::{Head, WorktreeId};

use super::list::head_in;
use crate::cloud::exec::container;
use crate::cloud::prepare::WORKTREES;
use crate::service::Service;

impl Service {
    /// Fetches the branches of the container `name`, of the worktree `worktree` of `project`,
    /// into the server's repository of the project, and, when `holding`, the commit it has
    /// checked out: the branch kept as itself, if one is.
    pub(crate) fn keep_branches(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        name: &str,
        holding: bool,
    ) -> Result<Option<String>, String> {
        let client = self.cloud.client(WORKTREES);
        let container = container(&client, &self.cloud.layout, name)?;
        let head = head_in(&container, &self.cloud.layout).map_err(|error| error.to_string())?;
        let as_itself = match head {
            Head::Branch(branch) if !self.checked_out_elsewhere(project, worktree, &branch)? => {
                Some(branch)
            }
            Head::Branch(_) | Head::Detached(_) => None,
        };
        let (_given, words) = self.served_from(name)?;
        let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
        let server = self.open(project).map_err(|failure| failure.message)?;
        let _one = self.cloud.keepers.fetching.lock();
        (server.fetch_kept((&self.own.program, &words), &worktree.0, as_itself.as_deref(), holding))
            .map_err(|error| error.message)?;
        Ok(as_itself)
    }

    /// The words after this program's own that serve a fetch from the repository of the
    /// container `name`, its checkout's, from inside it (`koyo container exec`), and the file of
    /// the environment they name, the protocol the fetch asks for, to keep until the fetch ends.
    pub(crate) fn served_from(&self, name: &str) -> Result<(Given, [String; 11]), String> {
        let checkout = self.checkout_of(name);
        let (variable, value) = koyo_git::PROTOCOL;
        let environment = Config::from([(variable.to_owned(), value.to_owned())]);
        let folder = self.store.lock().dir().root().to_path_buf();
        let given = Given::write(&folder, &environment)
            .map_err(|error| format!("Koyo couldn't write a fetch's environment: {error}."))?;
        let file = given.path().to_string_lossy().into_owned();
        let words = [
            SUBCOMMAND,
            EXEC,
            PLAIN,
            ENVIRONMENT,
            &file,
            CWD,
            &checkout,
            END,
            "git",
            "upload-pack",
            &checkout,
        ];
        Ok((given, words.map(str::to_owned)))
    }

    /// Whether a worktree of `project` on the server but `worktree`, current or parked, has
    /// `branch` checked out, or is being made or arriving to.
    fn checked_out_elsewhere(
        &self,
        project: &Path,
        worktree: &WorktreeId,
        branch: &str,
    ) -> Result<bool, String> {
        let key = self.store.lock().key(project).cloned();
        let key = key.ok_or_else(|| crate::service::not_listed(project).message)?;
        let heads = self.heads(&key, worktree).map_err(|failure| failure.message)?;
        Ok(heads.iter().any(|head| head == branch))
    }
}
