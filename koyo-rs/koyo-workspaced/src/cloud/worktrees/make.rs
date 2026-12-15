//! A worktree's container's making, step by step (`docs/cloud.md` 3.5), on a thread of its own,
//! each step kept in the store before it's taken and said to the project's followers:
//!
//! 1. the project's environment for the base's `.koyo/`, found or made (`environment::ensure`),
//!    its making a step of its own, which the row says, from the making's first moment when the
//!    server has none, or from the moment it's found gone;
//! 2. the container copied from it, named as its checkout's folder, kept running by the server's
//!    boot, with its project and worktree in its configuration and its devices (`devices`), a
//!    copy a step that failed left removed first;
//! 3. the container started;
//! 4. the checkout made in it (`checkout`);
//! 5. the ignored files that came along written into it;
//! 6. Koyo's files in its home and git's identity (`setup`);
//! 7. the project's environment made from the checkout's `.koyo/` (`start`);
//! 8. `install` run;
//! 9. its services brought up;
//! 10. `start` run.
//!
//! Of the last three, it takes those the `.koyo/koyo.yml` of the commit it's made from names
//! ([`plan`]), read in the server's repository as the making's asked for and each time it's
//! tried again, so its row says, its times note and what's left of it reckons those alone; once
//! its last step is taken, the processes the file names run and its start is noted on its
//! container.
//!
//! Each step that's done when it's taken again, after **Try Again**, is found done or done again
//! harmlessly. A step that fails is kept with what failed, Koyo's own work or a part of the
//! project's, as the environment's making fails by the project's `install`, and the thread ends.
//! Once the container runs, the making goes from the store, a keeper keeps the container running
//! (`keeper`), and the environments no worktree was made from in 30 days are pruned.
//!
//! A move into Cloud (`docs/cloud.md` 3.6) finds or makes its environment, copies its container
//! and starts it the same way, the container kept from the server's boot until the move turns
//! over, and `install` due at its keeper's first start.

use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use koyo_git::{Environment, Kept, Repo};
use koyo_incus::{Config, NewInstance, Source};
use koyo_place::Container;
use koyo_workspace_control::{Code, ContainerFailure, Failure, Key, WorktreeId};

use super::checkout::{own_repository, remove_own};
use crate::cloud::exec;
use super::devices::{self, Shared};
use super::setup;
use super::start::{self, Script, ScriptFailed};
use super::{AUTOSTART, CALLED, DUE, INSTALL, PROJECT_KEY, WORKTREE_ID, key_value};
use crate::cloud::base::SNAPSHOT;
use crate::cloud::environment::{self, Base, prune, snapshot, yml};
use crate::cloud::exec::container;
use crate::cloud::objects::PROFILE;
use crate::cloud::prepare::{ENVIRONMENTS, WORKTREES};
use crate::cloud::run;
use crate::service::Service;
use crate::store::{Making, Stage};
use crate::wire;

/// A worktree's container to copy from its environment: its name, the environment, and the
/// worktree `worktree` of the project at `project`, known by `key`, it's of, and what that's
/// called.
pub(crate) struct Copied<'a> {
    pub name: &'a str,
    pub called: &'a str,
    pub environment: &'a str,
    pub project: &'a Path,
    pub key: &'a Key,
    pub worktree: &'a WorktreeId,
    /// Whether the server's boot starts it: a made worktree's does, an arriving one's not until
    /// the move turns over.
    pub autostart: bool,
    /// Whether `install` is due at its keeper's first start: an arriving worktree's, which no
    /// making installed.
    pub install: bool,
}

/// The steps a making of a commit whose environment is `environment` takes after its
/// container's, in order, as its `.koyo/koyo.yml` names them (`Script::planned`): none for a
/// commit with none. Why the file doesn't read, when it doesn't.
pub(super) fn plan(environment: Option<&Environment>) -> Result<Vec<Stage>, Failure> {
    let yml = match environment {
        Some(environment) => yml::parse(&environment.yml).map_err(|why| {
            Failure::new(Code::Refused, format!("Its .koyo/koyo.yml doesn't read: {why}"))
        })?,
        None => yml::KoyoYml::default(),
    };
    let staged = |script| match script {
        Script::Install => Stage::Install,
        Script::Services => Stage::Services,
        Script::Start => Stage::Start,
    };
    Ok(Script::planned(&yml).into_iter().map(staged).collect())
}

/// Carries out the making of `worktree` from its step, its steps after its container's `plan`,
/// until it's done or a step fails. The project's followers hear how it ended once it's no longer
/// carried out, so a step that failed can be taken again, or its making removed, as soon as it's
/// said; and the followers of its environment, which is read from its checkout once its container
/// runs.
pub fn run(service: &Arc<Service>, worktree: &WorktreeId, plan: &[Stage]) {
    let mut project = None;
    loop {
        let making = (service.store.lock().makings().iter())
            .find(|making| making.worktree == *worktree)
            .cloned();
        let Some(mut making) = making else {
            break;
        };
        project = Some(making.project.clone());
        log::info!("making {}: {:?}", making.name, making.stage);
        let taken = service.take(&mut making, plan);
        let next = making.stage.next(plan);
        if taken.is_ok() && next.is_none_or(|next| next.said() != making.stage.said()) {
            service.making_took(&making);
        }
        let going = match (taken, next) {
            (Ok(()), Some(next)) => service
                .keep_making(Making {
                    stage: next,
                    ..making
                })
                .map(|()| true),
            (Ok(()), None) => {
                service.cloud.makings.paces.forget(worktree);
                service.finish(&making);
                Ok(false)
            }
            (Err(failed), _) => {
                let failure = ContainerFailure::from(failed);
                log::warn!("making {} failed at {:?}: {failure:?}", making.name, making.stage);
                service.cloud.makings.paces.forget(worktree);
                let failed = Making {
                    failed: Some(failure),
                    ..making
                };
                service.store.lock().keep_making(failed).map(|()| false)
            }
        };
        match going {
            Ok(true) => {}
            Ok(false) => break,
            Err(error) => {
                log::error!("couldn't keep the making of {worktree}: {error}");
                break;
            }
        }
    }
    service.cloud.makings.running.lock().remove(worktree);
    if let Some(project) = project {
        service.follows.changed(&project);
    }
    service.environment_changed(worktree);
}

impl Service {
    /// Keeps `making` and tells the project's followers.
    fn keep_making(&self, making: Making) -> std::io::Result<()> {
        let project = making.project.clone();
        self.store.lock().keep_making(making)?;
        self.follows.changed(&project);
        Ok(())
    }

    /// Lets go of `making`, whose container runs, and its own repository; keeps the container
    /// running; prunes the environments.
    fn finish(self: &Arc<Self>, making: &Making) {
        if let Err(error) = self.store.lock().made(&making.worktree) {
            log::error!("couldn't let go of the making of {}: {error}", making.worktree);
        }
        let own = own_repository(self.store.lock().dir(), &making.worktree);
        if let Err(error) = remove_own(&own) {
            log::warn!("couldn't remove {}: {error}", own.display());
        }
        log::info!("made {}", making.name);
        self.keep_container(&making.name, &making.project, &making.worktree);
        let environments = self.cloud.client(ENVIRONMENTS);
        prune::prune(&environments, &self.cloud.environments, SystemTime::now());
    }

    /// Takes `making`'s step, its steps after its container's `plan`, and ends it when that step
    /// is its last ([`Service::made_ready`]).
    fn take(&self, making: &mut Making, plan: &[Stage]) -> Result<(), ScriptFailed> {
        let checkout = self.checkout_of(&making.name);
        self.take_step(making, &checkout)?;
        if making.stage.next(plan).is_none() {
            self.made_ready(making, &checkout)?;
        }
        Ok(())
    }

    /// Takes `making`'s step alone, in its checkout at `checkout`: what failed, Koyo's own work
    /// or the part of the project's the step ran.
    fn take_step(&self, making: &mut Making, checkout: &str) -> Result<(), ScriptFailed> {
        match making.stage {
            Stage::Environment | Stage::Snapshot => {
                making.environment = Some(self.environment(making)?);
            }
            Stage::Copy => self.copy(making)?,
            Stage::Boot => self.boot(&making.name)?,
            Stage::Checkout => self.check_out(making, &self.container(making)?, checkout)?,
            Stage::Carried => self.write_carried(making, &self.container(making)?, checkout)?,
            Stage::Files => self.koyo_files(making, &self.container(making)?)?,
            Stage::Develop => start::develop(&self.container(making)?, checkout)?,
            Stage::Install => self.script(making, checkout, Script::Install)?,
            Stage::Services => self.script(making, checkout, Script::Services)?,
            Stage::Start => self.script(making, checkout, Script::Start)?,
        }
        Ok(())
    }

    /// Takes `script` in `making`'s container, in its checkout at `checkout`, what the tool at
    /// work counts of it said as its step's: which part failed.
    fn script(&self, making: &Making, checkout: &str, script: Script) -> Result<(), ScriptFailed> {
        let step = making.stage.said();
        let heard = |count| self.making_counted(making, step, count);
        start::run(&self.container(making)?, checkout, script, &heard).map(drop)
    }

    /// Ends `making`, its last step taken, in its checkout at `checkout`: the processes its
    /// `.koyo/koyo.yml` names run, and its start noted on its container.
    fn made_ready(&self, making: &Making, checkout: &str) -> Result<(), String> {
        let yml = start::written(&self.container(making)?, checkout)?;
        self.run_processes(&making.name, &yml)?;
        start::started(&self.cloud.client(WORKTREES), &making.name)
    }

    /// The step the making of a worktree of the project at `project`, known by `key`, from the
    /// commit `tip` of the project's repository `repo` here, begins at: the environment's making
    /// when the server has none for its `.koyo/`, so its row says that from the first, or its
    /// finding, which the row says as the container's making.
    pub(super) fn first_stage(
        &self,
        repo: &Repo,
        (project, key): (&Path, &Key),
        tip: &str,
    ) -> Result<Stage, Failure> {
        let name = environment::of(repo, tip, &wire::name(project, key)).map_err(wire::git)?;
        let made = self.has_environment(&name)?;
        Ok(if made { Stage::Environment } else { Stage::Snapshot })
    }

    /// Whether the server has the environment `name` now, which a making and a save each look
    /// up before their first step is said, so that's the one they take.
    pub(crate) fn has_environment(&self, name: &str) -> Result<bool, Failure> {
        snapshot::exists(&self.cloud.client(ENVIRONMENTS), name).map_err(|error| {
            Failure::new(Code::Internal, format!("Couldn't look for the environment {name}: {error}"))
        })
    }

    /// The environment `making`'s container is copied from, found or made: kept at the
    /// snapshot's step once it's found missing, so the row says the environment's making only
    /// then, unless it began there.
    fn environment(&self, making: &mut Making) -> Result<String, ScriptFailed> {
        let asked = making.clone();
        let repository = self.open(&asked.project).map_err(|failure| failure.message)?;
        let kept = Kept::Base(&asked.fetch.0);
        let project = (asked.project.as_path(), &asked.key);
        let mut missing = || {
            if making.stage == Stage::Snapshot {
                return;
            }
            making.stage = Stage::Snapshot;
            log::info!("making {}: {:?}", making.name, making.stage);
            if let Err(error) = self.keep_making(making.clone()) {
                log::error!("couldn't keep the making of {}: {error}", making.worktree);
            }
        };
        self.ensure_environment(&repository, project, kept, &asked.tip, &mut missing)
    }

    /// The environment of the commit `tip`, kept as `kept` says in `repository`, the server's
    /// repository of the project at `project` known by its key: found, or made, `missing` told
    /// as it's found missing.
    pub(crate) fn ensure_environment(
        &self,
        repository: &Repo,
        (project, key): (&Path, &Key),
        kept: Kept<'_>,
        tip: &str,
        missing: &mut dyn FnMut(),
    ) -> Result<String, ScriptFailed> {
        let server = environment::Server {
            client: self.cloud.client(ENVIRONMENTS),
            layout: &self.cloud.layout,
            data: &self.host.data_dir,
        };
        let base = Base {
            repository,
            kept,
            tip,
        };
        let project = wire::name(project, key);
        environment::ensure(&self.cloud.environments, &server, &base, &project, missing)
    }

    /// Copies `making`'s container from its environment.
    fn copy(&self, making: &Making) -> Result<(), String> {
        let environment = (making.environment.as_deref())
            .ok_or_else(|| format!("{} has no environment to copy.", making.name))?;
        let called = self.new_worktree(&making.called, &making.start).slug();
        self.copy_container(&Copied {
            name: &making.name,
            called: &called,
            environment,
            project: &making.project,
            key: &making.key,
            worktree: &making.worktree,
            autostart: true,
            install: false,
        })
    }

    /// Copies the container `copied` describes from its environment, a copy a step that failed
    /// left removed first: its project, its worktree and what that's called in its
    /// configuration, whether the server's boot starts it, `install` due when it is, and its
    /// devices; then has the gateway open its door.
    pub(crate) fn copy_container(&self, copied: &Copied<'_>) -> Result<(), String> {
        let client = self.cloud.client(WORKTREES);
        let incus = |error: koyo_incus::IncusError| error.to_string();
        run::remove(&client, copied.name).map_err(incus)?;
        let mut config = Config::from([
            (AUTOSTART.to_owned(), copied.autostart.to_string()),
            (PROJECT_KEY.to_owned(), key_value(copied.key)),
            (WORKTREE_ID.to_owned(), copied.worktree.0.clone()),
            (CALLED.to_owned(), copied.called.to_owned()),
        ]);
        if copied.install {
            config.insert(INSTALL.to_owned(), DUE.to_owned());
        }
        let install = (self.own.install())
            .ok_or_else(|| format!("{} is in no install folder.", self.own.program.display()))?;
        let shared = Shared {
            install: install.to_owned(),
            data: self.host.data_dir.clone(),
            gateway: self.gateway.clone(),
            home: self.cloud.layout.home.clone(),
        };
        let editor = self.editors.folder(copied.worktree);
        let devices = devices::worktree(&shared, copied.project, (copied.name, &editor))
            .map_err(|error| format!("Couldn't make the harnesses' folders: {error}"))?;
        let new = NewInstance {
            name: copied.name,
            source: Source::Snapshot {
                project: ENVIRONMENTS,
                instance: copied.environment,
                snapshot: SNAPSHOT,
            },
            profiles: &[PROFILE],
            config: &config,
            devices: &devices,
        };
        client.create_instance(&new).map_err(incus)?;
        self.open_door(copied.name)
    }

    /// Starts the container `name` for Koyo's execs, or, when it runs, waits until it's up.
    pub(crate) fn boot(&self, name: &str) -> Result<(), String> {
        let client = self.cloud.client(WORKTREES);
        let (instance, _) = client.instance(name).map_err(|error| error.to_string())?;
        if instance.runs() {
            return run::until_up(&client, name).map_err(|down| down.to_string());
        }
        self.start_container(name)
    }

    /// Starts the worktree's container `name`, which is stopped, for Koyo's execs: the folders its
    /// door and its Editor's link listen in made first, as their proxies can't listen without
    /// them, whatever the environment it was copied from held. Every start of a worktree's
    /// container is this one.
    pub(crate) fn start_container(&self, name: &str) -> Result<(), String> {
        let client = self.cloud.client(WORKTREES);
        devices::make_door_folder(&client, name, &self.host.data_dir)
            .map_err(|error| error.to_string())?;
        let (instance, _) = client.instance(name).map_err(|error| error.to_string())?;
        if let Some(worktree) = instance.config.get(WORKTREE_ID) {
            let editor = self.editors.folder(&WorktreeId(worktree.clone()));
            devices::make_editor_folders(&client, (name, &self.cloud.layout.home), &editor)?;
        }
        exec::boot(&client, &self.cloud.layout, name).map(drop)
    }

    /// Writes Koyo's files in `container`, and has its repository commit as `making`'s identity.
    fn koyo_files(&self, making: &Making, container: &Container) -> Result<(), String> {
        self.home_files(container)?;
        match &making.identity {
            Some(identity) => {
                setup::identity(container, &self.cloud.layout.repository(), identity)
            }
            None => Ok(()),
        }
    }

    /// `making`'s container.
    fn container(&self, making: &Making) -> Result<Container, String> {
        self.worktree_container(&making.name)
    }

    /// The container `name` of a worktree.
    pub(crate) fn worktree_container(&self, name: &str) -> Result<Container, String> {
        container(&self.cloud.client(WORKTREES), &self.cloud.layout, name)
    }

    /// Has the server's boot start the container `name`, as a current worktree's, or not.
    pub(crate) fn set_autostart(&self, name: &str, autostart: bool) -> Result<(), String> {
        let client = self.cloud.client(WORKTREES);
        let (_, etag) = client.instance(name).map_err(|error| error.to_string())?;
        let config = Config::from([(AUTOSTART.to_owned(), autostart.to_string())]);
        (client.update_instance_config(name, &etag, &config)).map_err(|error| error.to_string())
    }

    /// Removes the container `name` of a worktree, stopping it first, unless there's none, its
    /// door closed first.
    pub(crate) fn remove_container(&self, name: &str) -> Result<(), String> {
        self.close_door(name)?;
        run::remove(&self.cloud.client(WORKTREES), name).map_err(|error| error.to_string())
    }
}
