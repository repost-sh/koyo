//! The Editor of a worktree on another host: its server runs there, started by that host's
//! workspace service while this Mac follows it (`FollowEditor`), the follow being what keeps it
//! running; its workbench is a page of `http://<worktree>.localhost:<port>/`, whose connections
//! the app's listener carries to the host (`tunnel`); and what it's asked to show goes to the host,
//! which keeps it for a workbench that hasn't loaded yet. A follow that ends with the connection
//! is followed again once the host comes back.

use std::path::Path;
use std::sync::Arc;

use gpui_kit::{Context, EntityId, Task};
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
    project: std::path::PathBuf,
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
    /// under way: each state it's told becomes its status; once the connection ends, it's
    /// followed again as soon as the host comes back.
    fn follow_remote(&mut self, seat: &Seat, cx: &mut Context<Self>) {
        let session = session_of(&seat.host, cx);
        let words = unreached(&seat.host, cx);
        let Some(remote) = self.remotes.get_mut(seat) else {
            return;
        };
        remote.following = None;
        remote.status = Status::Starting;
        let (project, worktree) = (remote.project.clone(), remote.worktree.clone());
        let seat = seat.clone();
        let mut retry = Retry::of(&seat.host, cx);
        remote._follow = cx.spawn(async move |this, cx| {
            let Some(session) = session else {
                let _ = this.update(cx, |editors, cx| editors.remote_is(&seat, Status::Unreached(words), cx));
                return;
            };
            let background = cx.background_executor().clone();
            let followed = blocking::spawn(&background, move |_| {
                session.client()?.follow_editor(&project, &worktree)
            })
            .await;
            let states = match followed {
                Ok((states, following)) => {
                    let kept = this.update(cx, |editors, _| {
                        if let Some(remote) = editors.remotes.get_mut(&seat) {
                            remote.following = Some(following);
                        }
                    });
                    if kept.is_err() {
                        return;
                    }
                    states
                }
                Err(error) => {
                    let _ = this.update(cx, |editors, cx| {
                        let status = refused(&seat.host, &error, cx);
                        editors.remote_is(&seat, status, cx);
                    });
                    return;
                }
            };
            loop {
                let next = states.clone();
                let state = blocking::spawn(&background, move |_| next.recv().ok()).await;
                let went_on = this.update(cx, |editors, cx| editors.remote_said(&seat, state, cx));
                if !matches!(went_on, Ok(true)) {
                    break;
                }
            }
            retry.wait(cx).await;
            let _ = this.update(cx, |editors, cx| {
                if editors.remotes.contains_key(&seat) {
                    editors.follow_remote(&seat, cx);
                }
            });
        });
        cx.notify();
    }

    /// The remote worktree at `seat`'s Editor was said to stand at `state`, or its follow ended
    /// with the connection, `None`: whether the follow goes on.
    fn remote_said(&mut self, seat: &Seat, state: Option<EditorState>, cx: &mut Context<Self>) -> bool {
        let host = seat.host;
        let Some(worktree) = self.remotes.get(seat).map(|remote| remote.worktree.clone()) else {
            return false;
        };
        let status = match state {
            None => {
                self.unroute(&worktree);
                let words = unreached(&host, cx);
                self.remote_is(seat, Status::Unreached(words), cx);
                return false;
            }
            Some(EditorState::Starting { waits_for_container }) => {
                if waits_for_container { Status::Waiting } else { Status::Starting }
            }
            Some(EditorState::Running { start, secret }) => {
                match self.route(&worktree, &host, cx) {
                    Ok(port) => Status::Running {
                        start,
                        workbench: workbench(&worktree, (port, &seat.path), secret),
                    },
                    Err(failed) => Status::Failed(failed.to_string()),
                }
            }
            Some(EditorState::Down(down)) => {
                self.unroute(&worktree);
                Status::Failed(down_words(&down, &name_of(&host, cx)))
            }
        };
        self.remote_is(seat, status, cx);
        true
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
mod tests {
    use super::*;

    #[test]
    fn a_remote_workbench_is_its_worktrees_own_localhost_origin_with_its_folder_and_secret() {
        let worktree = WorktreeId("01a27b8e-c4ee-76e8-bbc0-bd32b364befa".into());
        let made = workbench(&worktree, (6284, Path::new("/var/lib/koyo/work/app")), "5ec2e7".into());
        assert_eq!(made.server, "http://01a27b8e-c4ee-76e8-bbc0-bd32b364befa.localhost:6284/");
        assert_eq!(made.url, format!("{}?folder=%2Fvar%2Flib%2Fkoyo%2Fwork%2Fapp", made.server));
        assert_eq!(made.cookie.value, "5ec2e7");
    }

    #[test]
    fn an_editor_down_on_a_host_says_why_in_the_hosts_name() {
        let said = [
            down_words(&EditorDown::Missing, "vmi"),
            down_words(&EditorDown::Failed("it broke".into()), "vmi"),
            down_words(&EditorDown::Ended, "vmi"),
        ];
        assert_eq!(said, [
            "vmi's Koyo has no Editor. Update it in Settings › Devices.",
            "The Editor couldn't start on vmi: it broke",
            "The Editor's server on vmi stopped.",
        ]);
    }
}
