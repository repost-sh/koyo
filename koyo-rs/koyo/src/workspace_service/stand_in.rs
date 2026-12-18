//! What a test reaches as a host's workspace service: a stand-in, served as every daemon's
//! service is (`koyo_rpc::serve`), that answers each call as the test says (`answers`),
//! remembers what it was asked, in order, and sends the host's projects, a followed project's
//! worktrees, Cloud on the host, a followed worktree's environment or its Editor's state when the
//! test has it, running no git and keeping nothing (`service`, `editor`); or, for a test that
//! drives what the host does with git, the service itself, served in the test's process over a
//! store of its own, as this machine's (`serve_here`) or a member's (`served_member`).

mod answers;
mod editor;
mod service;

use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::{App, Entity, TestAppContext};
use koyo_gateway_control::{DeviceId, GatewayDir, System};
use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::editor_service_server::EditorServiceServer;
use koyo_proto::workspace::v1::workspace_service_server::WorkspaceServiceServer;
use koyo_rpc::Origin;
use koyo_workspace_control::{
    Added, Cloud, EditorState, Facts, Followed, FollowedEnvironment, Head, Listing, OwnWorkspace,
    Project, Projects, Readiness, Session, Unready, WorkspaceDir, Worktree, WorktreeId,
};
use tonic::service::Routes;

use crate::hosts::{Hosts, Member, over_pipes};
use crate::place::{HostId, Seat};
use crate::projects::WorktreeRead;
use crate::shell::Shell;
use crate::test_support::scratch;

pub(crate) use answers::{Answers, ByWorktree, Call, Of};
use editor::ServedEditor;
use service::{Sender, Served};

/// Has this machine's service be the service itself, served in this process over a store of its
/// own in a scratch folder named after `name`: it lists `projects`, makes new worktrees in
/// `worktrees`, and runs no terminals and reaches no chats. The app knows its facts at once, as
/// once it answered.
pub(crate) fn serve_here(
    name: &str,
    projects: &[&Path],
    worktrees: &Path,
    cx: &mut TestAppContext,
) {
    let session = Session::over(in_process(&scratch(&format!("{name}-host"))), RELEASE);
    let client = session.client().unwrap();
    for project in projects {
        client.add_project(project).unwrap();
    }
    client.set_worktrees_dir(Some(worktrees)).unwrap();
    let facts = client.facts().unwrap();
    cx.update(|cx| {
        super::told_facts(HostId::This, facts, cx);
        reach_here(session, cx);
    });
}

/// Has `shell` list what this machine's service lists, once, as the window does when it first
/// asks: its projects, each with its worktrees.
pub(crate) fn listed_by_service(shell: &Entity<Shell>, cx: &mut TestAppContext) {
    let session = cx.read(|cx| Hosts::global(cx).this().workspace().cloned());
    let client = session.expect("this machine's service").client().unwrap();
    let projects = client.projects().unwrap();
    let reads: Vec<_> = (projects.iter())
        .map(|project| {
            let read = WorktreeRead::of(WorktreeRead::number(), client.worktrees(&project.path));
            (Seat::here(&project.path), read)
        })
        .collect();
    shell.update(cx, |shell, cx| {
        shell.shared.update(cx, |shared, cx| {
            shared.take_projects(HostId::This, projects, cx);
            for (seat, read) in reads {
                shared.show_worktrees_on(&seat, read, cx);
            }
        });
    });
}

/// Has this machine's service be the one `session` is with, as a stand-in plays it: its own
/// service, which the app would make this build's, is never started.
pub(crate) fn reach_here(session: Session, cx: &mut App) {
    let never = || Command::new("/nonexistent/koyo-workspaced");
    let own = OwnWorkspace::new(WorkspaceDir::at(scratch("never-started-workspace")), never);
    cx.global_mut::<Hosts>().use_own_workspace(Some((own, Arc::new(session))));
}

/// The member `key`, called `name`, whose workspace service is the service itself, served in this
/// process over a store of its own in a scratch folder named after `name`: none of its other
/// services can be reached.
pub(crate) fn served_member(key: DeviceId, name: &str) -> Member {
    Member {
        workspace: over_pipes(in_process(&scratch(&format!("{name}-member")))),
        ..Member::unreachable(key, name)
    }
}

/// The release the service served in this process is of, the app's own.
const RELEASE: &str = env!("CARGO_PKG_VERSION");

/// The service itself, served in this process over a store of its own in `root`, which reaches
/// none of the host's other services: what opens a connection to it.
fn in_process(root: &Path) -> impl Fn() -> std::io::Result<UnixStream> + Send + Sync + use<> {
    let dir = WorkspaceDir::at(root.join("workspace"));
    let elsewhere = (
        root.join("t.sock"),
        root.join("a.sock"),
        GatewayDir::at(root.join("gateway")),
    );
    koyo_workspaced::in_process(&dir, elsewhere, never_run(), RELEASE).unwrap()
}

/// The command a service served in this process runs as a move's pipe, which no move to it
/// ever runs: none reaches it.
fn never_run() -> koyo_workspaced::Own {
    koyo_workspaced::Own {
        program: PathBuf::from("/nonexistent/koyo-workspaced"),
        words: Vec::new(),
    }
}

/// The checkout at `path`, its id its folder's, as the stand-in names it.
pub(crate) fn checkout(path: &Path, head: Head, main: bool) -> Worktree {
    Worktree {
        id: WorktreeId(path.display().to_string()),
        path: path.to_owned(),
        head,
        main,
        moves: 0,
        moving: None,
        container: None,
    }
}

/// The main checkout at `path`, on `main`.
pub(crate) fn main_checkout(path: &Path) -> Worktree {
    checkout(path, Head::Branch("main".into()), true)
}

/// The project whose main checkout is `path`, its key minted from its folder, as the stand-in
/// names it.
fn project(path: &Path) -> Project {
    Seat::here(path).stand_in_project()
}

/// The projects whose main checkouts are `paths`, in order.
fn projects_of(paths: &[impl AsRef<Path>]) -> Vec<Project> {
    paths.iter().map(|path| project(path.as_ref())).collect()
}

/// How a host that keeps a list of projects answers, as the service does, starting with
/// `projects`: each added by the folder it's given, its only checkout its main one; its home
/// `/home/me`; Cloud on it not ready, as Incus isn't there. Asked to prepare it again, it says
/// nothing of it until the test does (`StandIn::tell_cloud`).
pub(crate) fn keeping(projects: &[&Path]) -> Answers {
    let listed: Vec<PathBuf> = projects.iter().map(|path| path.to_path_buf()).collect();
    let listed = Arc::new(Mutex::new(listed));
    let (adding, removing) = (Arc::clone(&listed), Arc::clone(&listed));
    Answers {
        projects: Some(Box::new(move || Ok(projects_of(&listed.lock().unwrap())))),
        add_project: Some(Box::new(move |path| {
            let mut listed = adding.lock().unwrap();
            if !listed.iter().any(|listed| listed == path) {
                listed.push(path.to_owned());
            }
            Ok(Added {
                project: project(path),
                worktrees: vec![main_checkout(path)],
                user: None,
            })
        })),
        remove_project: Some(Box::new(move |project| {
            removing.lock().unwrap().retain(|path| path != project);
            Ok(())
        })),
        worktrees: Some(Box::new(|project| {
            Ok(Listing {
                worktrees: vec![main_checkout(project)],
                user: None,
            })
        })),
        facts: Some(Box::new(|| {
            Ok(Facts {
                home: "/home/me".into(),
                shell: "/bin/zsh".into(),
                data_dir: "/data".into(),
                worktrees_dir: "/work".into(),
                worktrees_dir_chosen: false,
                waits_for_login: false,
                git: Some("2.47.3".into()),
                system: System::Linux,
                cloud: no_incus(),
            })
        })),
        cloud: Some(Box::new(|| Ok(no_incus()))),
        prepare_cloud: Some(Box::new(|| Ok(()))),
        ..Answers::default()
    }
}

/// Cloud on a host where Incus isn't installed or isn't running.
fn no_incus() -> Cloud {
    cloud(Readiness::NotReady {
        reason: Unready::NoIncus,
        done: Vec::new(),
        failed: None,
    })
}

/// Cloud on a host that's `readiness`, Incus and Koyo's pool not yet read.
pub(crate) fn cloud(readiness: Readiness) -> Cloud {
    Cloud {
        incus: None,
        pool: None,
        readiness,
    }
}

/// What the stand-in keeps, which its service answers from.
struct State {
    answers: Answers,
    asked: Mutex<Vec<Call>>,
    followers: Mutex<Followers>,
    /// The stand-in's end of every connection made to it, to take them away.
    connections: Mutex<Vec<UnixStream>>,
}

/// What each connection follows, which the test's tells are sent on.
#[derive(Default)]
struct Followers {
    projects: Vec<Sender<pb::FollowProjectsResponse>>,
    worktrees: Vec<(PathBuf, Sender<pb::FollowWorktreesResponse>)>,
    cloud: Vec<Sender<pb::FollowCloudResponse>>,
    environments: Vec<((PathBuf, WorktreeId), Sender<pb::FollowEnvironmentResponse>)>,
    editors: Vec<(WorktreeId, Sender<pb::FollowEditorResponse>)>,
}

/// The stand-in, and the connections it was given.
pub(crate) struct StandIn {
    state: Arc<State>,
}

impl StandIn {
    /// A stand-in that answers as `answers` says, and a session with it.
    pub(crate) fn start(answers: Answers) -> (StandIn, Session) {
        let (stand_in, connect) = StandIn::serve(answers);
        (stand_in, Session::over(connect, env!("CARGO_PKG_VERSION")))
    }

    /// A stand-in that answers as `answers` says, and what connects to it: how a member's
    /// service is reached (`hosts::Member::workspace`).
    pub(crate) fn serve(answers: Answers) -> (StandIn, koyo_term::Connector) {
        let state = Arc::new(State {
            answers,
            asked: Mutex::default(),
            followers: Mutex::default(),
            connections: Mutex::default(),
        });
        let serving = Arc::clone(&state);
        let routes = move |_: &Origin| {
            Routes::new(WorkspaceServiceServer::new(Served(Arc::clone(&serving))))
                .add_service(EditorServiceServer::new(ServedEditor(Arc::clone(&serving))))
        };
        let accepted = koyo_rpc::serve::standing(routes).unwrap();
        let connecting = Arc::clone(&state);
        let connect: koyo_term::Connector = Box::new(move || {
            let (client, service) = UnixStream::pair()?;
            connecting.connections.lock().unwrap().push(service.try_clone()?);
            accepted.hand(service, Origin::Here)?;
            Ok(client)
        });
        (StandIn { state }, connect)
    }

    /// Every call made of it, in order.
    pub(crate) fn asked(&self) -> Vec<Call> {
        self.state.asked.lock().unwrap().clone()
    }

    /// Tells every connection that follows the project `followed` names that its worktrees
    /// changed to what it says.
    pub(crate) fn tell(&self, followed: &Followed) {
        let mut followers = self.state.followers.lock().unwrap();
        followers.worktrees.retain(|(project, follower)| {
            *project != followed.project || told(follower, followed.listing.clone().into())
        });
    }

    /// Tells every connection that follows the host's projects that they're those whose main
    /// checkouts are `paths` now, as another device added or removed one; what the stand-in
    /// answers stays as it was.
    pub(crate) fn tell_projects(&self, paths: &[&Path]) {
        let projects = Projects {
            projects: projects_of(paths),
        };
        let mut followers = self.state.followers.lock().unwrap();
        (followers.projects).retain(|follower| told(follower, projects.clone().into()));
    }

    /// Tells every connection that follows Cloud on the host that it's `cloud` now, as the
    /// service tells those that follow it.
    pub(crate) fn tell_cloud(&self, cloud: Cloud) {
        let cloud = pb::FollowCloudResponse::from(cloud);
        let mut followers = self.state.followers.lock().unwrap();
        (followers.cloud).retain(|follower| told(follower, cloud.clone()));
    }

    /// Tells every connection that follows the worktree `followed` names that its environment is
    /// as it says now, as the service tells those that follow it.
    pub(crate) fn tell_environment(&self, followed: FollowedEnvironment) {
        let of = (followed.project, followed.worktree);
        let environment = pb::FollowEnvironmentResponse::from(followed.environment);
        let mut followers = self.state.followers.lock().unwrap();
        followers.environments.retain(|(following, follower)| {
            *following != of || told(follower, environment.clone())
        });
    }

    /// Tells every connection that follows the Editor of the worktree `worktree` that it stands
    /// at `state` now, as the service tells those that follow it.
    pub(crate) fn tell_editor(&self, worktree: &WorktreeId, state: EditorState) {
        let state = pb::FollowEditorResponse::from(state);
        let mut followers = self.state.followers.lock().unwrap();
        (followers.editors)
            .retain(|(following, follower)| following != worktree || told(follower, state.clone()));
    }

    /// Ends every connection open now, as a service that went away does.
    pub(crate) fn hang_up(&self) {
        for connection in self.state.connections.lock().unwrap().drain(..) {
            let _ = connection.shutdown(std::net::Shutdown::Both);
        }
        *self.state.followers.lock().unwrap() = Followers::default();
    }
}

/// Sends `state` on a follow: whether the follow is still there.
fn told<T>(follower: &Sender<T>, state: T) -> bool {
    follower.unbounded_send(Ok(state)).is_ok()
}

/// Runs the app until `done` says so, as what it waits on comes from threads of its own, failing
/// after a while.
pub(crate) fn until(cx: &mut TestAppContext, what: &str, done: impl Fn(&mut TestAppContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(cx) {
        assert!(Instant::now() < deadline, "gave up waiting: {what}");
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
        std::thread::park_timeout(Duration::from_millis(5));
    }
}
