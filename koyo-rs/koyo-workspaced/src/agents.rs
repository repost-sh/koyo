//! The host's agent host, as the service reaches it for a worktree's chats as the worktree moves
//! (`docs/hosts.md` 4.3): which of them are at work, then held for the move, handed over piece by
//! piece and forgotten on the host the worktree leaves; taken in on the host it moves to, through
//! that host's gateway (`Service::Chats`), and forgotten there when the move is undone. A hold is
//! the move's, by its id, and the agent host keeps it until the move releases it or the chats are
//! forgotten, whatever becomes of the connection that asked or of either process: every end of a
//! move releases or forgets, and a move asks again on a connection of its own to wait for the
//! hold it has. Only connected to, at the socket the service's command line names, and never
//! started: wherever a gateway runs, remote access keeps it running (`docs/remote.md` 7.4). Unlike
//! a terminal, a chat outlives the daemon, kept in its store, so an agent host that can't be
//! reached fails what needs its chats rather than having none.

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::Receiver;
use koyo_agent_wire::client::{Client, ClientError, Connected, Heard};
use koyo_agent_wire::protocol::events::Event;
use koyo_agent_wire::protocol::ids::ThreadId;
use koyo_agent_wire::protocol::methods::{
    ClientKind, Empty, HelloParams, MoveForget, MoveHandOver, MoveHold, MoveRelease, MoveTakeIn,
    ThreadsWatch,
};
use koyo_agent_wire::protocol::moves::{Arrival, Folder, Handed, Holding, OfMove, TakeInParams};
use koyo_frame::Stream;
use koyo_gateway_control::{self as gateway, DeviceId, GatewayDir, Service};
use koyo_workspace_control::{Code, Failure, MoveId};

/// The host's agent host.
#[derive(Clone, Debug)]
pub struct Agents {
    /// The socket it listens on.
    socket: PathBuf,
    /// The release this service came with, said in its hello.
    release: String,
}

impl Agents {
    pub fn new(socket: PathBuf, release: String) -> Agents {
        Agents { socket, release }
    }

    /// The chats in the worktree at `path` at work, waiting on their person or running a task in
    /// the background, in the order of their ids: what a move of it waits for (4.3, step 1).
    pub fn at_work(&self, path: &Path) -> Result<Vec<ThreadId>, Failure> {
        let client = self.connect()?;
        let cwd = cwd(path);
        let threads = (client.request::<ThreadsWatch>(&Empty {}))
            .map_err(|error| failed("Couldn't read this host's chats", error))?;
        let mut at_work: Vec<ThreadId> = (threads.into_iter())
            .filter(|thread| thread.cwd == cwd && thread.at_work())
            .map(|thread| thread.id)
            .collect();
        at_work.sort();
        Ok(at_work)
    }

    /// The move `id`'s hold of the chats in the worktree at `path`, asked on a connection of its
    /// own, not waited for yet ([`Hold::take`]).
    pub fn hold(&self, path: &Path, id: &MoveId) -> Result<Hold, Failure> {
        let connected = self.connected()?;
        Ok(Hold {
            client: connected.client,
            heard: connected.events,
            holding: Holding {
                cwd: cwd(path),
                r#move: id.0.clone(),
            },
        })
    }

    /// Ends the move `id`'s hold of a worktree's chats, or its wait for one; nothing when it has
    /// neither.
    pub fn release(&self, id: &MoveId) -> Result<(), Failure> {
        let client = self.connect()?;
        let of = OfMove {
            r#move: id.0.clone(),
        };
        (client.request::<MoveRelease>(&of))
            .map(drop)
            .map_err(|error| failed("Couldn't release the chats", error))
    }

    /// Deletes the chats in the folder `path`, with what they attach and their transcripts, which
    /// ends any move's hold of them: on a move's source once the destination has them whole, on
    /// its destination what it took in of a move that's undone.
    pub fn forget(&self, path: &Path) -> Result<(), Failure> {
        let client = self.connect()?;
        let folder = Folder { cwd: cwd(path) };
        (client.request::<MoveForget>(&folder))
            .map(drop)
            .map_err(|error| failed("Couldn't forget the chats", error))
    }

    /// A connection to it, welcomed.
    fn connect(&self) -> Result<Client, Failure> {
        Ok(self.connected()?.client)
    }

    /// A connection to it, welcomed, with what it sends besides its answers.
    fn connected(&self) -> Result<Connected, Failure> {
        let unreached = |error: &dyn Display| failed("Couldn't reach this host's chats", error);
        let stream = koyo_daemon::connect(&self.socket).map_err(|error| unreached(&error))?;
        over(stream, &self.release).map_err(|error| unreached(&error))
    }
}

/// A move's hold of a worktree's chats on the host it leaves (4.3, step 2), as one connection
/// waits for it and hands the chats over: from the moment it's taken until the move releases it
/// or forgets the chats, no turn of them starts, whatever becomes of the connection.
pub struct Hold {
    client: Client,
    /// What the agent host sends on the connection besides its answers.
    heard: Receiver<Heard>,
    holding: Holding,
}

impl Hold {
    /// Waits for the hold until none of the chats is at work, however long that takes, telling
    /// `waits` how many it waits for as they finish: whether it was taken, not when the move
    /// released it first ([`Agents::release`]).
    pub fn take(&self, waits: impl Fn(usize)) -> Result<bool, Failure> {
        let (answered, answer) = crossbeam_channel::bounded(1);
        let held = std::thread::scope(|scope| {
            scope.spawn(move || {
                let held = (self.client).request_within::<MoveHold>(&self.holding, Duration::MAX);
                let _ = answered.send(held);
            });
            loop {
                crossbeam_channel::select! {
                    recv(answer) -> held => break held,
                    recv(self.heard) -> heard => match heard {
                        Ok(Heard::Event(event)) => {
                            if let Event::MoveWaiting(waiting) = *event
                                && waiting.cwd == self.holding.cwd
                            {
                                waits(waiting.threads.len());
                            }
                        }
                        Ok(Heard::Answered(_)) => {}
                        Err(_) => break answer.recv(),
                    },
                }
            }
        });
        let held = held.map_err(|error| failed("Couldn't hold the chats", error))?;
        held.map(|held| held.held)
            .map_err(|error| failed("Couldn't hold the chats", error))
    }

    /// The next piece of the chats, held; none after the last.
    pub fn hand_over(&self) -> Result<Option<Handed>, Failure> {
        (self.client.request::<MoveHandOver>(&self.holding))
            .map(|handed| handed.piece)
            .map_err(|error| failed("Couldn't hand the chats over", error))
    }
}

/// The agent host of the host a worktree moves to, which takes in the chats handed over.
pub struct Taker {
    client: Client,
}

impl Taker {
    /// The agent host of `to`, reached through the gateway in `dir`.
    pub fn reach(dir: &GatewayDir, to: DeviceId, release: &str) -> Result<Taker, Failure> {
        let unreached = |error: &dyn Display| failed("Couldn't reach the chats there", error);
        let stream = gateway::Client::connect(dir)
            .and_then(|gateway| gateway.open(to, Service::Chats))
            .map_err(|error| unreached(&error))?;
        let connected = over(stream, release).map_err(|error| unreached(&error))?;
        Ok(Taker {
            client: connected.client,
        })
    }

    /// Writes `piece` of the chats arriving as `arrival` says.
    pub fn take_in(&self, arrival: &Arrival, piece: Handed) -> Result<(), Failure> {
        let params = TakeInParams {
            arrival: arrival.clone(),
            piece,
        };
        (self.client.request::<MoveTakeIn>(&params))
            .map(drop)
            .map_err(|error| failed("Couldn't take the chats in there", error))
    }
}

/// A connection to an agent host over `stream`, welcomed in this build's protocol.
fn over(stream: impl Stream, release: &str) -> Result<Connected, ClientError> {
    let hello = HelloParams::new(ClientKind::App, release);
    Client::over(stream, &hello)?.agreed()
}

/// The folder of the checkout at `path`, as the chats in it name their `cwd`.
pub fn cwd(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What failed doing `what`, as the agent host or the connection to it said.
fn failed(what: &str, error: impl Display) -> Failure {
    Failure::new(Code::Internal, format!("{what}: {error}"))
}
