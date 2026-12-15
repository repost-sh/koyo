//! The Editor as the app keeps it: the one server every worktree's workbench is served by,
//! started when the first Editor's view is made and ended once no Editor has been open for a
//! while or the app quits; and each view's session, which is its workbench's link once the
//! companion extension there has said hello, and what it's told while it has none. What comes up
//! the links and from the server's process is heard on the main thread, one event at a time. A
//! remote worktree's Editor runs on its host instead (`remote`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui_kit::{App, AppContext as _, Context, Entity, EntityId, Global, Task};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

use super::link::{self, Event, Listener, Sink};
use super::remote::Remote;
use super::tunnel::Tunnel;
use super::server::{self, Failed, Launch, Started};
use koyo_daemon::editor::wire::Tell;
use crate::blocking::{self, Blocking};
use crate::browser::host::Browsers;
use crate::browser::{Cookie, Workbench};
use crate::place::Seat;
use crate::settings;

/// How long the server stays warm after the last Editor closes, so reopening one skips a cold
/// start.
const IDLE_STOP: Duration = Duration::from_secs(60);

/// Where the server stands.
enum Server {
    Idle,
    Starting,
    Running(Running),
    Failed(Failed),
}

/// A server that runs, and the link its workbenches reach Koyo by, listened on as long as it
/// runs.
struct Running {
    server: Started,
    link: Listener,
}

impl Running {
    /// Ends the server and everything it started, then stops listening on its link.
    fn end(self, may: Blocking<'_>) {
        self.server.process.stop(may);
        self.link.close(may);
    }
}

/// Where the server stands, as a view shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Starting,
    /// A remote worktree's server waits for the worktree's container to run.
    Waiting,
    /// It runs, since the start of this number, a view's page being of one start, and serves
    /// the workbench on the folder asked about.
    Running { start: u64, workbench: Workbench },
    Failed(String),
    /// A remote worktree's host can't be reached, as these words say: it's followed again once it
    /// comes back.
    Unreached(String),
}

/// One view's workbench.
struct Session {
    /// The view, which the session is told apart by when a view on the same folder replaced it.
    view: EntityId,
    /// Its link, by number, and where what it's told goes, once its extension said hello.
    link: Option<(u64, Sender<Tell>)>,
    /// What it's told once it's linked.
    queued: Vec<Tell>,
}

pub struct Editors {
    server: Server,
    /// How many times the server was started or stopped: what a start that ends later, or a
    /// server that ends, is told apart by.
    starts: u64,
    sink: Sink,
    /// Each view's session, by the folder its workbench opens.
    sessions: HashMap<PathBuf, Session>,
    /// Ends the server once no Editor has been open for [`IDLE_STOP`].
    idle_stop: Option<Task<()>>,
    /// The previous server still stopping in the background, waited on before starting another.
    stopping: Option<oneshot::Receiver<()>>,
    /// Each remote worktree's Editor, by where the worktree is (`remote`).
    pub(super) remotes: HashMap<Seat, Remote>,
    /// The listener remote workbenches' connections come to, once one runs (`tunnel`).
    pub(super) tunnel: Option<Tunnel>,
    _events: Task<()>,
}

struct GlobalEditors(Entity<Editors>);

impl Global for GlobalEditors {}

impl Editors {
    /// The app's Editors, made on first use. The server goes with the app.
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(global) = cx.try_global::<GlobalEditors>() {
            return global.0.clone();
        }
        let (sink, mut events) = mpsc::unbounded();
        let editors = cx.new(|cx| {
            let heard = cx.spawn(async move |this, cx| {
                while let Some(event) = events.next().await {
                    if this.update(cx, |this: &mut Self, cx| this.heard(event, cx)).is_err() {
                        return;
                    }
                }
            });
            Self {
                server: Server::Idle,
                starts: 0,
                sink,
                sessions: HashMap::new(),
                idle_stop: None,
                stopping: None,
                remotes: HashMap::new(),
                tunnel: None,
                _events: heard,
            }
        });
        let quitting = editors.downgrade();
        blocking::on_quit(cx, move |may, cx| {
            if let Ok(Some(running)) = quitting.update(cx, |editors, _| editors.end()) {
                running.end(may);
            }
        });
        cx.set_global(GlobalEditors(editors.clone()));
        editors
    }

    /// Pre-starts the server and browser engine when a restored window already holds an Editor
    /// tab; if no Editor opens within [`IDLE_STOP`], the server stops again.
    pub fn warm(&mut self, cx: &mut Context<Self>) {
        if !cfg!(test) {
            Browsers::global(cx)
                .update(cx, |browsers, cx| browsers.start_if_idle("the Editor", cx));
        }
        if matches!(self.server, Server::Idle) {
            self.start(cx);
            self.schedule_stop(cx);
        }
    }

    /// A view joins, for the workbench on `folder`: the server and the browser engine start in
    /// parallel unless they run.
    pub fn attach(&mut self, folder: &Path, view: EntityId, cx: &mut Context<Self>) {
        self.idle_stop = None;
        let session = Session {
            view,
            link: None,
            queued: Vec::new(),
        };
        self.sessions.insert(folder.to_owned(), session);
        if !cfg!(test) {
            Browsers::global(cx)
                .update(cx, |browsers, cx| browsers.start_if_idle("the Editor", cx));
        }
        if matches!(self.server, Server::Idle) {
            self.start(cx);
        }
    }

    /// The view known by `view` left: its session goes, and once the last one is gone for
    /// [`IDLE_STOP`] the server stops. A folder another view has taken since stays that view's.
    pub fn detach(&mut self, folder: &Path, view: EntityId, cx: &mut Context<Self>) {
        let session = self.sessions.get(folder);
        if session.map(|session| session.view) != Some(view) {
            return;
        }
        self.sessions.remove(folder);
        if self.sessions.is_empty() {
            if matches!(self.server, Server::Failed(_)) {
                self.stop(cx);
            } else {
                self.schedule_stop(cx);
            }
        }
    }

    /// Stops the server after [`IDLE_STOP`] if no Editor has opened meanwhile.
    fn schedule_stop(&mut self, cx: &mut Context<Self>) {
        self.idle_stop = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(IDLE_STOP).await;
            let _ = this.update(cx, |this, cx| {
                this.idle_stop = None;
                if this.sessions.is_empty() {
                    this.stop(cx);
                }
            });
        }));
    }

    /// Where the server stands for the view on `folder`: while it runs, with the workbench on
    /// that folder, as a page loads it.
    pub fn status(&self, folder: &Path) -> Status {
        match &self.server {
            Server::Idle | Server::Starting => Status::Starting,
            Server::Running(running) => Status::Running {
                start: self.starts,
                workbench: workbench(&running.server, folder),
            },
            Server::Failed(failed) => Status::Failed(failed.to_string()),
        }
    }

    /// Whether the workbench on `folder` waits to be told something, having no link yet.
    pub fn has_queued(&self, folder: &Path) -> bool {
        (self.sessions.get(folder)).is_some_and(|session| !session.queued.is_empty())
    }

    /// Tells the workbench on `folder`: at once when it's linked, else once it is.
    pub fn tell(&mut self, folder: &Path, tell: Tell) {
        let Some(session) = self.sessions.get_mut(folder) else {
            return;
        };
        match &session.link {
            Some((_, link)) => drop(link.send(tell)),
            None => session.queued.push(tell),
        }
    }

    /// Starts the server again after it failed.
    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if matches!(self.server, Server::Failed(_)) {
            self.start(cx);
        }
    }

    /// Starts the server and its link off the main thread, after any earlier stop finishes.
    fn start(&mut self, cx: &mut Context<Self>) {
        self.idle_stop = None;
        self.starts += 1;
        let mine = self.starts;
        self.server = Server::Starting;
        let previous = self.stopping.take();
        let sink = self.sink.clone();
        cx.spawn(async move |this, cx| {
            if let Some(previous) = previous {
                let _ = previous.await;
            }
            let started = blocking::spawn(cx.background_executor(), move |may| {
                launch((mine, sink), may)
            })
            .await;
            let _ = this.update(cx, |this, cx| this.started(mine, started, cx));
        })
        .detach();
        cx.notify();
    }

    /// Start `mine` ended: its server is the one that runs, unless the last view left
    /// meanwhile, when it's ended at once.
    fn started(&mut self, mine: u64, started: Result<Running, Failed>, cx: &mut Context<Self>) {
        let current = self.starts == mine;
        match started {
            Ok(running) if current => {
                log::info!("the Editor's server runs");
                self.server = Server::Running(running);
            }
            Ok(running) => self.end_in_background(running, cx),
            Err(failed) if current => {
                log::warn!("the Editor's server didn't start: {failed}");
                self.server = Server::Failed(failed);
            }
            Err(_) => {}
        }
        cx.notify();
    }

    /// Ends the server, the last view gone.
    fn stop(&mut self, cx: &mut Context<Self>) {
        self.idle_stop = None;
        self.starts += 1;
        if matches!(self.server, Server::Running(_)) {
            log::info!("ending the Editor's server: no Editor is open");
        }
        self.replace(Server::Idle, cx);
        cx.notify();
    }

    /// The running server and its link, for the app to end as it quits.
    fn end(&mut self) -> Option<Running> {
        self.idle_stop = None;
        self.starts += 1;
        match std::mem::replace(&mut self.server, Server::Idle) {
            Server::Running(running) => Some(running),
            Server::Idle | Server::Starting | Server::Failed(_) => None,
        }
    }

    /// Replaces the server with `now`, ending one that ran off the main thread.
    fn replace(&mut self, now: Server, cx: &mut Context<Self>) {
        if let Server::Running(running) = std::mem::replace(&mut self.server, now) {
            self.end_in_background(running, cx);
        }
    }

    /// Ends `running` off the main thread, recording the channel the next start waits on.
    fn end_in_background(&mut self, running: Running, cx: &mut Context<Self>) {
        let (done, stopped) = oneshot::channel();
        blocking::spawn(cx.background_executor(), move |may| {
            running.end(may);
            let _ = done.send(());
        })
        .detach();
        self.stopping = Some(stopped);
    }

    fn heard(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Linked { link, folder, tell } => self.linked(link, &folder, tell),
            Event::Closed { link } => {
                if let Some(session) = self.session_of(link) {
                    session.link = None;
                }
            }
            Event::Exited { start } => self.exited(start, cx),
        }
    }

    /// A workbench said hello: it's the session's of the view on its folder, told what
    /// waited for it. One on a folder no view shows is let go.
    fn linked(&mut self, link: u64, folder: &Path, tell: Sender<Tell>) {
        let Some(session) = self.sessions.get_mut(folder) else {
            log::info!("a workbench linked on {}, which no Editor shows", folder.display());
            return;
        };
        for queued in session.queued.drain(..) {
            let _ = tell.send(queued);
        }
        session.link = Some((link, tell));
    }

    /// The session whose workbench is linked as `link`.
    fn session_of(&mut self, link: u64) -> Option<&mut Session> {
        (self.sessions.values_mut())
            .find(|session| session.link.as_ref().is_some_and(|(of, _)| *of == link))
    }

    /// The server of start `start` ended: if it's the one that ran, the Editors say so, and
    /// what it started goes with it.
    fn exited(&mut self, start: u64, cx: &mut Context<Self>) {
        if start != self.starts || !matches!(self.server, Server::Running(_)) {
            return;
        }
        log::warn!("the Editor's server stopped");
        self.replace(Server::Failed(Failed::Other("its server stopped.".into())), cx);
        cx.notify();
    }
}

/// The workbench on `folder` that `server` serves, as a page loads it.
fn workbench(server: &Started, folder: &Path) -> Workbench {
    let address = server::address(server.port);
    let folder = folder.to_string_lossy();
    Workbench {
        url: format!("{address}?folder={}", utf8_percent_encode(&folder, NON_ALPHANUMERIC)),
        server: address,
        cookie: Cookie {
            name: koyo_daemon::editor::COOKIE,
            value: server.secret.clone(),
        },
    }
}

/// Starts the server of this build for start `start`, with its data in Koyo's, once its link
/// listens: both, once the server listens too.
fn launch(start: (u64, Sink), may: Blocking<'_>) -> Result<Running, Failed> {
    let tree = server::tree(may).ok_or(Failed::Missing)?;
    let dir = (settings::data_dir().map(|data| data.join("editor")))
        .ok_or_else(|| Failed::Other("Koyo has no folder for its data.".into()))?;
    let launch = Launch {
        tree,
        dir,
        port: server::port(),
    };
    server::folder(&launch.dir, may)?;
    let socket = launch.dir.join("link.sock");
    let link = link::listen(&socket, koyo_daemon::editor::node_in(&launch.tree), start.1.clone(), may)?;
    match server::start(&launch, &socket, start, may) {
        Ok(server) => Ok(Running { server, link }),
        Err(failed) => {
            link.close(may);
            Err(failed)
        }
    }
}

#[cfg(test)]
mod tests;
