//! The operations (`koyo_workspace_control::Request`), each as the app did it on its own
//! machine: projects by their main checkouts, each known by the key its repository's remote
//! gives it or the host minted (`Store::rekey`), read from git as it's added, as the service
//! starts and as a follower sees its repository's config change; worktrees as git lists them,
//! each with the id Koyo's record of it holds (`record`), git run outside the store's lock; the
//! GitHub user the person's own branches go under looked up once a run; removing a worktree in
//! `removal`, its parked copies on other hosts with it; moving one between hosts, and making one
//! whose base another host reads, in `crate::moves`. A checkout Koyo's record says is
//! parked here is listed by no client, nor one a move is bringing here until it turns over. Git
//! runs, and a checkout's files are read and written, where the checkout is (`docs/cloud.md`
//! 3.3): this machine, or its container on a server ([`Places`]).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_gateway_control::GatewayDir;
use koyo_git::{NewWorktree, Repo};
use koyo_place::{Client, Layout, Place, Places};
use koyo_workspace_control::{
    Added, Bases, Code, Created, Facts, Failure, Key, Listing, Prefix, Request, Start, Worktree,
};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use crate::agents::Agents;
use crate::cloud::Cloud;
use crate::cloud::worktrees;
use crate::config::Own;
use crate::follow::{Follows, Subscriber};
use crate::host::Host;
use crate::moves::Moves;
use crate::record::{Record, Records, State};
use crate::store::Store;
use crate::terminals::Terminals;
use crate::wire;

mod projects;
mod removal;
#[cfg(test)]
mod tests;

pub struct Service {
    /// The release this service came with.
    pub release: String,
    pub(crate) host: Host,
    pub(crate) store: Mutex<Store>,
    /// The host's terminal daemon, which says what runs in a worktree and stops it.
    pub(crate) terminals: Terminals,
    /// The host's agent host, which keeps the chats a worktree's move takes along.
    pub(crate) agents: Agents,
    pub follows: Follows,
    /// The GitHub user of each repository asked about, by its main checkout.
    users: Mutex<HashMap<PathBuf, Option<String>>>,
    /// The host's gateway, through which a move reaches its destination.
    pub(crate) gateway: GatewayDir,
    /// The command that runs this program as the service.
    pub(crate) own: Own,
    /// The moves under way from and to the host.
    pub moves: Moves,
    /// Cloud on the host, which it's prepared for when it's Linux.
    pub(crate) cloud: Cloud,
    /// Where each checkout is: this machine, or a worktree's container, through the host's
    /// Incus.
    pub(crate) places: Places,
    /// Koyo's records of the checkouts, and the lock on each container's.
    pub(crate) records: Records,
}

/// What the service reaches besides git: the host's terminal daemon, its agent host, its
/// gateway and Incus's socket, with how its containers are laid out, the kernel's account of the
/// host's memory, and the command that runs it.
pub struct Reach {
    pub terminals: Terminals,
    pub agents: Agents,
    pub gateway: GatewayDir,
    pub incus: PathBuf,
    /// Where the kernel accounts for the host's memory, which Cloud's containers share
    /// (`crate::cloud::MEMINFO`).
    pub meminfo: PathBuf,
    /// Where the containers on `incus` keep their worktrees, `koyo`'s home and their records.
    pub layout: Layout,
    pub own: Own,
}

impl Service {
    /// The service of `store`, its projects' keys read from git again first, all at once, as
    /// their remotes may have changed while no service ran; a project whose repository can't be
    /// read keeps its key. The moves from the host its store kept unsettled are settled, each
    /// as soon as its destination answers, and a Linux host is prepared for Cloud.
    pub fn new(
        release: String,
        host: Host,
        mut store: Store,
        reach: Reach,
    ) -> io::Result<Arc<Service>> {
        let layout = reach.layout;
        let places = Places::new(Client::new(&reach.incus, koyo_place::PROJECT), layout.clone());
        let projects: Vec<PathBuf> = store.projects().map(|(path, _)| path.to_owned()).collect();
        let remotes = std::thread::scope(|scope| {
            let reading = (projects.iter())
                .map(|project| {
                    let place = places.of(project);
                    std::thread::Builder::new()
                        .name("workspace-rekey".into())
                        .spawn_scoped(scope, move || remote_key(&place, project))
                })
                .collect::<io::Result<Vec<_>>>()?;
            let read = (projects.iter().zip(reading)).filter_map(|(project, reading)| {
                let remote =
                    (reading.join()).unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                Some((project, remote.ok()?))
            });
            io::Result::Ok(read.collect::<Vec<_>>())
        })?;
        store.rekey(remotes)?;
        let service = Arc::new(Service {
            release,
            host,
            store: Mutex::new(store),
            terminals: reach.terminals,
            agents: reach.agents,
            follows: Follows::default(),
            users: Mutex::default(),
            gateway: reach.gateway,
            own: reach.own,
            moves: Moves::default(),
            cloud: Cloud::new(reach.incus, reach.meminfo, layout),
            places,
            records: Records::default(),
        });
        service.cut_short()?;
        service.settle_unsettled();
        service.follow_removals();
        service
            .prepare_cloud()
            .map_err(|failure| io::Error::other(failure.message))?;
        Ok(service)
    }

    /// Carries out `request` for the connection `subscriber` writes to.
    pub fn handle(
        self: &Arc<Self>,
        request: Request,
        subscriber: &Subscriber,
    ) -> Result<Value, Failure> {
        match request {
            Request::ListProjects => output(&wire::projects(self.store.lock().projects())),
            Request::FollowProjects => output(&self.follow_projects(subscriber.clone())),
            Request::AddProject { path } => output(&self.add_project(&path)?),
            Request::RemoveProject { project } => done(self.remove_project(&project)),
            Request::ListWorktrees { project } => {
                self.listed(&project)?;
                output(&self.list(&project)?)
            }
            Request::FollowWorktrees { project } => {
                self.listed(&project)?;
                output(&self.follows.follow(self, &project, subscriber.clone())?)
            }
            Request::ListBranches { project, prefix } => output(&self.bases(&project, &prefix)?),
            Request::CreateWorktree {
                project,
                name,
                start,
            } => output(&self.create_worktree(&project, name, start)?),
            Request::InspectWorktree { project, worktree } => {
                output(&self.inspect(&project, &worktree)?)
            }
            Request::RemoveWorktree {
                project,
                worktree,
                loss,
                delete_branch,
            } => output(&self.remove(&project, &worktree, loss, delete_branch)?),
            Request::WorktreeCopies { project, worktree } => {
                output(&self.worktree_copies(&project, &worktree)?)
            }
            Request::CreateWorktreeFrom {
                key,
                name,
                start,
                from,
                files,
            } => output(&self.create_worktree_from(&key, name, start, (from, files))?),
            Request::SendProject {
                key,
                to,
                fetch,
                files,
            } => output(&self.send_project(&key, to, &fetch, &files)?),
            Request::OfferedFiles { project } => output(&self.offered_files(&project)?),
            Request::RestartContainer { project, worktree } => {
                done(self.restart_container(&project, &worktree))
            }
            Request::TryContainerAgain { project, worktree } => {
                done(self.try_container_again(&project, &worktree))
            }
            Request::SetUpEnvironment { key, base, from, files } => {
                output(&self.set_up_environment(&key, base, (from, files))?)
            }
            Request::FollowEnvironment { project, worktree } => {
                done(self.follow_environment(&project, &worktree, subscriber.clone()))
            }
            Request::SaveEnvironment { project, worktree, to, by } => {
                done(self.taker(to).and_then(|taker| self.save(&project, &worktree, by, taker)))
            }
            Request::TakeBranch { key, from, branch } => done(self.take_branch(&key, from, &branch)),
            Request::HostFacts => output(&self.facts()),
            Request::FollowCloud => output(&self.follow_cloud(subscriber.clone())),
            Request::PrepareCloud => done(self.prepare_cloud()),
            Request::AskMove { project, worktree } => {
                output(&self.ask_move(&project, &worktree)?)
            }
            Request::StartMove {
                project,
                worktree,
                to,
                files,
            } => output(&self.start_move(&project, &worktree, to, files)?),
            Request::CancelMove { project, worktree } => {
                done(self.cancel_move(&project, &worktree))
            }
            Request::DiscardParkedChanges { key, worktree } => {
                done(self.discard_parked_changes(&key, &worktree))
            }
            Request::RemoveParked {
                key,
                worktree,
                delete_branch,
            } => done(self.remove_parked(&key, &worktree, delete_branch)),
            Request::CheckMove {
                key,
                worktree,
                branch,
                environment,
            } => output(&self.check_move(&key, &worktree, (&branch, environment))?),
            Request::ReceiveMove { coming } => output(&self.receive_move(&coming)?),
            Request::ReceptionOf { id } => output(&self.reception(&id)),
            Request::TurnOver { id } => done(self.turn_over(&id)),
            Request::SettleMove {
                id,
                worktree,
                moves,
            } => output(&self.settle_move(&id, &worktree, moves)?),
            Request::SetWorktreesDir { dir } => done(self.set_worktrees_dir(dir)),
        }
    }

    /// The host's facts, with Cloud on it as it is now.
    fn facts(&self) -> Facts {
        let worktrees_dir = self.store.lock().worktrees_dir().map(Path::to_owned);
        self.host.facts(worktrees_dir.as_deref(), self.cloud())
    }

    /// `project`'s worktrees, those in containers on a server last, and the GitHub user its own
    /// branches go under.
    pub fn list(&self, project: &Path) -> Result<Listing, Failure> {
        let (repo, worktrees) = self.open_listing(project)?;
        let user = self.user(&repo);
        let mut worktrees = self.identify(worktrees)?;
        let key = self.store.lock().key(project).cloned();
        if let Some(key) = key.filter(|_| worktrees::in_containers()) {
            worktrees.extend(self.containers_of(project, &key));
        }
        Ok(Listing { worktrees, user })
    }

    /// Of `worktrees`, as git lists them now, those the host lists, each with what Koyo's
    /// record of it says, or recorded now for a checkout listed the first time, and its move
    /// from here as it stands: not a copy parked here, nor a checkout a move is bringing here
    /// until it turns over, whose record isn't to be minted meanwhile.
    pub(crate) fn identify(
        &self,
        worktrees: Vec<koyo_git::Worktree>,
    ) -> Result<Vec<Worktree>, Failure> {
        let arriving: Vec<PathBuf> = (self.store.lock().arriving().iter())
            .map(|arriving| arriving.folder.clone())
            .collect();
        let mut listed = Vec::new();
        for worktree in worktrees {
            let place = self.places.of(&worktree.path);
            let git_dir = koyo_git::git_dir(&place, &worktree.path).map_err(wire::git)?;
            let record = if arriving.contains(&worktree.path) {
                self.records.existing(&place, &git_dir)
            } else {
                self.records.read_or_mint(&place, &git_dir).map(Some)
            };
            let record = record.map_err(|error| unkept(&worktree.path, &error))?;
            if let Some(record) = record.filter(|record| record.state == State::Current) {
                let moving = self.moves.moving(&record.id);
                listed.push(wire::worktree(worktree, record, moving));
            }
        }
        Ok(listed)
    }

    /// Reads `project`'s key from its remote again, as its repository's config changed, and has
    /// the projects' followers sent the new list if that changed it. A repository whose config
    /// can't be read keeps its key.
    pub fn rekey(&self, project: &Path) {
        let remote = match remote_key(&self.places.of(project), project) {
            Ok(remote) => remote,
            Err(error) => {
                log::warn!("couldn't read {}'s remote: {error}", project.display());
                return;
            }
        };
        let mut store = self.store.lock();
        match store.rekey([(project, remote)]) {
            Ok(true) => self.follows.tell_projects(&store),
            Ok(false) => {}
            Err(error) => log::warn!("couldn't save {}'s key: {error}", project.display()),
        }
    }

    /// Adds the repository `path` is in, by its main checkout, known by the key its remote gives
    /// it, and lists its worktrees; the projects' followers are sent the new list.
    fn add_project(&self, path: &Path) -> Result<Added, Failure> {
        if !path.is_absolute() {
            return Err(not_absolute(path));
        }
        let (repo, worktrees) = self.open_listing(path)?;
        let user = self.user(&repo);
        let main = repo.path();
        let remote = remote_key(repo.place(), main).map_err(wire::git)?;
        let mut store = self.store.lock();
        if (store.add(main, remote)).map_err(|error| stored(&error))? {
            self.follows.tell_projects(&store);
        }
        let key = store.key(main).ok_or_else(|| not_listed(main))?;
        let project = wire::project(main, key);
        drop(store);
        Ok(Added {
            project,
            worktrees: self.identify(worktrees)?,
            user,
        })
    }

    /// What new worktrees of `project` start from, the prefix taken as `prefix` names it.
    fn bases(&self, project: &Path, prefix: &Prefix) -> Result<Bases, Failure> {
        self.listed(project)?;
        let repo = self.open(project)?;
        let branches = repo.branches().map_err(wire::git)?;
        let default = repo.default_base(&branches);
        let environments = repo.with_environment(&branches).map_err(wire::git)?;
        let user = self.user(&repo);
        Ok(Bases {
            prefix: wire::own_prefix(prefix, user.as_deref()),
            default: default.map(wire::to_ref),
            branches: branches.into_iter().map(wire::to_ref).collect(),
            environments: environments.into_iter().map(wire::to_ref).collect(),
        })
    }

    /// Makes the worktree `name` of `project` in the host's worktrees folder, in a folder there
    /// named after the project, from `start`, or from `tip` where `start` is on another host,
    /// fetched here; records its id, and has its followers sent the new list. Refused on a host
    /// without git.
    pub(crate) fn create(
        &self,
        project: &Path,
        name: String,
        start: Start,
        tip: Option<&str>,
    ) -> Result<Created, Failure> {
        if koyo_git::version().is_none() {
            return Err(no_git());
        }
        self.listed(project)?;
        let repo = self.open(project)?;
        let key = self.store.lock().key(project).cloned();
        let key = key.ok_or_else(|| not_listed(project))?;
        let new = NewWorktree {
            name,
            start: wire::start(start),
            parent: self.worktrees_parent(project, &key),
        };
        let made = match tip {
            Some(tip) => repo.create_worktree_at(&new, tip),
            None => repo.create_worktree(&new),
        };
        let worktree = made.map_err(wire::git)?;
        self.follows.changed(project);
        let record = self.record_of(&worktree.path)?;
        Ok(Created {
            worktree: wire::worktree(worktree, record, None),
        })
    }

    /// The folder the host makes the worktrees of `project`, known by `key`, in: one named
    /// after the project in its worktrees folder.
    pub(crate) fn worktrees_parent(&self, project: &Path, key: &Key) -> PathBuf {
        let root = self.store.lock().worktrees_dir().map(Path::to_owned);
        let root = root.unwrap_or_else(|| self.host.default_worktrees_dir());
        root.join(wire::name(project, key))
    }

    /// The repository `project` is in, where it is.
    pub(crate) fn open(&self, project: &Path) -> Result<Repo, Failure> {
        Repo::open(&self.places.of(project), project).map_err(wire::git)
    }

    /// The repository `project` is in, where it is, and its checkouts, from one listing.
    pub(crate) fn open_listing(
        &self,
        project: &Path,
    ) -> Result<(Repo, Vec<koyo_git::Worktree>), Failure> {
        Repo::open_listing(&self.places.of(project), project).map_err(wire::git)
    }

    /// Koyo's record of the checkout at `path`, where it is ([`Records::read_or_mint`]).
    fn record_of(&self, path: &Path) -> Result<Record, Failure> {
        let place = self.places.of(path);
        let git_dir = koyo_git::git_dir(&place, path).map_err(wire::git)?;
        (self.records.read_or_mint(&place, &git_dir)).map_err(|error| unkept(path, &error))
    }

    /// Whether `project` is one of the host's.
    pub(crate) fn listed(&self, project: &Path) -> Result<(), Failure> {
        if self.store.lock().has(project) {
            Ok(())
        } else {
            Err(not_listed(project))
        }
    }

    /// The GitHub user the person's own branches are prefixed with in `repo`: looked up once a
    /// run, as git's config and the GitHub CLI's it comes from hardly change, and asking them
    /// takes a few programs each time.
    fn user(&self, repo: &Repo) -> Option<String> {
        if let Some(user) = self.users.lock().get(repo.path()) {
            return user.clone();
        }
        let user = repo.user_branch_prefix();
        self.users
            .lock()
            .insert(repo.path().to_owned(), user.clone());
        user
    }
}

/// The failure to keep Koyo's record of the checkout at `path`.
pub(crate) fn unkept(path: &Path, error: &io::Error) -> Failure {
    Failure::new(
        Code::Internal,
        format!("Couldn't keep the record of {}: {error}", path.display()),
    )
}

/// The key the remote of the repository whose main checkout is `project`, in `place`, gives it
/// (`koyo_git::remote_key`); none with no remote, or one that names a folder.
pub(crate) fn remote_key(place: &Place, project: &Path) -> koyo_git::Result<Option<String>> {
    let url = koyo_git::remote_url(place, project)?;
    Ok(url.as_deref().and_then(koyo_git::remote_key))
}

pub(crate) fn output(value: &impl Serialize) -> Result<Value, Failure> {
    serde_json::to_value(value)
        .map_err(|error| Failure::new(Code::Internal, format!("The answer doesn't write: {error}")))
}

/// The answer of a call that answers nothing but whether it was done: `{}`.
fn done(result: Result<(), Failure>) -> Result<Value, Failure> {
    result?;
    output(&serde_json::Map::new())
}

pub(crate) fn not_listed(project: &Path) -> Failure {
    Failure::new(
        Code::NotFound,
        format!("{} isn't a project on this host.", project.display()),
    )
}

/// The refusal of a worktree on a host without git (`docs/hosts.md` 4.6).
pub(crate) fn no_git() -> Failure {
    Failure::new(Code::Refused, "git isn't installed on this host.")
}

pub(crate) fn not_absolute(path: &Path) -> Failure {
    Failure::new(
        Code::Invalid,
        format!("{} isn't an absolute path.", path.display()),
    )
}

pub(crate) fn stored(error: &io::Error) -> Failure {
    Failure::new(
        Code::Internal,
        format!("The workspace service couldn't save it: {error}"),
    )
}
