//! What a session is told to do, and how it answers: a command that asks holds the reply its
//! call waits on (`request::Reply`).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use koyo_term_control::{
    Actor, ActorKind, AttachMode, CliChat, Control, ErrorCode, EventKind, Pinned, ProtocolError,
    ScreenRead, SendRequest, Signal, Size, StreamRead,
};

use super::spawning::Launch;
use super::{CLOSE_GRACE, Ended, Session};
use crate::connection::Client;
use crate::outbound::Lane;
use crate::request::{Opened, Reply};

pub enum Cmd {
    /// Shows the terminal in a view of the client's, on `lane`.
    Attach {
        reply: Reply<()>,
        size: Option<Size>,
        mode: AttachMode,
        since_offset: Option<u64>,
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
    Rename {
        reply: Reply<()>,
        name: Option<String>,
        title: Option<String>,
        labels: Option<BTreeSet<String>>,
    },
    Signal {
        reply: Reply<()>,
        signal: Signal,
    },
    Claim {
        reply: Reply<Control>,
        takeover: bool,
        reason: Option<String>,
    },
    Release {
        reply: Reply<Control>,
    },
    Renew {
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
    /// already: `runs`, its command and the chat it runs, if any, from then on.
    Respawn {
        launch: Launch,
        runs: (Vec<String>, Option<CliChat>),
        reply: Reply<Opened>,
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
    pub mode: AttachMode,
    pub size: Option<Size>,
    /// Behind by more than the queue allows; waiting to be resumed with a snapshot.
    pub lagging: bool,
    /// When it attached, and when it last typed, by the session's stamps (`lead.rs`).
    pub since: u64,
    pub typed: Option<u64>,
}

impl Session {
    pub(super) fn command(&mut self, cmd: Cmd) -> Option<Ended> {
        match cmd {
            Cmd::Attach {
                reply,
                size,
                mode,
                since_offset,
                lane,
            } => self.attach(reply, (size, mode, since_offset), &lane),
            Cmd::Detached { lane } => self.detach(lane),
            Cmd::ClientGone { client_id, actor } => {
                self.detach_client(client_id);
                self.client_gone(&actor);
                self.pin_gone(client_id);
            }
            Cmd::Claim {
                reply,
                takeover,
                reason,
            } => match self.claim(&reply.client.actor, takeover, reason) {
                Ok(()) => reply.ok(self.record.control.clone()),
                Err(error) => {
                    let command = if takeover {
                        "claim --takeover"
                    } else {
                        "claim"
                    };
                    let action = "tried to take control".to_owned();
                    let actor = reply.client.actor.clone();
                    self.log(&actor, command.into(), action, Err(&error));
                    reply.err(error);
                }
            },
            Cmd::Release { reply } => {
                self.release(&reply.client.actor);
                reply.ok(self.record.control.clone());
            }
            Cmd::Renew { reply } => {
                self.expire_lease();
                let renewed = self.renew(&reply.client.actor);
                reply.send(renewed.map(|()| self.record.control.clone()));
            }
            Cmd::Input { lane, bytes } => self.input(lane, &bytes),
            Cmd::FollowTheme => self.follow_theme(),
            Cmd::Paste { lane, text } => self.paste(lane, &text),
            Cmd::Resize { lane, size } => self.resize(lane, size),
            Cmd::Lead { lane } => self.take_lead(lane),
            Cmd::Pin { reply, cells } => self.pin(reply, cells),
            Cmd::Rename {
                reply,
                name,
                title,
                labels,
            } => self.rename(reply, name, title, labels),
            Cmd::Signal { reply, signal } => self.signal(reply, signal),
            Cmd::Respawn {
                launch,
                runs,
                reply,
            } => self.respawn(launch, runs, reply),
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
                self.end_program(CLOSE_GRACE);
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
            return Some(Ended::Closed);
        }
        self.hangup();
        self.closing = Some(Instant::now());
        None
    }

    fn rename(
        &mut self,
        reply: Reply<()>,
        name: Option<String>,
        title: Option<String>,
        labels: Option<BTreeSet<String>>,
    ) {
        if let Some(name) = name {
            self.record.give_name(name);
        }
        if let Some(title) = title {
            self.record.title = Some(title);
        }
        if let Some(labels) = labels {
            self.record.labels = labels;
        }
        self.publish(true);
        self.daemon.broadcast(
            &self.record,
            &EventKind::Renamed {
                name: self.record.name.clone(),
                title: self.record.title.clone(),
                labels: self.record.labels.clone(),
            },
        );
        reply.ok(());
    }

    /// A signal is writing to the terminal: a person's is refused while an agent holds it, an
    /// agent's needs its lease.
    fn signal(&mut self, reply: Reply<()>, signal: Signal) {
        let actor = reply.client.actor.clone();
        let outcome = self.may_act(&actor);
        let command = format!(
            "signal {}",
            signal.name().trim_start_matches("SIG").to_lowercase()
        );
        let action = format!("sent {}", signal.name());
        self.log(&actor, command, action, outcome.as_ref().copied());
        if let Err(error) = outcome {
            return reply.err(error);
        }
        match self.pty.as_ref() {
            Some(pty) => match pty.signal(signal.number()) {
                Ok(()) => reply.ok(()),
                Err(error) => reply.err(ProtocolError::new(
                    ErrorCode::Internal,
                    format!("couldn't send {}: {error}", signal.name()),
                )),
            },
            None => reply.err(exited()),
        }
    }

    fn read_stream(&self, reply: Reply<StreamRead>, since: Option<u64>, max_bytes: Option<u32>) {
        let max = max_bytes.map_or(STREAM_READ, |max| max as usize);
        match self.ring.read_text(since, max.clamp(1, MAX_STREAM_READ)) {
            Some(read) => reply.ok(StreamRead {
                text: read.text,
                next: read.next,
                oldest: self.ring.start(),
                truncated: read.truncated,
            }),
            None => reply.err(ProtocolError::new(
                ErrorCode::InvalidArgument,
                format!("the output ends at {}", self.ring.end()),
            )),
        }
    }

    /// Starts the program again as `launch` starts it, unless it runs already, as when two
    /// clients asked for it again at once, the terminal running `command`, and `chat` where it
    /// runs one, from then on: either way the terminal is answered as it is then.
    fn respawn(
        &mut self,
        launch: Launch,
        (command, chat): (Vec<String>, Option<CliChat>),
        reply: Reply<Opened>,
    ) {
        if self.pty.is_none() {
            self.record.incarnation += 1;
            self.record.command = command;
            self.record.chat = chat;
            if let Err(error) = self.spawn_with(launch) {
                return reply.err(error);
            }
        }
        reply.ok(Opened {
            terminal: self.record.clone(),
            existed: true,
        });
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

/// A stream read's bytes when the caller doesn't say, and the most.
const STREAM_READ: usize = 64 * 1024;
const MAX_STREAM_READ: usize = 1 << 20;

pub(super) fn exited() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Exited,
        "the program has exited; open the terminal again with respawn",
    )
}

#[cfg(test)]
mod tests;
