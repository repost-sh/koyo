//! The window's projects as their host lists them, and each project's worktrees as the host
//! follows them (`docs/remote.md` 7.2): asked of the host's workspace service off the main thread
//! as the window opens and followed from then on, a project added or removed there by any device
//! coming or going by itself, and asked again once the service's connection ended, each wait
//! longer while it can't be reached and none longer than until it's back (`hosts::Retry`). How each attempt went is told to the hosts registry, which
//! says how the host's link stands (`docs/remote.md` 10.5). Until the host answers, nothing of its
//! projects goes: the window holds each on every host it was on (`model::Project::parts`), with
//! its space and its tabs, until that host lists its projects without it, or leaves the pool, as
//! a host removed from it does (`Hosts::left_pool`). Cloud on the host
//! (`docs/cloud.md` 3.1) is followed with them, on the same connection, and kept as the app's
//! (`workspace_service::cloud`); so is each environment an Environment panel follows (6.3),
//! followed again once the connection is back.

use std::collections::BTreeSet;
#[cfg(any(test, feature = "visual-check"))]
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use futures::StreamExt as _;
use gpui_kit::{AsyncApp, Context, SharedString, WeakEntity};
#[cfg(any(test, feature = "visual-check"))]
use koyo_git::Worktree;
use koyo_workspace_control::{
    ClientError, Cloud, Facts, Listing, Notice, OwnWorkspace, Project, Session,
};

use crate::blocking::{self, Blocking};
use crate::hosts::{self, Daemon, Host, Hosts, REACHING, Retry};
use crate::model::{self, Win};
use crate::place::{HostId, Key, Listed, Seat, WorktreeId};
use crate::settings;
use crate::shell::Shared;
use crate::workspace_service::{self, wire};

/// What the host listed as a project's worktrees, numbered in the order the listings were asked
/// for or heard, so an older one arriving late is ignored.
pub struct WorktreeRead {
    number: u64,
    worktrees: Result<Vec<Listed>, String>,
    /// The GitHub user the person's own branches are prefixed with there, if one's known.
    user: Option<String>,
}

impl WorktreeRead {
    /// A listing's number, taken as it's asked for.
    pub(crate) fn number() -> u64 {
        static STARTED: AtomicU64 = AtomicU64::new(0);
        STARTED.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// The listing numbered `number`, or why there's none.
    pub(crate) fn of(number: u64, listed: Result<Listing, ClientError>) -> WorktreeRead {
        match listed {
            Ok(listing) => WorktreeRead {
                number,
                worktrees: Ok(listing.worktrees.into_iter().map(wire::worktree).collect()),
                user: listing.user,
            },
            Err(error) => WorktreeRead {
                number,
                worktrees: Err(error.to_string()),
                user: None,
            },
        }
    }
}

/// Lists the worktrees of the project whose main checkout is at `path` through git, as its host
/// would, each named by its folder (`Seat::stand_in_id`): what a test or a visual check feeds the
/// window, which reaches no service.
#[cfg(any(test, feature = "visual-check"))]
pub fn read_worktrees(path: &Path) -> WorktreeRead {
    let number = WorktreeRead::number();
    let repo = koyo_git::Repo::open(&koyo_git::Place::Here, path);
    let named = |worktree: Worktree| Listed::unmoved(Seat::here(&worktree.path).stand_in_id(), worktree);
    WorktreeRead {
        number,
        user: repo.as_ref().ok().and_then(koyo_git::Repo::user_branch_prefix),
        worktrees: repo
            .and_then(|repo| repo.worktrees())
            .map(|worktrees| worktrees.into_iter().map(named).collect())
            .map_err(|error| error.message),
    }
}

/// What the host said as the window first asked: its projects, by their main checkouts in its
/// order, its facts, and Cloud on it.
struct Heard {
    projects: Vec<Project>,
    facts: Facts,
    cloud: Cloud,
}

/// How asking the host went.
enum Asked {
    Heard,
    Unreached,
    /// The window is gone.
    Gone,
}

impl Shared {
    /// Has the app follow this machine's projects for as long as it's open.
    pub(crate) fn follow_projects(&mut self, cx: &mut Context<Self>) {
        self.follow_projects_on(HostId::This, cx);
    }

    /// Has the app follow `host`'s projects while the host is known: their list, each
    /// project's worktrees and Cloud on the host followed from now on, and all asked for again a
    /// second after the service's connection ends, each wait longer while it can't be reached.
    /// With no service to reach, as in a test, nothing is asked.
    pub(crate) fn follow_projects_on(&mut self, host: HostId, cx: &mut Context<Self>) {
        let Some(session) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
            return;
        };
        let Some(mut notices) = workspace_service::notices(&session) else {
            return;
        };
        let own = (host.is_this())
            .then(|| Hosts::global(cx).own_workspace().cloned())
            .flatten();
        let following = cx.spawn(async move |this, cx| {
            loop {
                let mut retry = cx.update(|cx| Retry::of(&host, cx));
                loop {
                    match ask(&this, host, &session, own.as_ref(), cx).await {
                        Asked::Gone => return,
                        Asked::Unreached => retry.wait(cx).await,
                        Asked::Heard => break,
                    }
                }
                loop {
                    let taken = match notices.next().await {
                        Some(Notice::Projects(projects)) => {
                            this.update(cx, |this, cx| this.hear_projects(host, projects, cx))
                        }
                        Some(Notice::Worktrees(followed)) => {
                            let read =
                                WorktreeRead::of(WorktreeRead::number(), Ok(followed.listing));
                            let seat = Seat {
                                host,
                                path: followed.project,
                            };
                            this.update(cx, |this, cx| this.show_worktrees_on(&seat, read, cx))
                        }
                        Some(Notice::Disconnected) => {
                            cx.update(|cx| {
                                hosts::heard(cx, &host, Daemon::Workspace, hosts::Heard::Ended);
                                workspace_service::cloud_ended(&host, cx);
                            });
                            break;
                        }
                        Some(Notice::Cloud(cloud)) => {
                            cx.update(|cx| workspace_service::told_cloud(host, cloud, cx));
                            Ok(())
                        }
                        Some(Notice::Environment(followed)) => {
                            this.update(cx, |this, cx| this.hear_environment(*followed, cx))
                        }
                        None => return,
                    };
                    if taken.is_err() {
                        return;
                    }
                }
                cx.background_executor().timer(REACHING.first()).await;
            }
        });
        self.projects_followed.insert(host, following);
    }

    /// Stops following the projects of the hosts no longer known, lets go of what the window
    /// holds of a host that left the pool, as of one that holds none of its projects now, and
    /// follows the projects of a member new to the window (`Shared::follow_hosts`).
    pub(crate) fn follow_hosts_projects(&mut self, known: &[HostId], cx: &mut Context<Self>) {
        self.projects_followed.retain(|host, _| host.is_this() || known.contains(host));
        let left: BTreeSet<HostId> = (self.workspace.projects.iter())
            .flat_map(model::Project::parts)
            .map(|part| part.seat.host)
            .filter(|host| Hosts::global(cx).left_pool(host))
            .collect();
        for host in left {
            self.take_projects(host, Vec::new(), cx);
        }
        for host in known.iter().filter(|host| !host.is_this()) {
            if !self.projects_followed.contains_key(host) {
                self.follow_projects_on(*host, cx);
            }
        }
    }

    /// Takes `projects` as what `host` lists now, as its service said when a project was added
    /// or removed there, by any device: as a relist takes them (`take_projects`), and one new to
    /// the window on that host has its worktrees there followed.
    fn hear_projects(&mut self, host: HostId, projects: Vec<Project>, cx: &mut Context<Self>) {
        let new: Vec<Seat> = (projects.iter())
            .filter(|project| {
                let held = self.workspace.project_index(&project.key);
                held.and_then(|at| self.workspace.projects[at].part(&host)).is_none()
            })
            .map(|project| Seat { host, path: project.path.clone() })
            .collect();
        self.take_projects(host, projects, cx);
        for seat in &new {
            self.follow_worktrees(seat, cx);
        }
    }

    /// Takes `projects` as what `host` lists now, in its order: the window lists them, each one
    /// project with the other hosts' of the same key, and `host` lets go of those it no longer
    /// lists, which leave the window and their space once no host holds them. A new one joins
    /// the space shown, and the window orders them as their spaces do. The project selected
    /// stays selected; with none, the space shown has its own selected.
    pub fn take_projects(&mut self, host: HostId, projects: Vec<Project>, cx: &mut Context<Self>) {
        let selected = self.workspace.project(Win::Main).map(|project| project.key.clone());
        for at in (0..self.workspace.projects.len()).rev() {
            let key = &self.workspace.projects[at].key;
            if !projects.iter().any(|listed| listed.key == *key) {
                let order = settings::get(cx).worktree_order(key).to_vec();
                self.workspace.let_go(at, &host, &order);
            }
        }
        for listed in projects {
            let seat = Seat { host, path: listed.path };
            self.workspace.hold_project(&listed.key, listed.name.into(), seat);
        }
        self.order_projects(selected.as_ref(), cx);
    }

    /// Puts the spaces right after the window's projects changed, and orders the window's as
    /// their spaces do. The main window keeps the project `selected` selected; with none, the
    /// space shown has its own selected.
    pub(crate) fn order_projects(&mut self, selected: Option<&Key>, cx: &mut Context<Self>) {
        let listed = self.workspace_projects();
        settings::update(cx, |settings| settings.reconcile_spaces(&listed));
        let settings = settings::get(cx);
        let place = |key: &Key| {
            (settings.spaces.iter().flat_map(|space| &space.projects))
                .position(|held| held == key)
                .unwrap_or(usize::MAX)
        };
        (self.workspace.projects).sort_by_cached_key(|project| place(&project.key));
        let shown = settings.shown_project();
        let selected = selected.or(shown);
        let selected = selected.and_then(|key| self.workspace.project_index(key));
        self.workspace.select_project(selected);
        self.tell_projects(cx);
        cx.notify();
    }

    /// Tells the app the projects the window holds now (`workspace_service::known_projects`).
    pub(crate) fn tell_projects(&self, cx: &mut Context<Self>) {
        let held = (self.workspace.projects.iter())
            .map(|project| (project.key.clone(), project.name.to_string()))
            .collect();
        workspace_service::hold(held, cx);
    }

    /// Follows the worktrees of the project whose main checkout is `project`, on its host: its
    /// list shown once the host answers, and every change after.
    pub(crate) fn follow_worktrees(&mut self, project: &Seat, cx: &mut Context<Self>) {
        let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
        let Some(session) = workspace.cloned() else {
            return;
        };
        let number = WorktreeRead::number();
        let seat = project.clone();
        let asking = {
            let path = project.path.clone();
            blocking::spawn(cx.background_executor(), move |_| session.follow_worktrees(&path))
        };
        cx.spawn(async move |this, cx| {
            let read = WorktreeRead::of(number, asking.await);
            this.update(cx, |this, cx| this.show_worktrees_on(&seat, read, cx))
                .ok();
        })
        .detach();
    }

    /// The window's projects, by key, in its order.
    pub(crate) fn workspace_projects(&self) -> Vec<Key> {
        (self.workspace.projects.iter())
            .map(|project| project.key.clone())
            .collect()
    }

    /// [`Self::show_worktrees_on`] the project at `path` on this machine, added first as a
    /// stand-in for one its host lists, unless it's there.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn show_worktrees(&mut self, path: &Path, read: WorktreeRead, cx: &mut Context<Self>) {
        let seat = Seat::here(path);
        if self.workspace.project_at(&seat).is_none() {
            let selected = self.workspace.active_project(Win::Main);
            self.workspace.add_stand_in(seat.clone());
            self.workspace.select_project(selected);
        }
        self.show_worktrees_on(&seat, read, cx);
    }

    /// Puts what the host reported for the project whose main checkout is `seat` in the
    /// sidebar, unless the host no longer lists the project, a listing numbered later is already
    /// shown, or the sidebar shows what it lists already: a listing the host sends again changes
    /// nothing, and draws nothing.
    pub fn show_worktrees_on(&mut self, seat: &Seat, read: WorktreeRead, cx: &mut Context<Self>) {
        let Some(project) = self.workspace.project_at(seat) else {
            return;
        };
        let host = seat.host;
        let held = &mut self.workspace.projects[project];
        let Some(part) = held.part_mut(&host) else {
            return;
        };
        if read.number <= part.read {
            return;
        }
        let first = part.read == 0;
        part.read = read.number;
        if !first && shows(held, host, &read) {
            return;
        }
        match read.worktrees {
            Ok(worktrees) => {
                if let Some(part) = held.part_mut(&host) {
                    part.user = read.user.map(SharedString::from);
                }
                self.set_worktrees((project, host), worktrees, cx);
                self.worktrees_listed(cx);
            }
            Err(error) => self.workspace.set_error((project, host), error),
        }
        cx.notify();
    }

    /// Follows the worktrees the hosts list now: the chats learn which checkouts wait for their
    /// containers, what waited on one that runs now is done, the history learns which project
    /// each checkout is of, and the terminals and the chats come back where their checkouts are
    /// listed.
    pub(crate) fn worktrees_listed(&mut self, cx: &mut Context<Self>) {
        self.tell_chats_what_waits(cx);
        self.open_chats_now_running(cx);
        let checkouts: Vec<(WorktreeId, Key)> = (self.workspace.projects.iter())
            .flat_map(|project| {
                let key = &project.key;
                (project.branches.iter()).map(|unit| (unit.id.clone(), key.clone()))
            })
            .collect();
        crate::history::know_checkouts(checkouts, cx);
        self.restore_terminals(cx);
        self.follow_chats(cx);
    }
}

/// Whether `project` shows what `read` lists of its worktrees on `host` already: the same
/// worktrees, each on what it had and moving as it was, under the same user, and no error; or the
/// same error.
fn shows(project: &model::Project, host: HostId, read: &WorktreeRead) -> bool {
    let Some(part) = project.part(&host) else {
        return false;
    };
    match &read.worktrees {
        Ok(worktrees) => {
            part.error.is_none()
                && part.user.as_deref() == read.user.as_deref()
                && part.heard.as_ref().is_some_and(|heard| heard.worktrees == *worktrees)
        }
        Err(error) => part.error.as_deref() == Some(error.as_str()),
    }
}

/// Follows `host`'s projects and Cloud on it through the app's session with its service,
/// `session`, and asks its facts, this machine's own made this build's first (`own`); has the
/// app take them in and follow each project's worktrees.
async fn ask(
    this: &WeakEntity<Shared>,
    host: HostId,
    session: &Arc<Session>,
    own: Option<&OwnWorkspace>,
    cx: &mut AsyncApp,
) -> Asked {
    let asking = {
        let (session, own) = (Arc::clone(session), own.cloned());
        blocking::spawn(cx.background_executor(), move |may| {
            listing(&session, own.as_ref(), may)
        })
    };
    let heard = match asking.await {
        Ok(heard) => heard,
        Err(error) => {
            log::warn!("couldn't list the projects: {error}");
            cx.update(|cx| hosts::heard(cx, &host, Daemon::Workspace, hosts::Heard::Failed));
            return Asked::Unreached;
        }
    };
    let taken = this.update(cx, |this, cx| {
        hosts::heard(cx, &host, Daemon::Workspace, hosts::Heard::Up);
        workspace_service::told_facts(host, heard.facts, cx);
        workspace_service::told_cloud(host, heard.cloud, cx);
        let seats: Vec<Seat> = (heard.projects.iter())
            .map(|project| Seat { host, path: project.path.clone() })
            .collect();
        this.take_projects(host, heard.projects, cx);
        for seat in &seats {
            this.follow_worktrees(seat, cx);
        }
        this.follow_environments_on(host, cx);
    });
    if taken.is_ok() {
        Asked::Heard
    } else {
        Asked::Gone
    }
}

/// The host's projects, followed from now on, its facts, and Cloud on it, followed from now on;
/// its own service made this build's first.
fn listing(
    session: &Session,
    own: Option<&OwnWorkspace>,
    may: Blocking<'_>,
) -> Result<Heard, ClientError> {
    if let Some(own) = own {
        workspace_service::make_current(own, may)?;
    }
    Ok(Heard {
        projects: session.follow_projects()?,
        facts: session.client()?.facts()?,
        cloud: session.follow_cloud()?,
    })
}
