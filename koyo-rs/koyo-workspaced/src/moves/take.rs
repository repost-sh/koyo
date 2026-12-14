//! A branch taken from another host (`TakeBranch`): a project's
//! environment, saved on a server, on its branch in this Mac's repository of the project. The
//! server asks this Mac's service to take it; this Mac asks the server to send the project, as a
//! new worktree whose base the server reads does (`base`), fetches the branch through the pipe
//! under a ref of the fetch's, so none of its branches is touched yet, then takes it as itself,
//! as far as git allows: made, or brought forward, never moved back nor one checked out here. The
//! fetch's ref goes however that went.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{Code, Failure, FetchId, Key};

use super::base::NO_REPOSITORY;
use super::reach;
use crate::cloud::environment::save::Taker;
use crate::service::{Service, no_git};
use crate::store::minted;
use crate::wire;

impl Service {
    /// Takes the branch `branch` of the project known by `key` from the host `from` into this
    /// host's repository of the project: `TakeBranch`.
    pub(crate) fn take_branch(&self, key: &Key, from: DeviceId, branch: &str) -> Result<(), Failure> {
        if koyo_git::version().is_none() {
            return Err(no_git());
        }
        let here = reach::this_device(&self.gateway)?;
        let fetch = FetchId(minted());
        reach::client(&self.gateway, from, &self.release)
            .and_then(|source| source.send_project(key, here, &fetch, Vec::new()))
            .map_err(|error| Failure::new(Code::Internal, error.to_string()))?;
        let words = self.pipe_words(&fetch);
        let words: Vec<&OsStr> = words.iter().map(OsString::as_os_str).collect();
        self.take_branch_through(key, branch, &fetch, (self.own.program.as_path(), &words[..]))
    }

    /// Takes the branch `branch` of the project known by `key` into this host's repository of
    /// it, fetched under a ref of the fetch `fetch` from the host at the other end of `pipe`,
    /// which is let go after.
    pub(crate) fn take_branch_through(
        &self,
        key: &Key,
        branch: &str,
        fetch: &FetchId,
        pipe: (&Path, &[&OsStr]),
    ) -> Result<(), Failure> {
        let (repo, _) = (self.repositories(key).into_iter().next())
            .ok_or_else(|| Failure::new(Code::NotFound, NO_REPOSITORY))?;
        let base = koyo_git::Ref::Local(branch.to_owned());
        let taken = (repo.fetch_base_through(&base, &fetch.0, pipe, false))
            .and_then(|_| repo.take_branch(&fetch.0, branch));
        if let Err(error) = repo.forget_base(&fetch.0) {
            log::warn!("couldn't let go of a branch taken: {}", error.message);
        }
        taken.map_err(wire::git)
    }

    /// What has the host `to` take a branch of a project from this one, asked through the
    /// gateway when it's taken (`TakeBranch`).
    pub(crate) fn taker(&self, to: DeviceId) -> Result<Taker, Failure> {
        let here = reach::this_device(&self.gateway)?;
        let (gateway, release) = (self.gateway.clone(), self.release.clone());
        Ok(Box::new(move |key, branch| {
            reach::client(&gateway, to, &release)
                .and_then(|there| there.take_branch(key, here, branch))
                .map_err(|error| error.to_string())
        }))
    }
}
