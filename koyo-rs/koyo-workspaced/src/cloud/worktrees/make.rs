//! A worktree's container's making, step by step (`docs/cloud.md` 3.5), on a thread of its own,
//! each step kept in the store before it's taken and said to the project's followers:
//!
//! 1. the project's environment for the base's `.koyo/`, found or made (`environment::ensure`);
//! 2. the container copied from it, named as its checkout's folder, kept running by the server's
//!    boot, with its project and worktree in its configuration and its devices (`devices`), a
//!    copy a step that failed left removed first;
//! 3. the container started;
//! 4. the checkout made in it (`checkout`);
//! 5. the ignored files that came along written into it;
//! 6. Koyo's files in its home and git's identity (`setup`);
//! 7. the project's environment made from the checkout's `.koyo/` (`start`);
//! 8. `install` run;
//! 9. `start` run, and noted on the container.
//!
//! Each step that's done when it's taken again, after **Try Again**, is found done or done again
//! harmlessly. A step that fails is kept with why, and the thread ends. Once the container runs,
//! the making goes from the store, and the environments no worktree was made from in 30 days are
//! pruned.

use std::time::SystemTime;

use koyo_incus::{Config, NewInstance, Source, StateChange};
use koyo_place::Container;
use koyo_workspace_control::WorktreeId;

use super::checkout::{own_repository, remove_own};
use super::devices::{self, Shared};
use super::setup;
use super::start::{self, Script};
use super::{PROJECT_KEY, WORKTREE_ID, key_value};
use crate::cloud::base::SNAPSHOT;
use crate::cloud::environment::{self, Base, prune};
use crate::cloud::exec::container;
use crate::cloud::objects::PROFILE;
use crate::cloud::prepare::{ENVIRONMENTS, WORKTREES};
use crate::cloud::run;
use crate::service::Service;
use crate::store::{Making, Stage};
use crate::wire;

/// Carries out the making of `worktree` from its step, until it's done or a step fails.
pub fn run(service: &Service, worktree: &WorktreeId) {
    loop {
        let making = (service.store.lock().makings().iter())
            .find(|making| making.worktree == *worktree)
            .cloned();
        let Some(mut making) = making else {
            break;
        };
        log::info!("making {}: {:?}", making.name, making.stage);
        let taken = service.take(&mut making);
        let next = (Stage::ALL.iter()).find(|stage| **stage > making.stage).copied();
        let going = match (taken, next) {
            (Ok(()), Some(next)) => service
                .keep_making(Making {
                    stage: next,
                    ..making
                })
                .map(|()| true),
            (Ok(()), None) => {
                service.finish(&making);
                Ok(false)
            }
            (Err(detail), _) => {
                log::warn!("making {} failed at {:?}: {detail}", making.name, making.stage);
                service
                    .keep_making(Making {
                        failed: Some(detail),
                        ..making
                    })
                    .map(|()| false)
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
}

impl Service {
    /// Keeps `making` and tells the project's followers.
    fn keep_making(&self, making: Making) -> std::io::Result<()> {
        let project = making.project.clone();
        self.store.lock().keep_making(making)?;
        self.follows.changed(&project);
        Ok(())
    }

    /// Lets go of `making`, whose container runs, and its own repository; prunes the
    /// environments; tells the project's followers.
    fn finish(&self, making: &Making) {
        if let Err(error) = self.store.lock().made(&making.worktree) {
            log::error!("couldn't let go of the making of {}: {error}", making.worktree);
        }
        let own = own_repository(self.store.lock().dir(), &making.worktree);
        if let Err(error) = remove_own(&own) {
            log::warn!("couldn't remove {}: {error}", own.display());
        }
        log::info!("made {}", making.name);
        let environments = self.cloud.client(ENVIRONMENTS);
        prune::prune(&environments, &self.cloud.environments, SystemTime::now());
        self.follows.changed(&making.project);
    }

    /// Takes `making`'s step.
    fn take(&self, making: &mut Making) -> Result<(), String> {
        let checkout = format!("{}/{}", self.cloud.layout.work, making.name);
        match making.stage {
            Stage::Environment => {
                making.environment = Some(self.environment(making)?);
                Ok(())
            }
            Stage::Copy => self.copy(making),
            Stage::Boot => self.boot(&making.name),
            Stage::Checkout => self.check_out(making, &self.container(making)?, &checkout),
            Stage::Carried => self.write_carried(making, &self.container(making)?, &checkout),
            Stage::Files => self.koyo_files(making, &self.container(making)?),
            Stage::Develop => start::develop(&self.container(making)?, &checkout),
            Stage::Install => start::run(&self.container(making)?, &checkout, Script::Install),
            Stage::Start => {
                start::run(&self.container(making)?, &checkout, Script::Start)?;
                start::started(&self.cloud.client(WORKTREES), &making.name)
            }
        }
    }

    /// The environment `making`'s container is copied from, found or made.
    fn environment(&self, making: &Making) -> Result<String, String> {
        let repository = self.open(&making.project).map_err(|failure| failure.message)?;
        let server = environment::Server {
            client: self.cloud.client(ENVIRONMENTS),
            layout: &self.cloud.layout,
            data: &self.host.data_dir,
        };
        let base = Base {
            repository: &repository,
            fetch: &making.fetch.0,
            tip: &making.tip,
        };
        let project = wire::name(&making.project, &making.key);
        environment::ensure(&self.cloud.environments, &server, &base, &project)
    }

    /// Copies `making`'s container from its environment, a copy a step that failed left removed
    /// first.
    fn copy(&self, making: &Making) -> Result<(), String> {
        let client = self.cloud.client(WORKTREES);
        let incus = |error: koyo_incus::IncusError| error.to_string();
        run::remove(&client, &making.name).map_err(incus)?;
        let environment = (making.environment.as_deref())
            .ok_or_else(|| format!("{} has no environment to copy.", making.name))?;
        let config = Config::from([
            ("boot.autostart".to_owned(), "true".to_owned()),
            (PROJECT_KEY.to_owned(), key_value(&making.key)),
            (WORKTREE_ID.to_owned(), making.worktree.0.clone()),
        ]);
        let install = (self.own.install())
            .ok_or_else(|| format!("{} is in no install folder.", self.own.program.display()))?;
        let shared = Shared {
            install: install.to_owned(),
            data: self.host.data_dir.clone(),
        };
        let devices = devices::worktree(&shared, &making.project, &making.name)
            .map_err(|error| format!("Couldn't make the harnesses' folders: {error}"))?;
        let new = NewInstance {
            name: &making.name,
            source: Source::Snapshot {
                project: ENVIRONMENTS,
                instance: environment,
                snapshot: SNAPSHOT,
            },
            profiles: &[PROFILE],
            config: &config,
            devices: &devices,
        };
        client.create_instance(&new).map_err(incus)
    }

    /// Starts the container `name`, unless it runs.
    fn boot(&self, name: &str) -> Result<(), String> {
        let client = self.cloud.client(WORKTREES);
        let (instance, _) = client.instance(name).map_err(|error| error.to_string())?;
        if instance.status == "Running" {
            return Ok(());
        }
        (client.change_state(name, StateChange::Start)).map_err(|error| error.to_string())
    }

    /// Writes Koyo's files in `container`, and has its repository commit as `making`'s identity.
    fn koyo_files(&self, making: &Making, container: &Container) -> Result<(), String> {
        setup::terminal(container)?;
        setup::profile(container, &self.host.data_dir)?;
        match &making.identity {
            Some(identity) => {
                setup::identity(container, &self.cloud.layout.repository(), identity)
            }
            None => Ok(()),
        }
    }

    /// `making`'s container.
    fn container(&self, making: &Making) -> Result<Container, String> {
        container(&self.cloud.client(WORKTREES), &self.cloud.layout, &making.name)
    }
}
