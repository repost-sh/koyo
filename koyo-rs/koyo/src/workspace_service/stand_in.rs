//! What a test reaches as a host's workspace service: a stand-in that welcomes the client,
//! answers each call as the test says, remembers what it was asked, in order, and sends the
//! host's projects, a followed project's worktrees, Cloud on the host or a followed worktree's
//! environment when the test has it,
//! running no git and keeping nothing; or, for a test that drives what the host does with git,
//! the service itself, served in the test's process over a store of its own, as this machine's
//! (`serve_here`) or a member's (`served_member`).

use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::{App, Entity, TestAppContext};
use koyo_app_control::frame;
use koyo_workspace_control::protocol::{MAX_CLIENT_FRAME, MAX_SERVER_FRAME};
use koyo_workspace_control::{
    Added, Client, ClientFrame, Cloud, Code, Connector, DAEMON_VERSION, Facts, Failure, Followed,
    FollowedEnvironment, Head, Listing, OwnWorkspace, PROTOCOL, Project, Projects, Readiness,
    Request, ServerFrame, Unready, Welcome, Worktree, WorkspaceDir, WorktreeId,
};
use koyo_gateway_control::{DeviceId, GatewayDir, System};
use serde_json::Value;

use crate::hosts::{Hosts, Member};
use crate::place::{HostId, Seat};
use crate::projects::WorktreeRead;
use crate::shell::Shell;
use crate::test_support::scratch;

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
    let root = scratch(&format!("{name}-host"));
    let dir = WorkspaceDir::at(root.join("workspace"));
    let release = env!("CARGO_PKG_VERSION");
    let elsewhere = (
        root.join("t.sock"),
        root.join("a.sock"),
        GatewayDir::at(root.join("gateway")),
    );
    let connect = koyo_workspaced::in_process(&dir, elsewhere, never_run(), release).unwrap();
    let client = Client::over(connect, release);
    for project in projects {
        client.add_project(project).unwrap();
    }
    client.set_worktrees_dir(Some(worktrees)).unwrap();
    let facts = client.facts().unwrap();
    cx.update(|cx| {
        super::told_facts(HostId::This, facts, cx);
        reach_here(client, cx);
    });
}

/// Has `shell` list what this machine's service lists, once, as the window does when it first
/// asks: its projects, each with its worktrees.
pub(crate) fn listed_by_service(shell: &Entity<Shell>, cx: &mut TestAppContext) {
    let client = cx.read(|cx| Hosts::global(cx).this().workspace().cloned());
    let client = client.expect("this machine's service");
    let projects = client.projects().unwrap();
    let reads: Vec<_> = (projects.iter())
        .map(|project| {
            let read = WorktreeRead::of(WorktreeRead::number(), client.worktrees(&project.path));
            (Seat::here(&project.path), read)
        })
        .collect();
    shell.update(cx, |shell, cx| {
        shell.take_projects(HostId::This, projects, cx);
        for (seat, read) in reads {
            shell.show_worktrees_on(&seat, read, cx);
        }
    });
}

/// Has this machine's service be the one `client` reaches, as a stand-in plays it: its own
/// service, which the app would make this build's, is never started.
pub(crate) fn reach_here(client: Client, cx: &mut App) {
    let never = || Command::new("/nonexistent/koyo-workspaced");
    let own = OwnWorkspace::new(WorkspaceDir::at(scratch("never-started-workspace")), never);
    cx.global_mut::<Hosts>().use_own_workspace(Some((own, Arc::new(client))));
}

/// The member `key`, called `name`, whose workspace service is the service itself, served in this
/// process over a store of its own in a scratch folder named after `name`: none of its other
/// services can be reached.
pub(crate) fn served_member(key: DeviceId, name: &str) -> Member {
    let dir = WorkspaceDir::at(scratch(&format!("{name}-member")).join("workspace"));
    let release = env!("CARGO_PKG_VERSION");
    let elsewhere = (
        dir.root().join("t.sock"),
        dir.root().join("a.sock"),
        GatewayDir::at(dir.root().join("gateway")),
    );
    let connect = koyo_workspaced::in_process(&dir, elsewhere, never_run(), release).unwrap();
    Member {
        workspace: Box::new(connect),
        ..Member::unreachable(key, name)
    }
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

fn json(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

/// The project whose main checkout is `path`, its key minted from its folder, as the stand-in
/// names it.
fn project(path: &Path) -> Project {
    Seat::here(path).stand_in_project()
}

/// The projects whose main checkouts are `paths`, in order.
fn projects_of(paths: &[impl AsRef<Path>]) -> Projects {
    Projects {
        projects: paths.iter().map(|path| project(path.as_ref())).collect(),
    }
}

/// How a host that keeps a list of projects answers, as the service does, starting with
/// `projects`: each added by the folder it's given, its only checkout its main one; its home
/// `/home/me`; Cloud on it not ready, as Incus isn't there. Asked to prepare it again, it says
/// nothing of it until the test does (`StandIn::tell_cloud`).
pub(crate) fn keeping(
    projects: &[&Path],
) -> impl Fn(&Request) -> Result<Value, Failure> + Send + Sync + 'static {
    let listed: Vec<PathBuf> = projects.iter().map(|path| path.to_path_buf()).collect();
    let listed = Arc::new(Mutex::new(listed));
    move |request| {
        let mut listed = listed.lock().unwrap();
        Ok(match request {
            Request::ListProjects | Request::FollowProjects => json(projects_of(&listed)),
            Request::AddProject { path } => {
                if !listed.contains(path) {
                    listed.push(path.clone());
                }
                json(Added {
                    project: project(path),
                    worktrees: vec![main_checkout(path)],
                    user: None,
                })
            }
            Request::RemoveProject { project } => {
                listed.retain(|path| path != project);
                Value::Object(serde_json::Map::new())
            }
            Request::FollowWorktrees { project } | Request::ListWorktrees { project } => {
                json(Listing {
                    worktrees: vec![main_checkout(project)],
                    user: None,
                })
            }
            Request::HostFacts => json(Facts {
                home: "/home/me".into(),
                shell: "/bin/zsh".into(),
                data_dir: "/data".into(),
                worktrees_dir: "/work".into(),
                worktrees_dir_chosen: false,
                waits_for_login: false,
                git: Some("2.47.3".into()),
                system: System::Linux,
                cloud: no_incus(),
            }),
            Request::FollowCloud => json(no_incus()),
            Request::PrepareCloud => Value::Object(serde_json::Map::new()),
            other => {
                let refused = format!("not for this stand-in: {other:?}");
                return Err(Failure::new(Code::Invalid, refused));
            }
        })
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

/// How the stand-in answers a call.
type Answer = dyn Fn(&Request) -> Result<Value, Failure> + Send + Sync;

/// The stand-in, and the connections it was given.
pub(crate) struct StandIn {
    asked: Arc<Mutex<Vec<Request>>>,
    /// Each connection's writing end, which the events of what it follows go to.
    writers: Arc<Mutex<Vec<UnixStream>>>,
}

impl StandIn {
    /// A stand-in that answers as `answer` says, and a client of it.
    pub(crate) fn start(
        answer: impl Fn(&Request) -> Result<Value, Failure> + Send + Sync + 'static,
    ) -> (StandIn, Client) {
        let (stand_in, connect) = StandIn::serve(answer);
        (stand_in, Client::over(connect, env!("CARGO_PKG_VERSION")))
    }

    /// A stand-in that answers as `answer` says, and what connects to it: how a member's service
    /// is reached (`hosts::Member::workspace`).
    pub(crate) fn serve(
        answer: impl Fn(&Request) -> Result<Value, Failure> + Send + Sync + 'static,
    ) -> (StandIn, Connector) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let writers = Arc::new(Mutex::new(Vec::new()));
        let answer: Arc<Answer> = Arc::new(answer);
        let (hearing, writing) = (Arc::clone(&asked), Arc::clone(&writers));
        let connect: Connector = Box::new(move || {
            let (client, service) = UnixStream::pair()?;
            writing.lock().unwrap().push(service.try_clone()?);
            let (hearing, answer) = (Arc::clone(&hearing), Arc::clone(&answer));
            std::thread::spawn(move || serve(service, &hearing, &*answer));
            Ok(client)
        });
        (StandIn { asked, writers }, connect)
    }

    /// Every call made of it, in order.
    pub(crate) fn asked(&self) -> Vec<Request> {
        self.asked.lock().unwrap().clone()
    }

    /// Tells every connection a followed project's worktrees changed to `followed`.
    pub(crate) fn tell(&self, followed: Followed) {
        self.send(&ServerFrame::Worktrees(followed));
    }

    /// Tells every connection the host's projects are those whose main checkouts are `paths`
    /// now, as another device added or removed one; what the stand-in answers stays as it was.
    pub(crate) fn tell_projects(&self, paths: &[&Path]) {
        self.send(&ServerFrame::Projects(projects_of(paths)));
    }

    /// Tells every connection Cloud on the host is `cloud` now, as the service tells those that
    /// follow it.
    pub(crate) fn tell_cloud(&self, cloud: Cloud) {
        self.send(&ServerFrame::Cloud(cloud));
    }

    /// Tells every connection a followed worktree's environment is as `followed` says now, as
    /// the service tells those that follow it.
    pub(crate) fn tell_environment(&self, followed: FollowedEnvironment) {
        self.send(&ServerFrame::Environment(Box::new(followed)));
    }

    /// Ends every connection open now, as a service that went away does.
    pub(crate) fn hang_up(&self) {
        for writer in self.writers.lock().unwrap().drain(..) {
            let _ = writer.shutdown(std::net::Shutdown::Both);
        }
    }

    fn send(&self, frame: &ServerFrame) {
        for writer in self.writers.lock().unwrap().iter_mut() {
            let _ = frame::write_frame(writer, frame, MAX_SERVER_FRAME);
        }
    }
}

/// Answers one connection until it ends, or turns to a move's pipe, which the stand-in carries
/// no moves for.
fn serve(stream: UnixStream, asked: &Mutex<Vec<Request>>, answer: &Answer) {
    let mut writer = stream.try_clone().unwrap();
    let mut reader = BufReader::new(stream);
    while let Ok(Some(frame)) = frame::read_frame(&mut reader, MAX_CLIENT_FRAME) {
        let reply = match frame {
            ClientFrame::Hello(_) => ServerFrame::Welcome(Welcome {
                protocol: PROTOCOL,
                release: env!("CARGO_PKG_VERSION").into(),
                daemon: DAEMON_VERSION,
            }),
            ClientFrame::Call { id, request } => {
                asked.lock().unwrap().push(request.clone());
                ServerFrame::answer(id, answer(&request))
            }
            ClientFrame::Pack { .. } | ClientFrame::Join { .. } => return,
        };
        if frame::write_frame(&mut writer, &reply, MAX_SERVER_FRAME).is_err() {
            return;
        }
    }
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
