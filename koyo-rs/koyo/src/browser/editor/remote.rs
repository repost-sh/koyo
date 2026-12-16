//! The Editor of a worktree on another host: its server runs there, started by that host's
//! workspace service while this Mac follows it (`FollowEditor`), the follow being what keeps it
//! running; its workbench is a page of `http://<worktree>.localhost:<port>/`, whose connections
//! the app's listener carries to the host (`tunnel`); and what it's asked to show goes to the host,
//! which keeps it for a workbench that hasn't loaded yet. A follow the host can't be reached for,
//! or that ends with the connection, is followed again once the host can be.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{AsyncApp, Context, EntityId, Task, WeakEntity};
use koyo_workspace_control::{
    ClientError, EditorDown, EditorShow, EditorState, Following, Session, WorktreeId,
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

use super::Opened;
use super::server::Failed;
use super::service::{Editors, Status};
use super::tunnel::{self, Tunnel};
use crate::blocking;
use crate::browser::host::Browsers;
use crate::browser::{Cookie, Workbench};
use crate::hosts::{Hosts, Retry};
use crate::place::{HostId, Seat};

/// A remote worktree's Editor, as one view shows it.
pub struct Remote {
    view: EntityId,
    project: PathBuf,
    worktree: WorktreeId,
    status: Status,
    /// The follow under way, which keeps the server running; dropping it lets go.
    following: Option<Following>,
    _follow: Task<()>,
}

impl Editors {
    /// The view known by `view` shows the Editor of the remote worktree `opened` names: the
    /// browser engine starts unless it runs, and its server is followed.
    pub fn attach_remote(&mut self, opened: &Opened, view: EntityId, cx: &mut Context<Self>) {
        let Opened::On { seat, project, worktree } = opened else {
            return;
        };
        if !cfg!(test) {
            Browsers::global(cx)
                .update(cx, |browsers, cx| browsers.start_if_idle("the Editor", cx));
        }
        let remote = Remote {
            view,
            project: project.clone(),
            worktree: worktree.clone(),
            status: Status::Starting,
            following: None,
            _follow: Task::ready(()),
        };
        self.remotes.insert(seat.clone(), remote);
        self.follow_remote(seat, cx);
    }

    /// The view known by `view` left the remote worktree at `seat`: the follow ends, which lets
    /// the host end its server a minute later, and its page's route goes.
    pub fn detach_remote(&mut self, seat: &Seat, view: EntityId) {
        if self.remotes.get(seat).is_some_and(|remote| remote.view == view)
            && let Some(remote) = self.remotes.remove(seat)
        {
            self.unroute(&remote.worktree);
        }
    }

    /// Where the Editor of the remote worktree at `seat` stands.
    pub fn remote_status(&self, seat: &Seat) -> Status {
        (self.remotes.get(seat)).map_or(Status::Starting, |remote| remote.status.clone())
    }

    /// Follows the Editor of the remote worktree at `seat` again: Try Again.
    pub fn retry_remote(&mut self, seat: &Seat, cx: &mut Context<Self>) {
        self.follow_remote(seat, cx);
    }

    /// Asks the host of the remote worktree `opened` names to show `show` in its Editor: done
    /// once the host has it, or with why not.
    pub fn show_remote(
        &self,
        opened: &Opened,
        show: EditorShow,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), ClientError>> {
        let Opened::On { seat, project, worktree } = opened.clone() else {
            return Task::ready(Ok(()));
        };
        let Some(session) = session_of(&seat.host, cx) else {
            let words = unreached(&seat.host, cx);
            return Task::ready(Err(ClientError::Offline(std::io::Error::other(words))));
        };
        blocking::spawn(cx.background_executor(), move |_| {
            session.client()?.show_in_editor(&project, &worktree, show)
        })
    }

    /// Follows the Editor of the remote worktree at `seat` from now on, in place of a follow
    /// under way: each state it's told becomes its status. While its host can't be reached, and
    /// once the connection ends, the pane says so and it's followed again as soon as the host can
    /// be: as the host comes back, or after a wait that grows.
    fn follow_remote(&mut self, seat: &Seat, cx: &mut Context<Self>) {
        let Some(remote) = self.remotes.get_mut(seat) else {
            return;
        };
        remote.following = None;
        remote.status = Status::Starting;
        let followed = (seat.clone(), remote.project.clone(), remote.worktree.clone());
        let mut retry = Retry::of(&seat.host, cx);
        remote._follow = cx.spawn(async move |this, cx| {
            while follow_once(&this, &followed, cx).await {
                retry.wait(cx).await;
                let shown = this.read_with(cx, |editors, _| editors.remotes.contains_key(&followed.0));
                if !matches!(shown, Ok(true)) {
                    return;
                }
            }
        });
        cx.notify();
    }

    /// The remote worktree at `seat`'s Editor was said to stand at `state`: whether the follow
    /// goes on, which it doesn't once no view shows it.
    fn remote_said(&mut self, seat: &Seat, state: EditorState, cx: &mut Context<Self>) -> bool {
        let host = seat.host;
        let Some(worktree) = self.remotes.get(seat).map(|remote| remote.worktree.clone()) else {
            return false;
        };
        let status = match state {
            EditorState::Starting { waits_for_container } => {
                if waits_for_container { Status::Waiting } else { Status::Starting }
            }
            EditorState::Running { start, secret } => match self.route(&worktree, &host, cx) {
                Ok(port) => Status::Running {
                    start,
                    workbench: workbench(&worktree, (port, &seat.path), secret),
                },
                Err(failed) => Status::Failed(failed.to_string()),
            },
            EditorState::Down(down) => {
                self.unroute(&worktree);
                Status::Failed(down_words(&down, &name_of(&host, cx)))
            }
        };
        self.remote_is(seat, status, cx);
        true
    }

    /// The remote worktree at `seat`'s host can't be reached: its page's route goes, and the pane
    /// says so.
    fn remote_unreached(&mut self, seat: &Seat, cx: &mut Context<Self>) {
        if let Some(worktree) = self.remotes.get(seat).map(|remote| remote.worktree.clone()) {
            self.unroute(&worktree);
        }
        let words = unreached(&seat.host, cx);
        self.remote_is(seat, Status::Unreached(words), cx);
    }

    /// The remote worktree at `seat`'s Editor stands at `status` from now on.
    fn remote_is(&mut self, seat: &Seat, status: Status, cx: &mut Context<Self>) {
        if let Some(remote) = self.remotes.get_mut(seat) {
            remote.status = status;
            cx.notify();
        }
    }

    /// The page connections of the worktree `worktree`'s workbench go to its host, `host`,
    /// through the listener, started now unless it runs: the port it listens on.
    fn route(&mut self, worktree: &WorktreeId, host: &HostId, cx: &Context<Self>) -> Result<u16, Failed> {
        let session = session_of(host, cx).ok_or_else(|| Failed::Other(unreached(host, cx)))?;
        if self.tunnel.is_none() {
            self.tunnel = Some(Tunnel::listen(tunnel::port())?);
        }
        let tunnel = self.tunnel.as_ref().ok_or(Failed::PortTaken(tunnel::port()))?;
        tunnel.route(worktree, session);
        Ok(tunnel.port())
    }

    /// The page connections of the worktree `worktree`'s workbench go nowhere from now on.
    fn unroute(&self, worktree: &WorktreeId) {
        if let Some(tunnel) = &self.tunnel {
            tunnel.unroute(worktree);
        }
    }
}

/// A remote worktree's Editor as one follow names it: its seat, its project there and its id.
type Followed = (Seat, PathBuf, WorktreeId);

/// Follows the Editor `followed` names once, each state it's told its status, until the follow
/// ends: whether to follow it again once its host can be reached, which is so when the host
/// couldn't be reached or the connection ended, and not when the host refused the follow or no
/// view shows the Editor now.
async fn follow_once(this: &WeakEntity<Editors>, followed: &Followed, cx: &mut AsyncApp) -> bool {
    let (seat, project, worktree) = followed;
    let Some(session) = cx.update(|cx| session_of(&seat.host, cx)) else {
        return this.update(cx, |editors, cx| editors.remote_unreached(seat, cx)).is_ok();
    };
    let (project, worktree) = (project.clone(), worktree.clone());
    let (deliver, mut told) = mpsc::unbounded();
    let asked = blocking::spawn(cx.background_executor(), move |_| {
        let deliver = move |state| deliver.unbounded_send(state).is_ok();
        session.client()?.editor_to(&project, &worktree, deliver)
    });
    match asked.await {
        Ok(following) => {
            let kept = this.update(cx, |editors, _| {
                let remote = editors.remotes.get_mut(seat);
                remote.map(|remote| remote.following = Some(following)).is_some()
            });
            if !matches!(kept, Ok(true)) {
                return false;
            }
        }
        Err(error) => {
            let unreached = this.update(cx, |editors, cx| {
                let said = refused(&seat.host, &error, cx);
                let unreached = matches!(said, Status::Unreached(_));
                editors.remote_is(seat, said, cx);
                unreached
            });
            return matches!(unreached, Ok(true));
        }
    }
    while let Some(state) = told.next().await {
        let went_on = this.update(cx, |editors, cx| editors.remote_said(seat, state, cx));
        if !matches!(went_on, Ok(true)) {
            return false;
        }
    }
    this.update(cx, |editors, cx| editors.remote_unreached(seat, cx)).is_ok()
}

/// The workbench of the remote worktree `worktree` at `path` there, served through the listener
/// on `port`, its pages carrying `secret`.
fn workbench(worktree: &WorktreeId, (port, path): (u16, &Path), secret: String) -> Workbench {
    let server = format!("http://{}.localhost:{port}/", worktree.0);
    let folder = path.to_string_lossy();
    Workbench {
        url: format!("{server}?folder={}", utf8_percent_encode(&folder, NON_ALPHANUMERIC)),
        server,
        cookie: Cookie {
            name: koyo_daemon::editor::COOKIE,
            value: secret,
        },
    }
}

/// The app's session with `host`'s workspace service, while it has one.
fn session_of(host: &HostId, cx: &gpui_kit::App) -> Option<Arc<Session>> {
    Hosts::global(cx).get(host).and_then(crate::hosts::Host::workspace).map(Arc::clone)
}

/// `host`'s name, as the Editor's pane says it.
fn name_of(host: &HostId, cx: &gpui_kit::App) -> String {
    (Hosts::global(cx).get(host)).map_or_else(|| "the host".to_owned(), |host| host.name().to_owned())
}

/// What the pane says while `host` can't be reached.
fn unreached(host: &HostId, cx: &gpui_kit::App) -> String {
    format!("Can't reach {}.", name_of(host, cx))
}

/// What the pane says of a follow `host` refused as `error`.
fn refused(host: &HostId, error: &ClientError, cx: &gpui_kit::App) -> Status {
    let name = name_of(host, cx);
    match error {
        ClientError::Behind(behind) => Status::Failed(format!(
            "{name} needs Koyo {} or later to show its Editor. Update it in Settings › Devices.",
            behind.needs
        )),
        ClientError::Offline(_) | ClientError::Closed | ClientError::Timeout => {
            Status::Unreached(format!("Can't reach {name}."))
        }
        ClientError::Down(_) => Status::Unreached(format!("{name}'s workspace service isn't running.")),
        ClientError::Failed(failure) => Status::Failed(failure.message.clone()),
        ClientError::OtherBuild(why) => Status::Failed(why.clone()),
        ClientError::Io(error) => Status::Failed(error.to_string()),
    }
}

/// What the pane says of an Editor down on the host called `name`.
fn down_words(down: &EditorDown, name: &str) -> String {
    match down {
        EditorDown::Missing => format!("{name}'s Koyo has no Editor. Update it in Settings › Devices."),
        EditorDown::Failed(detail) => format!("The Editor couldn't start on {name}: {detail}"),
        EditorDown::Ended => format!("The Editor's server on {name} stopped."),
    }
}

#[cfg(test)]
mod tests;
