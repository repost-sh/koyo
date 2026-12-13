//! **Save** (`environment.save`, `docs/cloud.md` 4.2 step 5): the environment a worktree's checkout
//! has in `.koyo/`, made from scratch, tried, and saved on [`ENVIRONMENT_BRANCH`], on a thread of
//! its own, each step said to the environment's followers (`follow`):
//!
//! 1. `.koyo/` committed on what the checkout has checked out, in the container's repository,
//!    through an index of Koyo's own, by whom the save says, the person as git commits for them
//!    in the project's checkout on the Mac that asked, whoever the container's repository says
//!    commits, and kept under a fetch's ref there, on no branch: the person's index, working
//!    tree and `HEAD` stay as they were;
//! 2. that commit fetched into the server's repository, under the same ref, from the container's
//!    own, which `koyo container exec` serves (`worktrees::branches`);
//! 3. the project's environment for it, made from scratch when it's new, its `install` run once
//!    (`environment::ensure`), said as the step under way from the save's first moment when the
//!    server has none, steps 1 and 2 its too, or from the moment it's found gone: otherwise the
//!    container is, from the first, which is done only once it's copied and started;
//! 4. a container copied from it, where `install`, the services and `start` run, each that
//!    `.koyo/koyo.yml` names (`trial`);
//! 5. the branch brought to the commit, as long as it's still where the commit was made on, and
//!    `.koyo/`'s entries of the checkout's index made the commit's; the save noted on the
//!    container (`user.koyo.saved`, its `.koyo/`'s tree); the branch kept in the server's
//!    repository as itself (`worktrees::branches`); and the host it's saved for asked to take it
//!    (`branches.take`).
//!
//! Each step is said as it's taken, after the steps the save took, so what's said lists those, a
//! step it needn't take never among them, and the first said is the first taken: the service
//! looks the environment up before it holds the save. Nothing is committed on a branch before
//! step 5. The fetch's refs go however it went. What fails fails the step under way, said after
//! the steps taken, with why, or which part of the project's it was, the project's `install` in
//! the environment's making as in the container's, and the last of what it printed; that's
//! kept, in memory alone, for as long as `.koyo/` is what it failed for. One save of a worktree
//! runs at a time, and none while its container is made.

mod steps;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_git::{EnvironmentCommit, Kept, Repo};
use koyo_incus::{Client, Config};
use koyo_place::Place;
use koyo_workspace_control::{
    Code, Count, ENVIRONMENT_BRANCH, Environment, Failure, FetchId, Key, Pace, Save, SaveFailure,
    SaveStep, Signature, WorktreeId,
};
use parking_lot::Mutex;

use super::written::{self, Reading};
use super::yml::KoyoYml;
use self::steps::{pace_of, plan, timed};
use super::{Base, Server, ensure, trial};
use crate::cloud::exec::container;
use crate::cloud::prepare::{ENVIRONMENTS, WORKTREES};
use crate::cloud::worktrees::InContainer;
use crate::cloud::worktrees::start::{self, ScriptFailed};
use crate::service::{Service, not_listed};
use crate::store::minted;
use crate::wire;

/// The key a worktree's container keeps the tree of the `.koyo/` saved from it last under.
pub const SAVED: &str = "user.koyo.saved";
/// The message of a save's commit.
const MESSAGE: &str = "Add Koyo environment";

/// What has the host a save is for take the branch it's saved on, of the project known by the
/// key it's given: [`Service::taker`] asks it through the gateway.
pub type Taker = Box<dyn FnOnce(&Key, &str) -> Result<(), String> + Send>;

/// The saves under way, and those that failed, by the worktree saved.
#[derive(Default)]
pub struct Saves {
    held: Mutex<HashMap<WorktreeId, Held>>,
}

/// A save as it's held.
#[derive(Clone, Debug)]
enum Held {
    Saving(Progress),
    /// The save of the `.koyo/` whose tree is `tree` failed at `step`, after the steps `done`, as
    /// `failure` says.
    Failed {
        tree: String,
        done: Vec<SaveStep>,
        step: SaveStep,
        failure: SaveFailure,
    },
}

/// How far a save under way is: the steps it took, in order, and the one it's at, going as
/// `pace` says.
#[derive(Clone, Debug)]
struct Progress {
    done: Vec<SaveStep>,
    step: SaveStep,
    pace: Pace,
}

/// A worktree's environment as it's read: what's written as far as it's read, and its save.
pub(crate) struct EnvironmentReading {
    reading: Reading,
    save: Save,
}

impl EnvironmentReading {
    /// All that's known of it now.
    pub(crate) fn now(&self) -> Environment {
        Environment {
            written: self.reading.now().clone(),
            save: self.save.clone(),
        }
    }

    /// Reads on: whether more is known.
    pub(crate) fn more(&mut self) -> bool {
        self.reading.more()
    }
}

/// A save under way: of the worktree `worktree` of `project`, known by `key`, whose container is
/// `name`, of the `.koyo/` whose tree was `tree` as it was asked for, its commit by `by`; the
/// steps after the container's it takes, `plan`, as its `.koyo/koyo.yml` names them; and how far
/// it is.
struct Saving {
    project: PathBuf,
    key: Key,
    worktree: WorktreeId,
    name: String,
    tree: String,
    by: koyo_git::Signature,
    plan: Vec<SaveStep>,
    progress: RefCell<Progress>,
}

impl Service {
    /// **Save** of the environment the worktree `worktree` of `project` has written in `.koyo/`,
    /// its commit by `by`, begun on a thread of its own, at the environment's making when the
    /// server has none for that `.koyo/` yet, `taker` having the host it's for take its branch
    /// at the end. Refused while its container is made or a save of it runs, and while nothing
    /// is written.
    pub(crate) fn save(
        self: &Arc<Self>,
        project: &Path,
        worktree: &WorktreeId,
        by: Signature,
        taker: Taker,
    ) -> Result<(), Failure> {
        self.listed(project)?;
        self.ready_for_containers()?;
        let name = match self.in_container(project, worktree)? {
            Some(InContainer::Made(name)) => name,
            Some(InContainer::Making(_)) => {
                return Err(Failure::new(Code::Refused, "Its container is being made."));
            }
            None => return Err(self.no_container(worktree)),
        };
        let key = self.store.lock().key(project).cloned();
        let key = key.ok_or_else(|| not_listed(project))?;
        let reading = self.written(&name).map_err(|error| Failure::new(Code::Internal, error))?;
        let tree = reading.now().tree.clone().ok_or_else(|| {
            Failure::new(Code::Refused, "Nothing is written in .koyo/koyo.yml yet.")
        })?;
        drop(reading);
        let yml = (self.yml_of(&name)).map_err(|error| Failure::new(Code::Internal, error))?;
        let plan = plan(&yml);
        let step = self.first_step((project, &key), &tree)?;
        let pace = pace_of(&self.store.lock(), (project, &plan), step, Pace::now());
        let progress = Progress {
            done: Vec::new(),
            step,
            pace,
        };
        {
            let mut held = self.cloud.saves.held.lock();
            if matches!(held.get(worktree), Some(Held::Saving(_))) {
                return Err(Failure::new(Code::Refused, "Its environment is being saved."));
            }
            held.insert(worktree.clone(), Held::Saving(progress.clone()));
        }
        let saving = Saving {
            project: project.to_owned(),
            key,
            worktree: worktree.clone(),
            name,
            tree,
            by: wire::signature(by),
            plan,
            progress: RefCell::new(progress),
        };
        let service = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("workspace-save".into())
            .spawn(move || service.run_save(&saving, taker));
        if let Err(error) = started {
            self.cloud.saves.held.lock().remove(worktree);
            return Err(Failure::new(Code::Internal, format!("Couldn't save it: {error}")));
        }
        self.environment_changed(worktree);
        Ok(())
    }

    /// The environment the container `name`, of the worktree `worktree`, has, as it's read:
    /// what's written in its checkout's `.koyo/`, nothing yet while it's made, and its save.
    pub(crate) fn environment_of(
        &self,
        worktree: &WorktreeId,
        name: &str,
    ) -> Result<EnvironmentReading, String> {
        let making = self.store.lock().makings().iter().any(|making| making.worktree == *worktree);
        let reading = if making { Reading::nothing() } else { self.written(name)? };
        let held = self.cloud.saves.held.lock().get(worktree).cloned();
        let save = match (held, &reading.now().tree) {
            (Some(Held::Saving(Progress { done, step, pace })), _) => {
                Save::Saving { done, step, pace }
            }
            (
                Some(Held::Failed {
                    tree,
                    done,
                    step,
                    failure,
                }),
                Some(now),
            ) if *now == tree => Save::Failed {
                done,
                step,
                failure,
            },
            (_, Some(now)) if saved(&self.cloud.client(WORKTREES), name)?.as_ref() == Some(now) => {
                Save::Saved
            }
            (_, _) => Save::Unsaved,
        };
        Ok(EnvironmentReading { reading, save })
    }

    /// The save of the worktree `worktree` while it's under way.
    pub(crate) fn saving_now(&self, worktree: &WorktreeId) -> Option<Save> {
        match self.cloud.saves.held.lock().get(worktree)? {
            Held::Saving(Progress { done, step, pace }) => Some(Save::Saving {
                done: done.clone(),
                step: *step,
                pace: *pace,
            }),
            Held::Failed { .. } => None,
        }
    }

    /// What the `.koyo/koyo.yml` of the checkout of the container `name` says.
    fn yml_of(&self, name: &str) -> Result<KoyoYml, String> {
        let layout = &self.cloud.layout;
        let container = container(&self.cloud.client(WORKTREES), layout, name)?;
        start::written(&container, &self.checkout_of(name))
    }

    /// What the checkout of the container `name` has written in `.koyo/`, as it's read there.
    fn written(&self, name: &str) -> Result<Reading, String> {
        let layout = &self.cloud.layout;
        let container = container(&self.cloud.client(WORKTREES), layout, name)?;
        written::read(&container, &self.own, layout, &self.checkout_of(name))
    }

    /// Carries `saving` out, then holds how it ended and tells the environment's followers.
    fn run_save(&self, saving: &Saving, taker: Taker) {
        let ended = self.save_steps(saving, taker);
        let mut held = self.cloud.saves.held.lock();
        match ended {
            Ok(()) => {
                log::info!("saved the environment of {}", saving.name);
                let since = saving.progress.borrow().pace.since;
                self.timed(saving, SaveStep::Branch, since);
                held.remove(&saving.worktree);
            }
            Err(failed) => {
                let Progress { done, step, .. } = saving.progress.borrow().clone();
                log::warn!("saving {} failed at {step:?}: {failed:?}", saving.name);
                let tree = saving.tree.clone();
                let failed = Held::Failed {
                    tree,
                    done,
                    step,
                    failure: failure(failed),
                };
                held.insert(saving.worktree.clone(), failed);
            }
        }
        drop(held);
        self.environment_changed(&saving.worktree);
    }

    /// Says `saving` took the step it was at, its time noted, and is at `step` now.
    fn took(&self, saving: &Saving, step: SaveStep) {
        let (took, since) = {
            let progress = saving.progress.borrow();
            (progress.step, progress.pace.since)
        };
        self.timed(saving, took, since);
        let pace = saving.pace(&self.store.lock(), step, Pace::now());
        let mut progress = saving.progress.borrow_mut();
        progress.done.push(took);
        progress.step = step;
        progress.pace = pace;
        drop(progress);
        self.saving(saving);
    }

    /// Notes that `step` of `saving`, begun at `since`, took until now.
    fn timed(&self, saving: &Saving, step: SaveStep, since: u64) {
        let took = Pace::now().saturating_sub(since);
        if let Err(error) = self.store.lock().took(&saving.project, timed(step), took) {
            log::warn!("couldn't note how long saving {} took: {error}", saving.name);
        }
    }

    /// Says `saving` is at the project's environment, found missing, in place of the container,
    /// unless it began there: the container's made only once the environment is.
    fn making_environment(&self, saving: &Saving) {
        if saving.progress.borrow().step == SaveStep::Environment {
            return;
        }
        let pace = saving.pace(&self.store.lock(), SaveStep::Environment, Pace::now());
        let mut progress = saving.progress.borrow_mut();
        progress.step = SaveStep::Environment;
        progress.pace = pace;
        drop(progress);
        self.saving(saving);
    }

    /// Says what the tool at work in `saving`'s step counts now.
    fn saving_counted(&self, saving: &Saving, count: Option<Count>) {
        saving.progress.borrow_mut().pace.count = count;
        let progress = saving.progress.borrow().clone();
        (self.cloud.saves.held.lock()).insert(saving.worktree.clone(), Held::Saving(progress));
        self.follows.environments.saving(&saving.worktree);
    }

    /// Says how far `saving` is.
    fn saving(&self, saving: &Saving) {
        let progress = saving.progress.borrow().clone();
        (self.cloud.saves.held.lock()).insert(saving.worktree.clone(), Held::Saving(progress));
        self.environment_changed(&saving.worktree);
    }

    /// The steps of `saving`, the fetch's refs let go of after them: how the step under way
    /// failed, which is the one that did.
    fn save_steps(&self, saving: &Saving, taker: Taker) -> Result<(), ScriptFailed> {
        let layout = &self.cloud.layout;
        let container = container(&self.cloud.client(WORKTREES), layout, &saving.name)?;
        let own = Repo::open(&Place::Container(container), Path::new(&layout.repository()))
            .map_err(|error| error.message)?;
        let server = self.open(&saving.project).map_err(|failure| failure.message)?;
        let fetch = FetchId(minted());
        let checkout = self.checkout_of(&saving.name);
        let committed = own.commit_environment(Path::new(&checkout), MESSAGE, &fetch.0, &saving.by);
        let committed = committed.map_err(|error| error.message)?;
        let saved = (self.try_environment(saving, &server, &fetch, &committed))
            .and_then(|tree| self.save_branch(saving, &own, &committed, &tree, taker));
        for repository in [&own, &server] {
            if let Err(error) = repository.forget_base(&fetch.0) {
                log::warn!("couldn't let go of a saved environment's commit: {}", error.message);
            }
        }
        saved
    }

    /// Steps 2 to 4 of `saving`: the commit `committed`, kept under the ref of the fetch `fetch`
    /// in the container's repository, fetched into the server's, `server`; the environment of it
    /// made or found; and tried. The tree of its `.koyo/`.
    fn try_environment(
        &self,
        saving: &Saving,
        server: &Repo,
        fetch: &FetchId,
        committed: &EnvironmentCommit,
    ) -> Result<String, ScriptFailed> {
        let (_given, words) = self.served_from(&saving.name)?;
        let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
        (server.take_base_through((&self.own.program, &words), &fetch.0))
            .map_err(|error| error.message)?;
        let tree = (server.environment_at(&committed.commit))
            .map_err(|error| error.message)?
            .ok_or_else(|| format!("{} has no .koyo/koyo.yml.", committed.commit))?
            .tree;
        let environments = Server {
            client: self.cloud.client(ENVIRONMENTS),
            layout: &self.cloud.layout,
            data: &self.host.data_dir,
        };
        let base = Base {
            repository: server,
            kept: Kept::Base(&fetch.0),
            tip: &committed.commit,
        };
        let project = wire::name(&saving.project, &saving.key);
        let heard = |count| self.saving_counted(saving, count);
        let mut missing = || self.making_environment(saving);
        let environment =
            ensure(&self.cloud.environments, &environments, &base, &project, &mut missing)?;
        if saving.progress.borrow().step == SaveStep::Environment {
            self.took(saving, SaveStep::Container);
        }
        let step = |step| self.took(saving, step);
        trial::trial(&environments, server.path(), &environment, &step, &heard)?;
        Ok(tree)
    }

    /// Step 5 of `saving`: `committed`, whose `.koyo/` is the tree `tree`, saved on its branch in
    /// the container's repository, `own`, and noted on the container; the branch kept in the
    /// server's; and `taker` asked to take it.
    fn save_branch(
        &self,
        saving: &Saving,
        own: &Repo,
        committed: &EnvironmentCommit,
        tree: &str,
        taker: Taker,
    ) -> Result<(), ScriptFailed> {
        self.took(saving, SaveStep::Branch);
        let checkout = self.checkout_of(&saving.name);
        (own.save_environment(Path::new(&checkout), ENVIRONMENT_BRANCH, committed))
            .map_err(|error| error.message)?;
        note_saved(&self.cloud.client(WORKTREES), &saving.name, tree)?;
        self.keep_branches(&saving.project, &saving.worktree, &saving.name, false)?;
        Ok(taker(&saving.key, ENVIRONMENT_BRANCH)?)
    }
}

/// How `failed` reads in the panel: the part of the project's that failed and what it printed;
/// or why Koyo's own work failed, in the line it ended on, where a program says what stopped it
/// after any advice it gave, the whole of it in the log.
fn failure(failed: ScriptFailed) -> SaveFailure {
    match failed {
        ScriptFailed::Koyo(why) => {
            let ended = why.lines().map(str::trim).rfind(|line| !line.is_empty());
            SaveFailure::Koyo {
                why: ended.unwrap_or_default().to_owned(),
            }
        }
        ScriptFailed::Project {
            part,
            detail,
            output,
        } => SaveFailure::Project {
            part,
            detail,
            output,
        },
    }
}

/// The tree of the `.koyo/` saved last from the container `name` of `client`'s project, as it
/// notes it; none when none was.
fn saved(client: &Client, name: &str) -> Result<Option<String>, String> {
    let (instance, _) = client.instance(name).map_err(|error| error.to_string())?;
    Ok(instance.config.get(SAVED).cloned())
}

/// Notes on the container `name` of `client`'s project that the `.koyo/` whose tree is `tree` is
/// saved.
fn note_saved(client: &Client, name: &str, tree: &str) -> Result<(), String> {
    let (_, etag) = client.instance(name).map_err(|error| error.to_string())?;
    let config = Config::from([(SAVED.to_owned(), tree.to_owned())]);
    (client.update_instance_config(name, &etag, &config)).map_err(|error| error.to_string())
}
