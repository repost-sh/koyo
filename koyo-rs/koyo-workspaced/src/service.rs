//! The operations (`koyo_workspace_control::Request`), each as the app did it on its own
//! machine: projects by their main checkouts, each known by the key its repository's remote
//! gives it or the host minted (`Store::rekey`), read from git as it's added, as the service
//! starts and as its worktrees are listed; worktrees as git lists them, each with the id the
//! host gave it; the GitHub user the person's own branches go under looked up once a run;
//! removing a worktree in `removal`.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use koyo_git::{NewWorktree, Repo};
use koyo_workspace_control::{
    Added, Bases, Code, Created, Failure, Listing, Prefix, Request, Start, Worktree,
};
use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;

use crate::follow::{Follows, Subscriber};
use crate::host::Host;
use crate::store::Store;
use crate::terminals::Terminals;
use crate::wire;

mod removal;

pub struct Service {
    /// The release this service came with.
    pub release: String,
    host: Host,
    store: Mutex<Store>,
    /// The host's terminal daemon, which says what runs in a worktree and stops it.
    terminals: Terminals,
    pub follows: Follows,
    /// The GitHub user of each repository asked about, by its main checkout.
    users: Mutex<HashMap<PathBuf, Option<String>>>,
}

impl Service {
    /// The service of `store`, its projects' keys read from git again first, as their remotes
    /// may have changed while no service ran; a project whose repository can't be read keeps
    /// its key.
    pub fn new(
        release: String,
        host: Host,
        mut store: Store,
        terminals: Terminals,
    ) -> io::Result<Arc<Service>> {
        let remotes: Vec<(PathBuf, Option<String>)> = (store.projects())
            .filter_map(|(project, _)| {
                let repo = Repo::open(project).ok()?;
                Some((project.to_owned(), repo.remote_key()))
            })
            .collect();
        store.rekey(remotes)?;
        Ok(Arc::new(Service {
            release,
            host,
            store: Mutex::new(store),
            terminals,
            follows: Follows::default(),
            users: Mutex::default(),
        }))
    }

    /// Carries out `request` for the connection `subscriber` writes to.
    pub fn handle(
        self: &Arc<Self>,
        request: Request,
        subscriber: &Subscriber,
    ) -> Result<Value, Failure> {
        match request {
            Request::ListProjects => output(&wire::projects(self.store.lock().projects())),
            Request::FollowProjects => {
                let store = self.store.lock();
                output(&self.follows.follow_projects(&store, subscriber.clone()))
            }
            Request::AddProject { path } => output(&self.add_project(&path)?),
            Request::RemoveProject { project } => {
                let mut store = self.store.lock();
                if store.remove(&project).map_err(|error| stored(&error))? {
                    self.follows.tell_projects(&store);
                }
                drop(store);
                self.follows.end_project(&project);
                output(&serde_json::Map::new())
            }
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
            } => output(&self.create(&project, name, start)?),
            Request::InspectWorktree { project, worktree } => {
                output(&self.inspect(&project, &worktree)?)
            }
            Request::RemoveWorktree {
                project,
                worktree,
                loss,
                delete_branch,
            } => output(&self.remove(&project, &worktree, loss, delete_branch)?),
            Request::HostFacts => output(&self.host.facts(self.store.lock().worktrees_dir())),
            Request::SetWorktreesDir { dir } => {
                if let Some(dir) = dir.as_deref().filter(|dir| !dir.is_absolute()) {
                    return Err(not_absolute(dir));
                }
                self.store
                    .lock()
                    .set_worktrees_dir(dir)
                    .map_err(|error| stored(&error))?;
                output(&serde_json::Map::new())
            }
        }
    }

    /// `project`'s worktrees, and the GitHub user its own branches go under.
    pub fn list(&self, project: &Path) -> Result<Listing, Failure> {
        let repo = Repo::open(project).map_err(wire::git)?;
        let user = self.user(&repo);
        Ok(Listing {
            worktrees: self.identified(project, &repo)?,
            user,
        })
    }

    /// The checkouts of `project`, its repository `repo`, as git lists them now, each with its
    /// id (`identify`), its remote read first, outside the store's lock.
    fn identified(&self, project: &Path, repo: &Repo) -> Result<Vec<Worktree>, Failure> {
        let remote = repo.remote_key();
        self.identify(&mut self.store.lock(), project, repo, remote)
    }

    /// The checkouts of `project`, its repository `repo`, as git lists them now, each with its
    /// id: listed and given their ids under the store's lock, which `store` is, so listings at
    /// once take turns, and never mint two ids for one checkout nor take one from a checkout git
    /// lists. The project is then known by the key `remote`, read from its remote just before,
    /// gives it (`Store::rekey`), and the projects' followers are sent the new list if that
    /// changed it.
    fn identify(
        &self,
        store: &mut Store,
        project: &Path,
        repo: &Repo,
        remote: Option<String>,
    ) -> Result<Vec<Worktree>, Failure> {
        let worktrees = repo.worktrees().map_err(wire::git)?;
        let paths: Vec<&Path> = (worktrees.iter())
            .map(|worktree| worktree.path.as_path())
            .collect();
        let ids = (store.identify(project, &paths))
            .map_err(|error| stored(&error))?
            .ok_or_else(|| not_listed(project))?;
        if (store.rekey([(project, remote)])).map_err(|error| stored(&error))? {
            self.follows.tell_projects(store);
        }
        Ok((worktrees.into_iter().zip(ids))
            .map(|(worktree, id)| wire::worktree(worktree, id))
            .collect())
    }

    /// Adds the repository `path` is in, by its main checkout, known by the key its remote gives
    /// it, and lists its worktrees; the projects' followers are sent the new list.
    fn add_project(&self, path: &Path) -> Result<Added, Failure> {
        if !path.is_absolute() {
            return Err(not_absolute(path));
        }
        let repo = Repo::open(path).map_err(wire::git)?;
        let user = self.user(&repo);
        let main = repo.path();
        let remote = repo.remote_key();
        let mut store = self.store.lock();
        if (store.add(main, remote.clone())).map_err(|error| stored(&error))? {
            self.follows.tell_projects(&store);
        }
        let worktrees = self.identify(&mut store, main, &repo, remote)?;
        let key = store.key(main).ok_or_else(|| not_listed(main))?;
        let project = wire::project(main, key);
        drop(store);
        Ok(Added {
            project,
            worktrees,
            user,
        })
    }

    /// What new worktrees of `project` start from, the prefix taken as `prefix` names it.
    fn bases(&self, project: &Path, prefix: &Prefix) -> Result<Bases, Failure> {
        self.listed(project)?;
        let repo = Repo::open(project).map_err(wire::git)?;
        let branches = repo.branches().map_err(wire::git)?;
        let default = repo.default_base(&branches);
        let user = self.user(&repo);
        Ok(Bases {
            prefix: wire::own_prefix(prefix, user.as_deref()),
            default: default.map(wire::to_ref),
            branches: branches.into_iter().map(wire::to_ref).collect(),
        })
    }

    /// Makes the worktree `name` of `project` in the host's worktrees folder, in a folder there
    /// named after the project, gives it its id, and has its followers sent the new list.
    fn create(&self, project: &Path, name: String, start: Start) -> Result<Created, Failure> {
        self.listed(project)?;
        let repo = Repo::open(project).map_err(wire::git)?;
        let store = self.store.lock();
        let key = store.key(project).ok_or_else(|| not_listed(project))?;
        let folder = wire::name(project, key);
        let root = store.worktrees_dir().map(Path::to_owned);
        drop(store);
        let root = root.unwrap_or_else(|| self.host.default_worktrees_dir());
        let worktree = repo
            .create_worktree(&NewWorktree {
                name,
                start: wire::start(start),
                parent: root.join(folder),
            })
            .map_err(wire::git)?;
        self.follows.changed(project);
        let id = (self.store.lock().id(project, &worktree.path))
            .map_err(|error| stored(&error))?
            .ok_or_else(|| not_listed(project))?;
        Ok(Created {
            worktree: wire::worktree(worktree, id),
        })
    }

    /// Whether `project` is one of the host's.
    fn listed(&self, project: &Path) -> Result<(), Failure> {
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

fn output(value: &impl Serialize) -> Result<Value, Failure> {
    serde_json::to_value(value)
        .map_err(|error| Failure::new(Code::Internal, format!("The answer doesn't write: {error}")))
}

fn not_listed(project: &Path) -> Failure {
    Failure::new(
        Code::NotFound,
        format!("{} isn't a project on this host.", project.display()),
    )
}

fn not_absolute(path: &Path) -> Failure {
    Failure::new(
        Code::Invalid,
        format!("{} isn't an absolute path.", path.display()),
    )
}

fn stored(error: &io::Error) -> Failure {
    Failure::new(
        Code::Internal,
        format!("The workspace service couldn't save it: {error}"),
    )
}
