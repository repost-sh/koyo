//! A move to this host, as the destination takes it (`docs/hosts.md` 4.3, steps 5 to 7): asked
//! by the source how the worktree would arrive, then to receive it. The worktree arrives in the
//! repository of the project's key with a main checkout if the host has one, else in any of that
//! key, else in a bare repository made for it in the service's folder (3.3); in the copy it left
//! parked here when there is one (4.5), else in a checkout made in the host's worktrees folder
//! under the project's name. The store keeps the move from before its first step until the source
//! settles it (`settle`), each step written before it's taken, and the checkout it makes is kept
//! from every listing until it turns over. Each step a source asks of here is taken one at a time;
//! receiving a move runs on a thread of its own, and its source follows how it stands
//! (`FollowReception`): told each time the environment it needs begins or ends being made, then
//! how receiving ended. On a server the worktree arrives in a container of its own instead
//! (`arrival`).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_gateway_control::System;
use koyo_git::{GitError, MoveError, Ref, Repo};
use koyo_workspace_control::{
    Checked, Code, Coming, Failure, Key, MoveId, Reason, Reception, WorktreeId,
};

use super::Arrivals;
use super::repository::{made, real_folder};
use crate::cloud::worktrees::in_containers;
use crate::follow::Follower;
use crate::record::{Record, State};
use crate::service::{Service, stored, unkept};
use crate::store::{Arrive, Arriving, Landing};
use crate::wire;

/// Where a move of a worktree would land here.
pub(super) enum Place {
    /// For the first time, in `repo` if the host has a repository of the project.
    First {
        repo: Option<Repo>,
    },
    /// In the copy it left parked at `folder`, in `repo`, on the branch `parked_on`.
    Parked {
        repo: Repo,
        folder: PathBuf,
        parked_on: String,
    },
    Refused(Reason),
}

/// A copy of a worktree here, and Koyo's record of it.
pub(super) struct Copy {
    pub repo: Repo,
    /// The checkouts of `repo`, as they were listed with the copy.
    pub checkouts: Vec<koyo_git::Worktree>,
    pub folder: PathBuf,
    pub record: Record,
}

/// Why a step of a move to here wasn't taken.
pub(super) enum Halt {
    /// What here stops it, found before anything changed.
    Refused(Reason),
    Failed(Failure),
}

impl From<MoveError> for Halt {
    fn from(error: MoveError) -> Self {
        match error {
            MoveError::Refused(refusal) => Halt::Refused(wire::reason(refusal)),
            MoveError::Failed(error) => Halt::Failed(wire::git(error)),
        }
    }
}

impl From<GitError> for Halt {
    fn from(error: GitError) -> Self {
        Halt::Failed(wire::git(error))
    }
}

impl From<Failure> for Halt {
    fn from(failure: Failure) -> Self {
        Halt::Failed(failure)
    }
}

impl Service {
    /// How the worktree `worktree` of the project known by `key`, on `branch`, with an
    /// environment or not, would arrive here, or what here stops it. Nothing changes.
    pub(crate) fn check_move(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        (branch, environment): (&str, bool),
    ) -> Result<Checked, Failure> {
        let _one = self.moves.arriving.lock();
        let tip = |repo: &Repo| repo.tip(&Ref::Local(branch.to_owned())).map_err(wire::git);
        Ok(match self.place(key, worktree, (branch, environment))? {
            Place::Refused(reason) => Checked::Refused { reason },
            Place::Parked {
                repo, parked_on, ..
            } => Checked::Parked {
                tip: if parked_on == branch {
                    None
                } else {
                    tip(&repo)?
                },
            },
            Place::First { repo: None } => Checked::First { tip: None },
            Place::First { repo: Some(repo) } => Checked::First { tip: tip(&repo)? },
        })
    }

    /// Starts receiving what `coming` says, on a thread of its own: fetching the move's commits
    /// from its source, making the worktree's checkout or bringing its parked copy forward, and
    /// writing the ignored files that came along. A repository made for it is made now. Its
    /// place is chosen under the lock new worktrees' containers are named under, so on a server
    /// neither its container's name nor its branch is taken twice. How it stands: receiving,
    /// unless what's here stops it.
    pub(crate) fn receive_move(self: &Arc<Self>, coming: &Coming) -> Result<Reception, Failure> {
        let mut arrivals = self.moves.arriving.lock();
        let _naming = self.cloud.makings.naming.lock();
        let branch = (coming.branch.as_str(), coming.environment);
        let (arriving, new) = match self.place(&coming.key, &coming.worktree, branch)? {
            Place::Refused(reason) => return Ok(Reception::Refused { reason }),
            Place::Parked {
                repo,
                folder,
                parked_on,
            } => {
                let landing = Landing::Parked { parked_on };
                (
                    arriving(coming, (repo.path(), false), landing, folder),
                    false,
                )
            }
            Place::First { repo } => {
                let (project, made, new) = match repo {
                    Some(repo) => {
                        let made = self.made_for_another(repo.path());
                        (repo.path().to_owned(), made, false)
                    }
                    None => (self.new_repository(&coming.name)?, true, true),
                };
                let folder = self.new_folder(&project, &coming.key, &coming.called)?;
                (arriving(coming, (&project, made), Landing::First, folder), new)
            }
        };
        self.keep(&arriving)?;
        let repository = if new {
            let origin = coming.origin.as_deref();
            (self.make_repository(&arriving.project, origin, &coming.key)).map(drop)
        } else {
            Ok(())
        };
        let started = repository.and_then(|()| {
            let service = Arc::clone(self);
            let taking = arriving.clone();
            std::thread::Builder::new()
                .name(format!("move-{}", coming.id))
                .spawn(move || service.receive(taking))
                .map(drop)
                .map_err(|error| {
                    Failure::new(Code::Internal, format!("Couldn't start receiving: {error}"))
                })
        });
        if let Err(failure) = started {
            self.give_up(&arriving);
            return Err(failure);
        }
        arrivals.receiving.insert(coming.id.clone(), false);
        Ok(Reception::Receiving { environment: false })
    }

    /// Follows how receiving the move `id` stands here for `follower`, and says how it stands
    /// now. While it's received, the follower is told each time the environment it needs begins
    /// or ends being made, then how receiving ended, and let go; a move no longer received is
    /// said as it ended, and its follower let go at once.
    pub(crate) fn follow_reception(&self, id: &MoveId, follower: Follower<Reception>) -> Reception {
        let arrivals = self.moves.arriving.lock();
        if let Some(environment) = arrivals.receiving.get(id).copied() {
            self.follows.follow_reception(id, follower);
            return Reception::Receiving { environment };
        }
        self.reception_ended(&arrivals, id)
    }

    /// How receiving the move `id`, no longer received here, ended: failed when this host
    /// stopped part way through it, or knows no such move.
    fn reception_ended(&self, arrivals: &Arrivals, id: &MoveId) -> Reception {
        if let Some(ended) = arrivals.ended.get(id) {
            return ended.clone();
        }
        match self.kept_arriving(id) {
            Some(arriving) if arriving.step == Arrive::Arrived => Reception::Arrived {
                folder: arriving.folder,
                system: System::THIS,
            },
            Some(_) => Reception::Failed {
                detail: "It stopped part way there.".to_owned(),
            },
            None => Reception::Failed {
                detail: "It isn't arriving there.".to_owned(),
            },
        }
    }

    /// Takes the steps of the move `arriving` here; when one halts it, undoes what it did here
    /// and keeps how it ended for its source to ask. Its followers are told how it ended.
    fn receive(&self, mut arriving: Arriving) {
        let halted = self.arrive(&mut arriving).err();
        let mut arrivals = self.moves.arriving.lock();
        if let Some(halt) = halted {
            self.give_up(&arriving);
            let ended = match halt {
                Halt::Refused(reason) => Reception::Refused { reason },
                Halt::Failed(failure) => Reception::Failed {
                    detail: failure.message,
                },
            };
            log::info!("the move {} wasn't received: {ended:?}", arriving.coming.id);
            arrivals.ended.insert(arriving.coming.id.clone(), ended);
        }
        let id = &arriving.coming.id;
        arrivals.receiving.remove(id);
        let ended = self.reception_ended(&arrivals, id);
        self.follows.end_reception(id, &ended);
    }

    /// Steps 5 to 7 of the move `arriving`, each kept before it's taken: its commits fetched,
    /// its checkout made or its parked copy brought forward, and the ignored files that came
    /// along written.
    fn arrive(&self, arriving: &mut Arriving) -> Result<(), Halt> {
        if in_containers() {
            return self.arrive_in_container(arriving);
        }
        let coming = &arriving.coming;
        let repo = Repo::open(&self.places.of(&arriving.project), &arriving.project)?;
        self.fetch(&repo, coming)?;
        let snapshot = wire::snapshot(&coming.sent);
        arriving.was = repo.tip(&Ref::Local(coming.branch.clone()))?;
        arriving.step = Arrive::Checkout;
        self.keep(arriving)?;
        if let Landing::Parked { parked_on } = &arriving.landing {
            let (copy, branch) = (&coming.worktree.0, &coming.branch);
            let brought = repo.bring_forward(&arriving.folder, copy, parked_on, branch, &snapshot);
            if let Err(error) = brought {
                arriving.step = Arrive::Fetch;
                self.keep(arriving)?;
                return Err(error.into());
            }
        } else {
            repo.arrive(&snapshot, &coming.branch, &arriving.folder)?;
            self.record_arrived(coming, &arriving.folder)?;
            if coming.carried {
                arriving.step = Arrive::Files;
                self.keep(arriving)?;
                repo.write_carried(&arriving.folder, &coming.id.0)?;
            }
        }
        arriving.step = Arrive::Arrived;
        Ok(self.keep(arriving)?)
    }

    /// Step 5: fetches the move's commits from the source, through this program's own pipe to
    /// the source's connection for the move (`pipe`).
    pub(super) fn fetch(&self, repo: &Repo, coming: &Coming) -> Result<(), GitError> {
        let words = self.pipe_words(&coming.id.fetch());
        let words: Vec<&OsStr> = words.iter().map(OsString::as_os_str).collect();
        repo.fetch_move(&coming.id.0, &self.own.program, &words)
    }

    /// Undoes what the move `arriving` did here and lets go of it; one that can't be undone now
    /// stays kept, for the source's `SettleMove` to undo.
    fn give_up(&self, arriving: &Arriving) {
        match self.undo_arriving(arriving) {
            Ok(()) => {
                let id = &arriving.coming.id;
                if let Err(error) = self.store.lock().settled_arriving(id) {
                    log::warn!("couldn't let go of the move {id}: {error}");
                }
            }
            Err(failure) => {
                log::warn!(
                    "couldn't undo the move {}: {}",
                    arriving.coming.id,
                    failure.message
                );
            }
        }
    }

    /// Where a move of the worktree `worktree` of the project known by `key`, on `branch`, with
    /// an `environment` or not, would land here: refused on a host without git, while a move of
    /// it here isn't settled or it's current here, when its parked copy changed, and when the
    /// branch, unless the parked copy's own, is open here; on a server, as `place_in_container`
    /// says.
    fn place(
        &self,
        key: &Key,
        worktree: &WorktreeId,
        (branch, environment): (&str, bool),
    ) -> Result<Place, Failure> {
        if koyo_git::version().is_none() {
            return Ok(Place::Refused(Reason::NoGit));
        }
        if self.unsettled_here(worktree) {
            return Ok(Place::Refused(Reason::Moving));
        }
        if in_containers() {
            return self.place_in_container(key, worktree, branch, environment);
        }
        let listed = self.repositories(key);
        match copy_in(self, &listed, worktree)? {
            Some(Copy {
                record:
                    Record {
                        state: State::Current,
                        ..
                    },
                ..
            }) => Ok(Place::Refused(Reason::Moving)),
            Some(Copy {
                repo,
                checkouts,
                folder,
                record:
                    Record {
                        state: State::Parked { branch: parked_on },
                        ..
                    },
            }) => {
                let holds = match repo.parked_holds(&folder, &worktree.0, &parked_on) {
                    Ok(holds) => holds,
                    Err(MoveError::Refused(_)) => false,
                    Err(MoveError::Failed(error)) => return Err(wire::git(error)),
                };
                Ok(if !holds {
                    Place::Refused(Reason::ParkedChanged)
                } else if parked_on != branch && open(&checkouts, branch) {
                    Place::Refused(Reason::BranchOpen)
                } else {
                    Place::Parked {
                        repo,
                        folder,
                        parked_on,
                    }
                })
            }
            None => {
                let first = listed.into_iter().next();
                let open = (first.as_ref()).is_some_and(|(_, checkouts)| open(checkouts, branch));
                Ok(if open {
                    Place::Refused(Reason::BranchOpen)
                } else {
                    Place::First {
                        repo: first.map(|(repo, _)| repo),
                    }
                })
            }
        }
    }

    /// Whether the repository at `project` was made for a move to here not settled yet, which
    /// a move into it shares.
    fn made_for_another(&self, project: &Path) -> bool {
        (self.store.lock().arriving().iter())
            .any(|arriving| arriving.made && arriving.project == project)
    }

    /// Whether a move of `worktree` to here isn't settled yet.
    pub(super) fn unsettled_here(&self, worktree: &WorktreeId) -> bool {
        (self.store.lock().arriving().iter()).any(|arriving| arriving.coming.worktree == *worktree)
    }

    /// Where the checkout of a worktree called `called` arriving for the first time in
    /// `project`, known by `key`, goes: in the host's worktrees folder, under the project's name,
    /// named after what it's called, as `CreateWorktree` names them, in a folder no other
    /// move to here is making its checkout in.
    fn new_folder(&self, project: &Path, key: &Key, called: &str) -> Result<PathBuf, Failure> {
        if in_containers() {
            return self.container_folder(project, key, called);
        }
        let parent = self.worktrees_parent(project, key);
        let parent = real_folder(&parent).map_err(|error| made(&parent, &error))?;
        let slug = koyo_worktree_names::slugify(called);
        let promised: Vec<PathBuf> = (self.store.lock().arriving().iter())
            .map(|arriving| arriving.folder.clone())
            .collect();
        let taken = |name: &str| {
            let candidate = parent.join(name);
            candidate.exists() || promised.contains(&candidate)
        };
        let free = koyo_git::free_folder(&slug, taken).ok_or_else(|| {
            Failure::new(Code::Internal, format!("No folder is free for {called}."))
        })?;
        Ok(parent.join(free))
    }

    /// Keeps `arriving` in the store before its step is taken.
    pub(super) fn keep(&self, arriving: &Arriving) -> Result<(), Failure> {
        (self.store.lock().keep_arriving(arriving.clone())).map_err(|error| stored(&error))
    }
}

/// The move `coming`, about to be fetched into `project`, made for it if `made`, landing as
/// `landing` in the checkout at `folder`.
fn arriving(
    coming: &Coming,
    (project, made): (&Path, bool),
    landing: Landing,
    folder: PathBuf,
) -> Arriving {
    Arriving {
        coming: coming.clone(),
        project: project.to_owned(),
        made,
        folder,
        was: None,
        landing,
        environment: None,
        step: Arrive::Fetch,
    }
}

/// Whether `branch` is checked out in one of `checkouts`.
fn open(checkouts: &[koyo_git::Worktree], branch: &str) -> bool {
    (checkouts.iter()).any(|checkout| checkout.head.branch() == Some(branch))
}

/// The copy of `worktree` among the checkouts `listed`, if one is recorded with its id, as
/// `service` reads its records.
pub(super) fn copy_in(
    service: &Service,
    listed: &[(Repo, Vec<koyo_git::Worktree>)],
    worktree: &WorktreeId,
) -> Result<Option<Copy>, Failure> {
    for (repo, checkouts) in listed {
        for checkout in checkouts {
            let place = service.places.of(&checkout.path);
            let git_dir = koyo_git::git_dir(&place, &checkout.path).map_err(wire::git)?;
            let record = (service.records.existing(&place, &git_dir))
                .map_err(|error| unkept(&checkout.path, &error))?;
            if let Some(record) = record.filter(|record| record.id == *worktree) {
                return Ok(Some(Copy {
                    repo: repo.clone(),
                    checkouts: checkouts.clone(),
                    folder: checkout.path.clone(),
                    record,
                }));
            }
        }
    }
    Ok(None)
}
