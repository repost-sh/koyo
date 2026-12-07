//! The window's projects as their host lists them, and each project's worktrees as the host
//! follows them (`docs/remote.md` 7.2): asked of the host's workspace service off the main thread
//! as the window opens and followed from then on, a project added or removed there by any device
//! coming or going by itself, and asked again once the service's connection ended, each wait
//! longer while it can't be reached. How each attempt went is told to the hosts registry, which
//! says how the host's link stands (`docs/remote.md` 10.5). Until the host answers, nothing of its
//! projects goes: their spaces and their tabs are kept as they were (`workspace_service::Heard`).

#[cfg(any(test, feature = "visual-check"))]
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures::StreamExt as _;
use gpui_kit::{AsyncApp, Context, SharedString, WeakEntity};
use koyo_gateway_control::Service;
use koyo_git::Worktree;
use koyo_workspace_control::{Client, ClientError, Facts, Listing, Notice, OwnWorkspace};

use crate::blocking::{self, Blocking};
use crate::hosts::{self, Host, Hosts};
use crate::model::Project;
use crate::place::{HostId, WorktreeId};
use crate::settings;
use crate::shell::Shell;
use crate::workspace_service::{self, wire};

/// How long after the service's connection ended, or the service couldn't be reached, it's asked
/// again; each wait doubles, to the longest.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// What the host listed as a project's worktrees, numbered in the order the listings were asked
/// for or heard, so an older one arriving late is ignored.
pub struct WorktreeRead {
    number: u64,
    worktrees: Result<Vec<Worktree>, String>,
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
/// would: what a test or a visual check feeds the window, which reaches no service.
#[cfg(any(test, feature = "visual-check"))]
pub fn read_worktrees(path: &Path) -> WorktreeRead {
    let number = WorktreeRead::number();
    let repo = koyo_git::Repo::open(path);
    WorktreeRead {
        number,
        user: repo.as_ref().ok().and_then(koyo_git::Repo::user_branch_prefix),
        worktrees: repo
            .and_then(|repo| repo.worktrees())
            .map_err(|error| error.message),
    }
}

/// What the host said as the window first asked: its projects, by their main checkouts in its
/// order, and its facts.
struct Heard {
    projects: Vec<koyo_workspace_control::Project>,
    facts: Facts,
}

/// How asking the host went.
enum Asked {
    Heard,
    Unreached,
    /// The window is gone.
    Gone,
}

impl Shell {
    /// Has the window follow this machine's projects for as long as it's open.
    pub(crate) fn follow_projects(&mut self, cx: &mut Context<Self>) {
        self.follow_projects_on(HostId::This, cx);
    }

    /// Has the window follow `host`'s projects while the host is known: their list and each
    /// project's worktrees followed from now on, and all asked for again once the service's
    /// connection ends, each wait longer while it can't be reached. With no service to reach, as
    /// in a test, nothing is asked.
    pub(crate) fn follow_projects_on(&mut self, host: HostId, cx: &mut Context<Self>) {
        let Some(client) = Hosts::global(cx).get(&host).and_then(Host::workspace).cloned() else {
            return;
        };
        let Some(mut notices) = workspace_service::notices(&client) else {
            return;
        };
        let own = (host.is_this())
            .then(|| Hosts::global(cx).own_workspace().cloned())
            .flatten();
        let following = cx.spawn(async move |this, cx| {
            let mut wait = Duration::ZERO;
            loop {
                cx.background_executor().timer(wait).await;
                match ask(&this, host, &client, own.as_ref(), cx).await {
                    Asked::Gone => return,
                    Asked::Unreached => {
                        wait = (wait * 2).clamp(FIRST_WAIT, LONGEST_WAIT);
                        continue;
                    }
                    Asked::Heard => wait = FIRST_WAIT,
                }
                loop {
                    let taken = match notices.next().await {
                        Some(Notice::Projects(projects)) => {
                            let projects = super::listed_on(host, projects);
                            this.update(cx, |this, cx| this.hear_projects(host, projects, cx))
                        }
                        Some(Notice::Worktrees(followed)) => {
                            let read = WorktreeRead::of(
                                WorktreeRead::number(),
                                Ok(Listing {
                                    worktrees: followed.worktrees,
                                    user: followed.user,
                                }),
                            );
                            let id = WorktreeId {
                                host,
                                path: followed.project,
                            };
                            this.update(cx, |this, cx| this.show_worktrees_on(&id, read, cx))
                        }
                        Some(Notice::Disconnected) => {
                            cx.update(|cx| {
                                hosts::heard(cx, &host, Service::Workspace, hosts::Heard::Ended);
                            });
                            break;
                        }
                        None => return,
                    };
                    if taken.is_err() {
                        return;
                    }
                }
            }
        });
        self.projects_followed.insert(host, following);
    }

    /// Stops following the projects of the hosts no longer known, and follows those of a member
    /// new to the window (`Shell::follow_hosts`).
    pub(crate) fn follow_hosts_projects(&mut self, known: &[HostId], cx: &mut Context<Self>) {
        self.projects_followed.retain(|host, _| host.is_this() || known.contains(host));
        for host in known.iter().filter(|host| !host.is_this()) {
            if !self.projects_followed.contains_key(host) {
                self.follow_projects_on(*host, cx);
            }
        }
    }

    /// Takes `projects` as what `host` lists now, as its service said when a project was added
    /// or removed there, by any device: as a relist takes them (`take_projects`), and one new to
    /// the window has its worktrees followed.
    fn hear_projects(&mut self, host: HostId, projects: Vec<WorktreeId>, cx: &mut Context<Self>) {
        let new: Vec<WorktreeId> = (projects.iter())
            .filter(|project| self.workspace.project_index(project).is_none())
            .cloned()
            .collect();
        self.take_projects(host, projects, cx);
        for project in &new {
            self.follow_worktrees(project, cx);
        }
    }

    /// Takes `projects` as what `host` lists now, in its order: the window lists them, a project
    /// of `host`'s it no longer lists leaves the window and its space, a new one joins the space
    /// shown, and the window orders them as their spaces do. The project selected stays selected;
    /// with none, the space shown has its own selected.
    pub fn take_projects(&mut self, host: HostId, projects: Vec<WorktreeId>, cx: &mut Context<Self>) {
        workspace_service::hear(host, projects.clone(), cx);
        let selected = self.workspace.project().map(|project| project.id.clone());
        let gone: Vec<usize> = (self.workspace.projects.iter().enumerate())
            .filter(|(_, project)| project.id.host == host && !projects.contains(&project.id))
            .map(|(at, _)| at)
            .collect();
        for at in gone.into_iter().rev() {
            self.workspace.remove_project(at);
        }
        for project in projects {
            if self.workspace.project_index(&project).is_none() {
                self.workspace.add_project(project);
            }
        }
        let listed = self.workspace_projects();
        let heard = workspace_service::heard(cx);
        settings::update(cx, |settings| settings.reconcile_spaces(&listed, &heard));
        let settings = settings::get(cx);
        let place = |id: &WorktreeId| {
            (settings.spaces.iter().flat_map(|space| &space.projects))
                .position(|held| held == id)
                .unwrap_or(usize::MAX)
        };
        (self.workspace.projects).sort_by_cached_key(|project| place(&project.id));
        let shown = settings.shown_project();
        let selected = selected.as_ref().or(shown);
        let selected = selected.and_then(|id| self.workspace.project_index(id));
        self.workspace.select_project(selected);
        cx.notify();
    }

    /// Follows the worktrees of the project whose main checkout is `project`: its list shown
    /// once the host answers, and every change after.
    pub(crate) fn follow_worktrees(&mut self, project: &WorktreeId, cx: &mut Context<Self>) {
        let workspace = Hosts::global(cx).get(&project.host).and_then(Host::workspace);
        let Some(client) = workspace.cloned() else {
            return;
        };
        let number = WorktreeRead::number();
        let id = project.clone();
        let asking = {
            let path = project.path.clone();
            blocking::spawn(cx.background_executor(), move |_| client.follow(&path))
        };
        cx.spawn(async move |this, cx| {
            let read = WorktreeRead::of(number, asking.await);
            this.update(cx, |this, cx| this.show_worktrees_on(&id, read, cx))
                .ok();
        })
        .detach();
    }

    /// The main checkouts of the window's projects, in its order.
    pub(crate) fn workspace_projects(&self) -> Vec<WorktreeId> {
        (self.workspace.projects.iter())
            .map(|project| project.id.clone())
            .collect()
    }

    /// [`Self::show_worktrees_on`] the project at `path` on this machine.
    #[cfg(any(test, feature = "visual-check"))]
    pub fn show_worktrees(&mut self, path: &Path, read: WorktreeRead, cx: &mut Context<Self>) {
        self.show_worktrees_on(&WorktreeId::here(path), read, cx);
    }

    /// Puts what the host reported for the project whose main checkout is `id` in the sidebar,
    /// unless the project was removed meanwhile, a listing numbered later is already shown, or
    /// the sidebar shows what it lists already: a listing the host sends again changes nothing,
    /// and draws nothing.
    pub fn show_worktrees_on(&mut self, id: &WorktreeId, read: WorktreeRead, cx: &mut Context<Self>) {
        let Some(project) = self.workspace.project_index(id) else {
            return;
        };
        let held = &mut self.workspace.projects[project];
        if read.number <= held.read {
            return;
        }
        let first = held.read == 0;
        held.read = read.number;
        if !first && shows(held, &read) {
            return;
        }
        match read.worktrees {
            Ok(worktrees) => {
                self.workspace.projects[project].user = read.user.map(SharedString::from);
                self.set_worktrees(project, worktrees, cx);
                let checkouts: Vec<(WorktreeId, WorktreeId)> = (self.workspace.projects.iter())
                    .flat_map(|project| {
                        let main = &project.id;
                        (project.branches.iter()).map(|unit| (unit.id(), main.clone()))
                    })
                    .collect();
                crate::history::know_checkouts(checkouts, cx);
                self.restore_window(cx);
                self.restore_terminals(cx);
                self.follow_chats(cx);
            }
            Err(error) => self.workspace.set_error(project, error),
        }
        cx.notify();
    }
}

/// Whether `project` shows what `read` lists already: the same checkouts, each on what it had,
/// under the same user, and no error; or the same error.
fn shows(project: &Project, read: &WorktreeRead) -> bool {
    match &read.worktrees {
        Ok(worktrees) => {
            project.error.is_none()
                && project.user.as_deref() == read.user.as_deref()
                && project.branches.len() == worktrees.len()
                && (worktrees.iter())
                    .all(|worktree| project.branches.iter().any(|unit| unit.worktree == *worktree))
        }
        Err(error) => project.error.as_deref() == Some(error.as_str()),
    }
}

/// Follows `host`'s projects through its service, which `client` reaches, and asks its facts,
/// this machine's own made this build's first (`own`); has the window take them in and follow
/// each project's worktrees.
async fn ask(
    this: &WeakEntity<Shell>,
    host: HostId,
    client: &Arc<Client>,
    own: Option<&OwnWorkspace>,
    cx: &mut AsyncApp,
) -> Asked {
    let asking = {
        let (client, own) = (Arc::clone(client), own.cloned());
        blocking::spawn(cx.background_executor(), move |may| {
            listing(&client, own.as_ref(), may)
        })
    };
    let heard = match asking.await {
        Ok(heard) => heard,
        Err(error) => {
            log::warn!("couldn't list the projects: {error}");
            cx.update(|cx| hosts::heard(cx, &host, Service::Workspace, hosts::Heard::Failed));
            return Asked::Unreached;
        }
    };
    let taken = this.update(cx, |this, cx| {
        hosts::heard(cx, &host, Service::Workspace, hosts::Heard::Up);
        workspace_service::told_facts(host, heard.facts, cx);
        let projects = super::listed_on(host, heard.projects);
        this.take_projects(host, projects.clone(), cx);
        for project in &projects {
            this.follow_worktrees(project, cx);
        }
    });
    if taken.is_ok() {
        Asked::Heard
    } else {
        Asked::Gone
    }
}

/// The host's projects, followed from now on, and its facts, its own service made this build's
/// first.
fn listing(
    client: &Client,
    own: Option<&OwnWorkspace>,
    may: Blocking<'_>,
) -> Result<Heard, ClientError> {
    if let Some(own) = own {
        workspace_service::make_current(client, own, may)?;
    }
    Ok(Heard {
        projects: client.follow_projects()?,
        facts: client.facts()?,
    })
}
