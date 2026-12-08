//! A new worktree whose base is read on another host (`docs/hosts.md` 6.4, 3.3, H8): the window
//! asks the host it's to be on, naming the host its base is read on. When that's this host, it's
//! made as `worktrees.create` does. Else this host asks that host's service to send it the
//! project (`projects.send`), which opens the connection the fetch goes over to this host
//! (`pipe`) and says the project's name and remote; fetches the base's commits through the pipe,
//! as an arrival fetches a move's, under a ref of its own, so no branch of this host's is
//! touched; into its repository of the project, or into a bare one it makes with that remote as
//! `origin`, a project of the host's from then on (`repository`); then makes the worktree there
//! from the base as it is on the other host, with an id of its own. When the fetch or the
//! worktree fails, a repository made for it goes again, unless something else came to it
//! meanwhile.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{Code, CreatedIn, Failure, FetchId, Key, Sending, Start};

use super::{pipe, reach};
use crate::service::{Service, no_git};
use crate::store::minted;
use crate::wire;

/// Why a host that hasn't the project can't make one of its worktrees or send it.
const NO_REPOSITORY: &str = "This host has no repository of the project.";

impl Service {
    /// Makes the worktree `name` of the project known by `key` here, from `start`, read on the
    /// host `from`: as `worktrees.create` does when that's this host; else once `start`'s commits
    /// came from `from`, in this host's repository of the project, or in one made for it. The
    /// project's followers, and the projects' for a repository made for it, hear of it.
    pub(crate) fn create_worktree_from(
        &self,
        key: &Key,
        name: String,
        start: Start,
        from: DeviceId,
    ) -> Result<CreatedIn, Failure> {
        if koyo_git::version().is_none() {
            return Err(no_git());
        }
        let _one = self.moves.making.lock();
        let here = reach::this_device(&self.gateway)?;
        if from == here {
            let (repo, _) = (self.repositories(key).into_iter().next())
                .ok_or_else(|| Failure::new(Code::NotFound, NO_REPOSITORY))?;
            let project = repo.path().to_owned();
            let created = self.create(&project, name, start, None)?;
            return Ok(CreatedIn {
                project: wire::project(&project, key),
                worktree: created.worktree,
            });
        }
        let fetch = FetchId(minted());
        let source = reach::client(&self.gateway, from, &self.release);
        let sending = (source.send_project(key, here, &fetch))
            .map_err(|error| Failure::new(Code::Internal, error.to_string()))?;
        let (project, made) = self.repository_for(key, &sending)?;
        let based = self
            .fetch_base(&project, &start, &fetch)
            .and_then(|(repo, tip)| {
                let created = self.create(&project, name, start, Some(&tip));
                if let Err(error) = repo.forget_base(&fetch.0) {
                    log::warn!(
                        "couldn't let go of a new worktree's base: {}",
                        error.message
                    );
                }
                created
            });
        match based {
            Ok(created) => Ok(CreatedIn {
                project: wire::project(&project, key),
                worktree: created.worktree,
            }),
            Err(failure) => {
                if made && let Err(undone) = self.unmake_repository(&project, None) {
                    log::warn!("couldn't remove {}: {}", project.display(), undone.message);
                }
                Err(failure)
            }
        }
    }

    /// Of a new worktree on the host `to`: opens the connection of the fetch `fetch` there, which
    /// serves the commits of this host's repository of the project known by `key`, and says the
    /// project's name and remote.
    pub(crate) fn send_project(
        &self,
        key: &Key,
        to: DeviceId,
        fetch: &FetchId,
    ) -> Result<Sending, Failure> {
        let Some((repo, _)) = self.repositories(key).into_iter().next() else {
            return Err(Failure::new(Code::NotFound, NO_REPOSITORY));
        };
        let project = repo.path().to_owned();
        let origin = repo.remote_url().map_err(wire::git)?;
        pipe::serve_pack(self, to, repo, fetch).map_err(|error| {
            Failure::new(Code::Internal, format!("Couldn't reach {to}: {error}"))
        })?;
        Ok(Sending {
            name: wire::name(&project, key),
            origin,
        })
    }

    /// The repository the project known by `key` gets here, as `sending` describes it: the
    /// one a move to here made meanwhile, else one made now; and whether it was.
    fn repository_for(&self, key: &Key, sending: &Sending) -> Result<(PathBuf, bool), Failure> {
        let _arrivals = self.moves.arriving.lock();
        if let Some((repo, _)) = self.repositories(key).into_iter().next() {
            return Ok((repo.path().to_owned(), false));
        }
        let project = self.new_repository(&sending.name)?;
        let repo = self.make_repository(&project, sending.origin.as_deref(), key)?;
        Ok((repo.path().to_owned(), true))
    }

    /// Fetches the branch `start` starts from into the repository at `project`, through this
    /// program's own pipe to the connection of the fetch `fetch`, under a ref of the fetch's: the
    /// repository, and the tip fetched.
    fn fetch_base(
        &self,
        project: &Path,
        start: &Start,
        fetch: &FetchId,
    ) -> Result<(koyo_git::Repo, String), Failure> {
        let base = match start {
            Start::NewBranch { base, .. } => base,
            Start::Existing { branch } => branch,
        };
        let repo = koyo_git::Repo::open(project).map_err(wire::git)?;
        let words = self.pipe_words(fetch);
        let words: Vec<&OsStr> = words.iter().map(OsString::as_os_str).collect();
        let base = wire::from_ref(base.clone());
        let pipe = (self.own.program.as_path(), &words[..]);
        let tip = (repo.fetch_base_through(&base, &fetch.0, pipe)).map_err(wire::git)?;
        Ok((repo, tip))
    }
}
