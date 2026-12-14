//! A new worktree whose base is read on another host (`docs/hosts.md` 6.4, 3.3, H8): the window
//! asks the host it's to be on, naming the host its base is read on. When that's this host, it's
//! made as `CreateWorktree` does. Else this host asks that host's service to send it the
//! project (`SendProject`), which opens the connection the fetch goes over to this host
//! (`pipe`) and says the project's name and remote; fetches the base's commits through the pipe,
//! as an arrival fetches a move's, under a ref of its own, so no branch of this host's is
//! touched; into its repository of the project, or into a bare one it makes with that remote as
//! `origin`, a project of the host's from then on (`repository`); then makes the worktree there
//! from the base as it is on the other host, with an id of its own. When the fetch or the
//! worktree fails, a repository made for it goes again, unless something else came to it
//! meanwhile.
//!
//! On a server the worktree is made in a container of its own (`docs/cloud.md` 3.2, 3.5), once
//! Cloud there is ready, with the ignored files of the project's main checkout on the other host
//! that the person ticked (C7). They come in the same fetch as the base, which the server then
//! fetches into a repository of the making's own, never its repository of the project, which is
//! shared into every container of the project, so no other container can read them (E2); the
//! project's repository takes the base alone from it. The host that sends them keeps them under
//! a ref of the fetch's until the fetch is served.
//!
//! The worktree a project's environment is set up in (`docs/cloud.md` 4.2, `SetUpEnvironment`) is
//! made the same way, on a server alone, called `environment` on a new branch under `koyo/`,
//! [`koyo_workspace_control::ENVIRONMENT_BRANCH`], from a base that may have no environment.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_gateway_control::DeviceId;
use koyo_workspace_control::{
    Code, CreatedIn, Failure, FetchId, Key, Offered, Ref, Sending, Start, WorktreeId,
};

use super::{pipe, reach};
use crate::cloud::worktrees::{self, Asked, Purpose, base_of};
use crate::service::{Service, no_git};
use crate::store::minted;
use crate::wire;

/// Why a host that hasn't the project can't make one of its worktrees, send it or take one of
/// its branches.
pub(super) const NO_REPOSITORY: &str = "This host has no repository of the project.";

/// A new worktree in a container whose base another host sends: what it's called and starts
/// from, of the project known by `key`, what the sending host said of the project, the fetch
/// its base comes in, and whether files come along.
pub(crate) struct Sent<'a> {
    pub key: &'a Key,
    pub name: String,
    pub start: Start,
    pub sending: Sending,
    pub fetch: FetchId,
    pub files: bool,
    pub purpose: Purpose,
}

impl Service {
    /// Makes the worktree `name` of the project known by `key` here, from `start`, read on the
    /// host `from`: as `CreateWorktree` does when that's this host; else once `start`'s commits
    /// came from `from`, in this host's repository of the project, or in one made for it. The
    /// project's followers, and the projects' for a repository made for it, hear of it.
    pub(crate) fn create_worktree_from(
        self: &Arc<Self>,
        key: &Key,
        name: String,
        start: Start,
        (from, files): (DeviceId, Vec<String>),
    ) -> Result<CreatedIn, Failure> {
        if koyo_git::version().is_none() {
            return Err(no_git());
        }
        let _one = self.moves.making.lock();
        if worktrees::in_containers() {
            self.ready_for_containers()?;
        }
        let here = reach::this_device(&self.gateway)?;
        if worktrees::in_containers() {
            let purpose = Purpose::Work;
            return self.create_container_from(key, name, start, (from, here), &files, purpose);
        }
        if from == here {
            let (repo, _) = (self.repositories(key).into_iter().next())
                .ok_or_else(|| Failure::new(Code::NotFound, NO_REPOSITORY))?;
            let project = repo.path().to_owned();
            let created = self.create(&project, name, start, None)?;
            return Ok(CreatedIn {
                project: wire::project(&project, key),
                worktree: created,
            });
        }
        let fetch = FetchId(minted());
        let sending = reach::client(&self.gateway, from, &self.release)
            .and_then(|source| source.send_project(key, here, &fetch, Vec::new()))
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
                worktree: created,
            }),
            Err(failure) => {
                if made && let Err(undone) = self.unmake_repository(&project, None) {
                    log::warn!("couldn't remove {}: {}", project.display(), undone.message);
                }
                Err(failure)
            }
        }
    }

    /// Sets the environment of the project known by `key` up (`docs/cloud.md` 4.2): makes its
    /// worktree `environment` in a container of its own, on `koyo/environment` made from `base`,
    /// read on the host `from`, which sends `files` along, as a server makes one asked for by
    /// `CreateWorktreeFrom`, though `base` may have no environment. Refused unless Cloud is
    /// ready on this host.
    pub(crate) fn set_up_environment(
        self: &Arc<Self>,
        key: &Key,
        base: Ref,
        (from, files): (DeviceId, Vec<String>),
    ) -> Result<CreatedIn, Failure> {
        if koyo_git::version().is_none() {
            return Err(no_git());
        }
        let _one = self.moves.making.lock();
        self.ready_for_containers()?;
        let here = reach::this_device(&self.gateway)?;
        let (name, start) = set_up(base);
        let purpose = Purpose::Environment;
        self.create_container_from(key, name, start, (from, here), &files, purpose)
    }

    /// Makes the worktree `name` of the project known by `key` in a container of its own, for
    /// `purpose`, from `start`, read on the host `from`, which sends `files` along, unless that's
    /// `here`: in this host's repository of the project, or in one made for it.
    fn create_container_from(
        self: &Arc<Self>,
        key: &Key,
        name: String,
        start: Start,
        (from, here): (DeviceId, DeviceId),
        files: &[String],
        purpose: Purpose,
    ) -> Result<CreatedIn, Failure> {
        if from == here {
            let (repo, _) = (self.repositories(key).into_iter().next())
                .ok_or_else(|| Failure::new(Code::NotFound, NO_REPOSITORY))?;
            let project = repo.path().to_owned();
            let created = self.create_container(&project, name, start, purpose)?;
            return Ok(CreatedIn {
                project: wire::project(&project, key),
                worktree: created,
            });
        }
        let fetch = FetchId(minted());
        let sending = reach::client(&self.gateway, from, &self.release)
            .and_then(|source| source.send_project(key, here, &fetch, files.to_vec()))
            .map_err(|error| Failure::new(Code::Internal, error.to_string()))?;
        let words = self.pipe_words(&fetch);
        let words: Vec<&OsStr> = words.iter().map(OsString::as_os_str).collect();
        let sent = Sent {
            key,
            name,
            start,
            sending,
            fetch,
            files: !files.is_empty(),
            purpose,
        };
        self.container_from_sent(sent, (self.own.program.as_path(), &words[..]))
    }

    /// Makes the worktree `sent` describes in a container of its own, its base, and the files
    /// that come along with it, fetched from the host that sends them at the other end of
    /// `pipe`: in this host's repository of the project, or in one made for it, which goes again
    /// when the worktree can't be made.
    pub(crate) fn container_from_sent(
        self: &Arc<Self>,
        sent: Sent<'_>,
        pipe: (&Path, &[&OsStr]),
    ) -> Result<CreatedIn, Failure> {
        let Sent {
            key,
            name,
            start,
            sending,
            fetch,
            files,
            purpose,
        } = sent;
        let worktree = WorktreeId(minted());
        let (project, made) = self.repository_for(key, &sending)?;
        let own = worktrees::own_repository(self.store.lock().dir(), &worktree);
        let based = (self.fetch_container_base(&project, &start, &fetch, (files.then_some(&own), pipe)))
            .and_then(|tip| {
                self.make_container(Asked {
                    worktree,
                    project: project.clone(),
                    key: key.clone(),
                    name,
                    start,
                    fetch: fetch.clone(),
                    tip,
                    files,
                    identity: sending.identity,
                    purpose,
                })
            });
        match based {
            Ok(worktree) => Ok(CreatedIn {
                project: wire::project(&project, key),
                worktree,
            }),
            Err(failure) => {
                self.undo_container_base(&project, &fetch, &own);
                if made && let Err(undone) = self.unmake_repository(&project, None) {
                    log::warn!("couldn't remove {}: {}", project.display(), undone.message);
                }
                Err(failure)
            }
        }
    }

    /// Fetches the branch `start` starts from into the repository at `project`, under a ref of
    /// the fetch `fetch`, from the host at the other end of `pipe`; when files come along, with
    /// them into a repository of the making's own at `own` first, from which the project's
    /// repository takes the base alone. The tip.
    fn fetch_container_base(
        &self,
        project: &Path,
        start: &Start,
        fetch: &FetchId,
        (own, pipe): (Option<&PathBuf>, (&Path, &[&OsStr])),
    ) -> Result<String, Failure> {
        let repo = self.open(project)?;
        let base = base_of(start);
        let Some(own) = own else {
            return (repo.fetch_base_through(&base, &fetch.0, pipe, false)).map_err(wire::git);
        };
        let private = repo.init_beside(own).map_err(wire::git)?;
        (private.fetch_base_through(&base, &fetch.0, pipe, true)).map_err(wire::git)?;
        repo.take_base(private.path(), &fetch.0).map_err(wire::git)
    }

    /// Undoes what fetching a container's base did: the base let go in the repository at
    /// `project`, and the making's own repository at `own` removed.
    fn undo_container_base(&self, project: &Path, fetch: &FetchId, own: &Path) {
        if let Ok(repo) = self.open(project)
            && let Err(error) = repo.forget_base(&fetch.0)
        {
            log::warn!("couldn't let go of a new worktree's base: {}", error.message);
        }
        if let Err(error) = worktrees::remove_own(own) {
            log::warn!("couldn't remove {}: {error}", own.display());
        }
    }

    /// Of a new worktree on the host `to`: opens the connection of the fetch `fetch` there, which
    /// serves the commits of this host's repository of the project known by `key`, with `files`,
    /// ignored files of its main checkout, kept until the fetch is served; and says the project's
    /// name and remote, and who commits here.
    pub(crate) fn send_project(
        &self,
        key: &Key,
        to: DeviceId,
        fetch: &FetchId,
        files: &[String],
    ) -> Result<Sending, Failure> {
        let Some((repo, checkouts)) = self.repositories(key).into_iter().next() else {
            return Err(Failure::new(Code::NotFound, NO_REPOSITORY));
        };
        let project = repo.path().to_owned();
        let origin = repo.remote_url().map_err(wire::git)?;
        if !files.is_empty() {
            let main = (checkouts.iter().find(|checkout| checkout.is_main)).ok_or_else(|| {
                Failure::new(Code::NotFound, "This host has no checkout of the project.")
            })?;
            repo.carry_sent(&main.path, &fetch.0, files).map_err(wire::git)?;
        }
        let identity = wire::identity(&repo);
        let id = fetch.0.clone();
        let served = move |repo: &koyo_git::Repo| {
            if let Err(error) = repo.forget_sent(&id) {
                log::warn!("couldn't let go of the files a new worktree took: {}", error.message);
            }
        };
        let client = reach::client(&self.gateway, to, &self.release).map_err(io::Error::other);
        let pack = client.and_then(|client| pipe::serve_pack(client, repo.clone(), fetch, served));
        if let Err(error) = pack {
            if let Err(kept) = repo.forget_sent(&fetch.0) {
                log::warn!("couldn't let go of the files a new worktree took: {}", kept.message);
            }
            return Err(Failure::new(Code::Internal, format!("Couldn't reach {to}: {error}")));
        }
        Ok(Sending {
            name: wire::name(&project, key),
            origin,
            identity,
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
        let repo = self.open(project)?;
        let words = self.pipe_words(fetch);
        let words: Vec<&OsStr> = words.iter().map(OsString::as_os_str).collect();
        let pipe = (self.own.program.as_path(), &words[..]);
        let tip = (repo.fetch_base_through(&base_of(start), &fetch.0, pipe, false))
            .map_err(wire::git)?;
        Ok((repo, tip))
    }

    /// The files git ignores in `project`'s main checkout that a new worktree in Cloud offers to
    /// take along: none for a repository with no main checkout.
    pub(crate) fn offered_files(&self, project: &Path) -> Result<Offered, Failure> {
        self.listed(project)?;
        let (repo, checkouts) = self.open_listing(project)?;
        let Some(main) = checkouts.into_iter().find(|checkout| checkout.is_main) else {
            return Ok(Offered { files: Vec::new() });
        };
        let offered = koyo_git::offered_files(repo.place(), &main.path).map_err(wire::git)?;
        Ok(Offered {
            files: offered.into_iter().map(wire::offered).collect(),
        })
    }
}

/// What the worktree a project's environment is set up in is called, and what it checks out: a
/// new branch from `base` under `koyo/`, which make it
/// [`koyo_workspace_control::ENVIRONMENT_BRANCH`].
pub(crate) fn set_up(base: Ref) -> (String, Start) {
    let start = Start::NewBranch {
        base,
        prefix: Some("koyo".to_owned()),
    };
    ("environment".to_owned(), start)
}
