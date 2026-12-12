//! Keeping a worktree's container running (`docs/cloud.md` 3.2, 3.5, claim 12): a keeper, on a
//! thread of its own, for each container the server's boot starts (`boot.autostart` true), from
//! when Cloud turns ready, after a sweep of Incus's containers, or from when its making ends.
//! Round after round, it
//!
//! 1. starts the container if it's stopped, and waits until it's up either way, as the server's
//!    boot starts it too, asking a running one's system to say it runs again when Incus forgot
//!    it had, as after Incus restarted (`run::until_up`);
//! 2. runs its start sequence (`start`) unless it ran for the start Incus last gave the container
//!    (`user.koyo.started`), as after the server's boot, or was tried for it already, saying it's
//!    installing while `install` is due, then starting, then that it runs, or which of those
//!    failed and why (`now`);
//! 3. runs Koyo's watcher of the container's git and its checkout's `.koyo/` in it (`koyo
//!    workspace watch`), whose lines of its git, once they settle, have its branches fetched into
//!    the server's repository (`branches`) and the project's followers told, and whose lines of
//!    `.koyo/` wake its environment's followers (`environment::follow`); the first lines name
//!    what it watches, as what changed before it watched may matter too.
//!
//! When the watcher ends unasked, as the container stopped or Incus restarted, the keeper waits,
//! from a second, twice as long each time, to a minute, until a round lasts that long, then
//! starts the next.
//! While the watcher runs, the keeper writes the server copy's synced files into the container
//! as they change (`synced`), runs its processes again once its start sequence ran each time the
//! host's terminal daemon is reached, as after it restarted, which ended them (`terminals`), and,
//! asked to, restarts it (`restart`), or runs its start sequence again after one that failed
//! (**Try Again**). Its worktree's removal (`removal`) and the
//! service's stop have it stand aside first: its watcher ends, and its thread with it. A
//! container gone from Incus ends its keeper. Containers the boot doesn't start, parked ones,
//! have none.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead as _, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, after, never, select};
use koyo_gateway::copy::CopyWatch;
use koyo_place::{Config, Exec, Run};
use koyo_workspace_control::{ContainerFailure, ContainerStep, WorktreeId};
use parking_lot::Mutex;

use self::now::Now;
use super::start::{self, STARTED};
use super::{AUTOSTART, PROJECT_KEY, WORKTREE_ID, key_value};
use crate::cloud::exec::{self, container};
use crate::cloud::prepare::WORKTREES;
use crate::cloud::run;
use crate::follow::{MOST_SETTLE, SETTLE};
use crate::service::Service;
use crate::watch::WATCH;

mod now;
mod terminals;

/// How long a keeper waits before it starts a stopped container again: first, and at most.
const FIRST: Duration = Duration::from_secs(1);
const MOST: Duration = Duration::from_secs(60);

/// The containers kept running, by name.
#[derive(Default)]
pub struct Keepers {
    kept: Mutex<HashMap<String, Arc<Kept>>>,
    /// Ends the watch of the server copy's synced files, once it runs.
    syncing: Mutex<Option<Sender<()>>>,
    /// Ends the follow of the host's terminal daemon, once it runs.
    following: Mutex<Option<Sender<()>>>,
    /// Held while a container's branches are fetched, one fetch at a time.
    pub fetching: Mutex<()>,
}

/// A container a keeper keeps running, of the worktree `worktree` of `project`.
pub struct Kept {
    pub name: String,
    pub project: PathBuf,
    pub worktree: WorktreeId,
    now: Mutex<Now>,
    asks: Sender<Ask>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// What a keeper is asked.
enum Ask {
    Restart,
    /// Its start sequence again, after one that failed.
    StartAgain,
    /// The server copy's synced files changed.
    Sync,
    /// The host's terminal daemon was reached: its processes, if its start sequence ran.
    RunProcesses,
    StandAside,
}

/// How a round ended.
enum Ended {
    /// The watcher ended unasked: the container stopped.
    Unasked,
    Restart,
    StandAside,
    /// The container is gone.
    Gone,
}

impl Keepers {
    /// The keeper of the container of the worktree `worktree` of `project`, if it has one.
    pub fn of(&self, project: &Path, worktree: &WorktreeId) -> Option<Arc<Kept>> {
        let kept = self.kept.lock();
        (kept.values())
            .find(|kept| kept.project == project && kept.worktree == *worktree)
            .cloned()
    }

    /// Has the keeper of the container `name` stand aside, and waits for it to.
    pub fn stand_aside(&self, name: &str) {
        let Some(kept) = self.kept.lock().remove(name) else {
            return;
        };
        let _ = kept.asks.send(Ask::StandAside);
        if let Some(thread) = kept.thread.lock().take()
            && thread.join().is_err()
        {
            log::error!("the keeper of {name} panicked");
        }
    }

    /// Has every keeper stand aside, waiting for each, and stops syncing the server copy's files
    /// and following the terminal daemon.
    pub fn stop(&self) {
        drop(self.syncing.lock().take());
        drop(self.following.lock().take());
        let names: Vec<String> = self.kept.lock().keys().cloned().collect();
        for name in names {
            self.stand_aside(&name);
        }
    }
}

impl Service {
    /// Keeps the container `name` of the worktree `worktree` of `project` running, on a thread
    /// of its own, unless it's kept; and the server copy's synced files reaching it.
    pub(crate) fn keep_container(
        self: &Arc<Self>,
        name: &str,
        project: &Path,
        worktree: &WorktreeId,
    ) {
        let mut kept = self.cloud.keepers.kept.lock();
        if kept.contains_key(name) {
            return;
        }
        let (asks, asked) = crossbeam_channel::unbounded();
        let keeper = Arc::new(Kept {
            name: name.to_owned(),
            project: project.to_owned(),
            worktree: worktree.clone(),
            now: Mutex::new(Now::Running),
            asks,
            thread: Mutex::new(None),
        });
        let (service, keeping) = (Arc::clone(self), Arc::clone(&keeper));
        let started = std::thread::Builder::new()
            .name("workspace-keeper".into())
            .spawn(move || {
                service.keep_running(&keeping, &asked);
                let mut kept = service.cloud.keepers.kept.lock();
                if kept.get(&keeping.name).is_some_and(|now| Arc::ptr_eq(now, &keeping)) {
                    kept.remove(&keeping.name);
                }
            });
        match started {
            Ok(thread) => {
                *keeper.thread.lock() = Some(thread);
                kept.insert(name.to_owned(), keeper);
            }
            Err(error) => log::error!("couldn't keep {name} running: {error}"),
        }
        drop(kept);
        self.sync_on_change();
        self.follow_terminals();
    }

    /// Keeps each container on the server its boot starts running, but those being made, each
    /// of a project of the host's.
    pub(crate) fn keep_containers(self: &Arc<Self>) {
        let instances = match self.cloud.client(WORKTREES).instances() {
            Ok(instances) => instances,
            Err(error) => {
                log::warn!("couldn't list the containers to keep running: {error}");
                return;
            }
        };
        let (makings, projects) = {
            let store = self.store.lock();
            let makings: HashSet<String> =
                (store.makings().iter()).map(|making| making.name.clone()).collect();
            let projects: HashMap<String, PathBuf> = (store.projects())
                .map(|(path, key)| (key_value(key), path.to_owned()))
                .collect();
            (makings, projects)
        };
        for instance in instances {
            let booted = instance.config.get(AUTOSTART).is_some_and(|value| value == "true");
            if !booted || makings.contains(&instance.name) {
                continue;
            }
            let project = (instance.config.get(PROJECT_KEY)).and_then(|key| projects.get(key));
            match (project, instance.config.get(WORKTREE_ID)) {
                (Some(project), Some(worktree)) => {
                    self.keep_container(&instance.name, project, &WorktreeId(worktree.clone()));
                }
                _ => log::warn!("{} is no worktree of a project here: not kept", instance.name),
            }
        }
    }

    /// Keeps `kept`'s container running, round after round, until it's gone or its keeper is
    /// asked to stand aside.
    fn keep_running(&self, kept: &Kept, asks: &Receiver<Ask>) {
        let mut wait = FIRST;
        let mut restart = false;
        let mut tried = None;
        loop {
            let began = Instant::now();
            let ended = self.round(kept, asks, restart, &mut tried);
            restart = false;
            match ended {
                Ok(Ended::StandAside | Ended::Gone) => return,
                Ok(Ended::Restart) => {
                    restart = true;
                    continue;
                }
                Ok(Ended::Unasked) => log::info!("{} stopped", kept.name),
                Err(error) => {
                    log::warn!("couldn't keep {} running: {error}", kept.name);
                    let working = match *kept.now.lock() {
                        Now::Working { step, .. } => Some(step),
                        Now::Running | Now::Failed { .. } => None,
                    };
                    if let Some(step) = working {
                        let failure = ContainerFailure::Koyo { why: error };
                        self.say(kept, Now::Failed { step, failure });
                    }
                }
            }
            if began.elapsed() >= MOST {
                wait = FIRST;
            }
            match asks.recv_timeout(wait) {
                Ok(Ask::StandAside) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Ask::Restart) => restart = true,
                Ok(Ask::StartAgain) => tried = None,
                Ok(Ask::Sync | Ask::RunProcesses) | Err(RecvTimeoutError::Timeout) => {}
            }
            wait = (wait * 2).min(MOST);
        }
    }

    /// A round of `kept`'s keeper, restarting the container first when `restart`: the container
    /// started, its start sequence run unless it ran, or was `tried`, for its start, then its
    /// watcher run until it ends.
    fn round(
        &self,
        kept: &Kept,
        asks: &Receiver<Ask>,
        restart: bool,
        tried: &mut Option<String>,
    ) -> Result<Ended, String> {
        let client = self.cloud.client(WORKTREES);
        if restart && let Err(error) = self.restart(&kept.name) {
            let step = ContainerStep::Start;
            let failure = ContainerFailure::Koyo { why: error.clone() };
            self.say(kept, Now::Failed { step, failure });
            return Err(error);
        }
        let mut instance = match client.instance(&kept.name) {
            Ok((instance, _)) => instance,
            Err(error) if error.is_not_found() => return Ok(Ended::Gone),
            Err(error) => return Err(error.to_string()),
        };
        if instance.runs() {
            run::until_up(&client, &kept.name).map_err(|down| down.to_string())?;
        } else {
            exec::boot(&client, &self.cloud.layout, &kept.name)?;
            instance = client.instance(&kept.name).map_err(|error| error.to_string())?.0;
        }
        let ran = instance.config.get(STARTED) == Some(&instance.last_used_at);
        if !ran && tried.as_ref() != Some(&instance.last_used_at) {
            *tried = Some(instance.last_used_at);
            self.start_kept(kept);
        }
        self.watch(kept, asks)
    }

    /// Runs Koyo's watcher of the git and the checkout's `.koyo/` of `kept`'s container in it,
    /// fetching its branches as its lines of git settle, telling its environment's followers of
    /// each of `.koyo/`, and doing as `asks` ask meanwhile, until it ends or an ask ends it.
    fn watch(&self, kept: &Kept, asks: &Receiver<Ask>) -> Result<Ended, String> {
        let client = self.cloud.client(WORKTREES);
        let container = container(&client, &self.cloud.layout, &kept.name)?;
        let repository = self.cloud.layout.repository();
        let checkout = self.checkout_of(&kept.name);
        let koyo = format!("{checkout}/.koyo");
        let mut argv = vec![self.own.program.to_string_lossy().into_owned()];
        argv.extend(self.own.words.iter().cloned());
        argv.extend([WATCH.to_owned(), "--recursive".to_owned(), format!("{repository}/refs")]);
        argv.extend([repository.clone(), format!("{repository}/worktrees/{}", kept.name)]);
        argv.extend(["--recursive".to_owned(), koyo.clone()]);
        let exec = Exec {
            argv: &argv,
            cwd: &checkout,
            environment: &Config::new(),
        };
        let Run {
            stdin,
            stdout,
            mut stderr,
            process,
        } = container.run(&exec).map_err(|error| error.to_string())?;
        drop(stdin);
        let (said, lines) = crossbeam_channel::unbounded();
        let name = kept.name.clone();
        let reading = std::thread::Builder::new()
            .name("workspace-watcher".into())
            .spawn(move || {
                let mut errors = String::new();
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else {
                        break;
                    };
                    if said.send(line).is_err() {
                        break;
                    }
                }
                let _ = stderr.read_to_string(&mut errors);
                if !errors.trim().is_empty() {
                    log::warn!("the watcher in {name} said: {}", errors.trim());
                }
            });
        reading.map_err(|error| error.to_string())?;
        let mut burst: Option<(Instant, Instant)> = None;
        loop {
            let settled = match burst {
                Some((first, last)) => after(
                    ((last + SETTLE).min(first + MOST_SETTLE))
                        .saturating_duration_since(Instant::now()),
                ),
                None => never(),
            };
            select! {
                recv(asks) -> ask => match ask {
                    Ok(Ask::StandAside) | Err(_) => return Ok(Ended::StandAside),
                    Ok(Ask::Restart) => return Ok(Ended::Restart),
                    Ok(Ask::StartAgain) => self.start_kept(kept),
                    Ok(Ask::Sync) => self.sync_kept(kept),
                    Ok(Ask::RunProcesses) => self.run_kept_processes(kept),
                },
                recv(lines) -> line => {
                    let Ok(line) = line else {
                        let status = process.wait().map_err(|error| error.to_string())?;
                        log::info!("the watcher in {} ended with {status}", kept.name);
                        return Ok(Ended::Unasked);
                    };
                    if Path::new(&line).starts_with(&koyo) {
                        self.environment_changed(&kept.worktree);
                    } else {
                        let now = Instant::now();
                        burst = Some((burst.map_or(now, |(first, _)| first), now));
                    }
                },
                recv(settled) -> _ => {
                    burst = None;
                    self.branches_changed(kept);
                }
            }
        }
    }

    /// Fetches `kept`'s container's branches, which may have changed, and tells the project's
    /// followers.
    fn branches_changed(&self, kept: &Kept) {
        if let Err(error) = self.keep_branches(&kept.project, &kept.worktree, &kept.name, false) {
            log::warn!("couldn't fetch the branches of {}: {error}", kept.name);
        }
        self.follows.changed(&kept.project);
    }

    /// Runs `kept`'s container's processes, once its start sequence ran.
    fn run_kept_processes(&self, kept: &Kept) {
        if *kept.now.lock() != Now::Running {
            return;
        }
        let client = self.cloud.client(WORKTREES);
        let checkout = self.checkout_of(&kept.name);
        let ran = container(&client, &self.cloud.layout, &kept.name)
            .and_then(|container| start::written(&container, &checkout))
            .and_then(|yml| self.run_processes(&kept.name, &yml));
        if let Err(error) = ran {
            log::warn!("couldn't run the processes of {}: {error}", kept.name);
        }
    }

    /// Writes the server copy's synced files into `kept`'s container, as they changed.
    fn sync_kept(&self, kept: &Kept) {
        let client = self.cloud.client(WORKTREES);
        let synced = container(&client, &self.cloud.layout, &kept.name)
            .and_then(|container| self.sync(&container));
        if let Err(error) = synced {
            log::warn!("couldn't write the synced files into {}: {error}", kept.name);
        }
    }

    /// Has every keeper write the server copy's synced files into its container as they change,
    /// from a watch of them on a thread of its own, unless one runs, until the service stops.
    fn sync_on_change(self: &Arc<Self>) {
        let mut syncing = self.cloud.keepers.syncing.lock();
        if syncing.is_some() {
            return;
        }
        let mut watch = match CopyWatch::new(&self.host.data_dir) {
            Ok(watch) => watch,
            Err(error) => {
                log::warn!("couldn't watch the harnesses' copies: {error}");
                return;
            }
        };
        let (stop, stopping) = crossbeam_channel::bounded::<()>(1);
        let service = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("workspace-synced".into())
            .spawn(move || {
                while watch.wait(&stopping) {
                    let kept: Vec<Arc<Kept>> =
                        service.cloud.keepers.kept.lock().values().cloned().collect();
                    for kept in kept {
                        let _ = kept.asks.send(Ask::Sync);
                    }
                }
            });
        match started {
            Ok(_) => *syncing = Some(stop),
            Err(error) => log::error!("couldn't watch the harnesses' copies: {error}"),
        }
    }
}
