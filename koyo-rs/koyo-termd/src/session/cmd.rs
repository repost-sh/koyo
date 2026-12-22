//! What a session is told to do, and how it answers: a command that asks holds the reply its
//! call waits on (`request::Reply`).

use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use koyo_term_control::{
    Actor, ActorKind, AttachOptions, CloseAfterExit, Control, ErrorCode, Pinned, ProtocolError,
    ScreenRead, SendRequest, Size, StreamRead, TerminalRecord, WaitRequest, Waited,
};

use super::spawning::Launch;
use super::{Ended, Session};
use crate::connection::Client;
use crate::host::Built;
use crate::outbound::Lane;
use crate::request::Reply;

pub enum Cmd {
    /// Shows the terminal in a view of the client's, on `lane`.
    Attach {
        reply: Reply<()>,
        options: AttachOptions,
        lane: Arc<Lane>,
    },
    /// The view on lane `lane` let the terminal go.
    Detached {
        lane: u64,
    },
    /// The client's session ended: its views are detached, and an agent's lease ends.
    ClientGone {
        client_id: u32,
        actor: Actor,
    },
    /// Bytes typed in the view on lane `lane`.
    Input {
        lane: u64,
        bytes: Bytes,
    },
    /// Text pasted in the view on lane `lane`, which the daemon brackets as the program asked.
    Paste {
        lane: u64,
        text: String,
    },
    /// The view on lane `lane` is `size` now.
    Resize {
        lane: u64,
        size: Size,
    },
    /// The view on lane `lane` takes the terminal's size and theme lead.
    Lead {
        lane: u64,
    },
    /// Pins the terminal's cells for every viewer, or unpins it with `None`.
    Pin {
        reply: Reply<(Size, Option<Pinned>)>,
        cells: Option<(u16, u16)>,
    },
    /// Answers once the terminal is as `wait` asks, or its time ran out.
    Wait {
        reply: Reply<Waited>,
        wait: WaitRequest,
    },
    Claim {
        reply: Reply<Control>,
    },
    Release {
        reply: Reply<Control>,
    },
    ReadStream {
        reply: Reply<StreamRead>,
        since: Option<u64>,
        max_bytes: Option<u32>,
    },
    Send {
        reply: Reply<u32>,
        send: SendRequest,
    },
    ReadScreen {
        reply: Reply<ScreenRead>,
    },
    /// Start the program again after it exited, as `launch` starts it, unless it runs again
    /// already: `built`, what it runs, from then on, closed `close_after_exit` once it ends.
    Respawn {
        launch: Launch,
        built: Built,
        close_after_exit: CloseAfterExit,
        reply: Reply<TerminalRecord>,
    },
    Close {
        reply: Reply<()>,
    },
    /// A client's theme changed: the terminal takes it if a view of that client's leads.
    FollowTheme,
    /// The daemon is going down: the thread ends, and the program with it or not, as `Programs`
    /// says.
    Shutdown(Programs),
}

impl Cmd {
    /// Refuses what it asks, saying why; what asks nothing is let go.
    pub fn refuse(self, error: ProtocolError) {
        match self {
            Cmd::Attach { reply, .. } | Cmd::Close { reply } => {
                reply.err(error);
            }
            Cmd::Pin { reply, .. } => reply.err(error),
            Cmd::Claim { reply, .. } | Cmd::Release { reply } => reply.err(error),
            Cmd::ReadStream { reply, .. } => reply.err(error),
            Cmd::Send { reply, .. } => reply.err(error),
            Cmd::ReadScreen { reply } => reply.err(error),
            Cmd::Wait { reply, .. } => reply.err(error),
            Cmd::Respawn { reply, .. } => reply.err(error),
            Cmd::Detached { .. }
            | Cmd::ClientGone { .. }
            | Cmd::Input { .. }
            | Cmd::Paste { .. }
            | Cmd::Resize { .. }
            | Cmd::Lead { .. }
            | Cmd::FollowTheme
            | Cmd::Shutdown(_) => {}
        }
    }
}

/// What a daemon going down does with its terminals' programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Programs {
    /// Ends them: asked to, as the app quitting with its terminals stopped asks.
    End,
    /// Leaves them to their holders, for the daemon started next to take back: stopped by a
    /// signal, as a service manager or a build replacing it stops it.
    Keep,
}

/// A view attached to the terminal: a client's stream showing it.
pub struct Attached {
    pub client: Arc<Client>,
    pub lane: Arc<Lane>,
    pub size: Option<Size>,
    /// Behind by more than the queue allows; waiting to be resumed with a snapshot.
    pub lagging: bool,
}

impl Session {
    pub(super) fn command(&mut self, cmd: Cmd) -> Option<Ended> {
        match cmd {
            Cmd::Attach {
                reply,
                options,
                lane,
            } => self.attach(reply, options, &lane),
            Cmd::Detached { lane } => self.detach(lane),
            Cmd::ClientGone { client_id, actor } => {
                self.detach_client(client_id);
                self.client_gone(&actor);
                self.pin_gone(client_id);
            }
            Cmd::Claim { reply } => match self.claim(&reply.client.actor) {
                Ok(()) => reply.ok(self.record.control.clone()),
                Err(error) => {
                    let action = "tried to take control".to_owned();
                    let actor = reply.client.actor.clone();
                    self.log(&actor, "claim".into(), action, Err(&error));
                    reply.err(error);
                }
            },
            Cmd::Release { reply } => {
                self.release(&reply.client.actor);
                reply.ok(self.record.control.clone());
            }
            Cmd::Input { lane, bytes } => self.input(lane, &bytes),
            Cmd::FollowTheme => self.follow_theme(),
            Cmd::Paste { lane, text } => self.paste(lane, &text),
            Cmd::Resize { lane, size } => self.resize(lane, size),
            Cmd::Lead { lane } => self.take_lead(lane),
            Cmd::Pin { reply, cells } => self.pin(reply, cells),
            Cmd::Wait { reply, wait } => self.wait(reply, &wait),
            Cmd::Respawn {
                launch,
                built,
                close_after_exit,
                reply,
            } => self.respawn(launch, (built, close_after_exit), reply),
            Cmd::ReadStream {
                reply,
                since,
                max_bytes,
            } => self.read_stream(reply, since, max_bytes),
            Cmd::Send { reply, send } => self.send(reply, &send),
            Cmd::ReadScreen { reply } => self.read_screen(reply),
            Cmd::Close { reply } => return self.close(reply),
            Cmd::Shutdown(Programs::End) => {
                self.keep();
                self.end_program();
                return Some(Ended::Shutdown);
            }
            Cmd::Shutdown(Programs::Keep) => {
                self.keep();
                self.pty = None;
                return Some(Ended::Left);
            }
        }
        None
    }
}

impl Session {
    /// Closes the terminal, as the client asks: an agent needs its lease; a person takes
    /// nothing from it. The program is told to go, and killed once the grace period is over.
    fn close(&mut self, reply: Reply<()>) -> Option<Ended> {
        let actor = reply.client.actor.clone();
        if let Err(error) = self.agent_may_act(&actor) {
            let action = "tried to close the terminal".to_owned();
            self.log(&actor, "close".into(), action, Err(&error));
            reply.err(error);
            return None;
        }
        let action = "closed the terminal".to_owned();
        self.log(&actor, "close".into(), action, Ok(()));
        reply.ok(());
        if self.pty.is_none() {
            return Some(self.closed());
        }
        self.hangup();
        self.closing = Some(Instant::now());
        None
    }

    fn read_stream(&self, reply: Reply<StreamRead>, since: Option<u64>, max_bytes: Option<u32>) {
        reply.send(self.ring.stream(since, max_bytes));
    }

    /// Starts the program again as `launch` starts it, unless it runs already, as when two
    /// clients asked for it again at once, the terminal running what's `built` from then on,
    /// closed `close_after_exit` once it ends: either way the terminal is answered as it is then.
    fn respawn(
        &mut self,
        launch: Launch,
        (built, close_after_exit): (Built, CloseAfterExit),
        reply: Reply<TerminalRecord>,
    ) {
        if self.pty.is_none() {
            self.typed.clone_from(&built.typed);
            self.record = built.onto(self.record.clone());
            self.record.close_after_exit = close_after_exit;
            self.record.incarnation += 1;
            if let Err(error) = self.spawn_with(launch) {
                return reply.err(error);
            }
        }
        reply.ok(self.record.clone());
    }

    /// An agent writes under its lease; a person's resize or close takes nothing from it.
    pub(super) fn agent_may_act(&mut self, actor: &Actor) -> Result<(), ProtocolError> {
        if actor.kind == ActorKind::Agent {
            self.may_act(actor)
        } else {
            Ok(())
        }
    }
}

pub(super) fn exited() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Exited,
        "the program has exited; run the terminal again with respawn",
    )
}

#[cfg(test)]
mod tests;
