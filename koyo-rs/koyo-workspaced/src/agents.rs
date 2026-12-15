//! The host's agent host, as the service reaches it for a worktree's chats as the worktree moves
//! (`docs/hosts.md` 4.3): which they are and which of them are at work, then held for the move,
//! handed over piece by piece and forgotten on the host the worktree leaves; taken in on the host
//! it moves to, through that host's gateway (`Service::Chats`), and forgotten there when the move
//! is undone. A hold is the move's, by its id, and the agent host keeps it until the move releases
//! it or the chats are forgotten, whatever becomes of the connection that asked or of either
//! process: every end of a move releases or forgets, and a move asks again on a connection of its
//! own to wait for the hold it has. Only connected to, at the socket the service's command line
//! names, and never started: wherever a gateway runs, remote access keeps it running
//! (`docs/remote.md` 7.4). Unlike a terminal, a chat outlives the daemon, kept in its store, so an
//! agent host that can't be reached fails what needs its chats rather than having none.

use std::fmt::Display;
use std::path::{Path, PathBuf};

use koyo_chat_api::client::{Client, ClientError, Pieces};
use koyo_chat_api::methods::{ClientKind, MoveChats, MoveForget, MoveRelease, MoveTakeIn};
use koyo_chat_api::moves::{Arrival, Chat, Folder, Handed, Holding, OfMove, TakeInParams};
use koyo_gateway_control::{self as gateway, DeviceId, GatewayDir, Service};
use koyo_workspace_control::{Code, Failure, MoveId};
use parking_lot::Mutex;

/// The host's agent host.
#[derive(Clone, Debug)]
pub struct Agents {
    /// The socket it listens on.
    socket: PathBuf,
    /// The release this service came with, which its session says.
    release: String,
}

impl Agents {
    pub fn new(socket: PathBuf, release: String) -> Agents {
        Agents { socket, release }
    }

    /// The chats in the worktree at `path`, not subagents, in the order of their ids, each with
    /// whether it's at work, waiting on its person or running a task in the background, as the
    /// agent host says: what a move of it takes, and waits for (4.3, step 1).
    pub fn chats(&self, path: &Path) -> Result<Vec<Chat>, Failure> {
        let client = self.connect()?;
        let folder = Folder { cwd: cwd(path) };
        (client.call::<MoveChats>(folder))
            .map(|chats| chats.chats)
            .map_err(|error| failed("Couldn't read this host's chats", error))
    }

    /// The move `id`'s hold of the chats in the worktree at `path`, asked on a connection of its
    /// own, not waited for yet ([`Hold::take`]).
    pub fn hold(&self, path: &Path, id: &MoveId) -> Result<Hold, Failure> {
        Ok(Hold {
            client: self.connect()?,
            holding: Holding {
                cwd: cwd(path),
                r#move: id.0.clone(),
            },
            pieces: Mutex::new(None),
        })
    }

    /// Ends the move `id`'s hold of a worktree's chats, or its wait for one; nothing when it has
    /// neither.
    pub fn release(&self, id: &MoveId) -> Result<(), Failure> {
        let client = self.connect()?;
        let of = OfMove {
            r#move: id.0.clone(),
        };
        (client.call::<MoveRelease>(of))
            .map(drop)
            .map_err(|error| failed("Couldn't release the chats", error))
    }

    /// Deletes the chats in the folder `path`, with what they attach and their transcripts, which
    /// ends any move's hold of them: on a move's source once the destination has them whole, on
    /// its destination what it took in of a move that's undone.
    pub fn forget(&self, path: &Path) -> Result<(), Failure> {
        let client = self.connect()?;
        let folder = Folder { cwd: cwd(path) };
        (client.call::<MoveForget>(folder))
            .map(drop)
            .map_err(|error| failed("Couldn't forget the chats", error))
    }

    /// A connection to it, its session open.
    fn connect(&self) -> Result<Client, Failure> {
        let unreached = |error: &dyn Display| failed("Couldn't reach this host's chats", error);
        let stream = koyo_daemon::connect(&self.socket).map_err(|error| unreached(&error))?;
        Client::on(stream, ClientKind::Koyo, self.release.clone()).map_err(|error| unreached(&error))
    }
}

/// A move's hold of a worktree's chats on the host it leaves (4.3, step 2), as one connection
/// waits for it and hands the chats over: from the moment it's taken until the move releases it
/// or forgets the chats, no turn of them starts, whatever becomes of the connection.
pub struct Hold {
    client: Client,
    holding: Holding,
    /// The hand-over under way, from its first piece until its last.
    pieces: Mutex<Option<Pieces>>,
}

impl Hold {
    /// Waits for the hold until none of the chats is at work, however long that takes, telling
    /// `waits` how many it waits for as they finish: whether it was taken, not when the move
    /// released it first ([`Agents::release`]).
    pub fn take(&self, waits: impl Fn(usize)) -> Result<bool, Failure> {
        (self.client.hold_folder(&self.holding, |waiting| waits(waiting.len())))
            .map_err(|error| failed("Couldn't hold the chats", error))
    }

    /// The next piece of the chats, held; none after the last, and the next starts over.
    pub fn hand_over(&self) -> Result<Option<Handed>, Failure> {
        let handing = |error: ClientError| failed("Couldn't hand the chats over", error);
        let mut pieces = self.pieces.lock();
        if pieces.is_none() {
            *pieces = Some(self.client.hand_over(&self.holding).map_err(handing)?);
        }
        let next = (pieces.as_mut()).map_or(Ok(None), Pieces::next_piece);
        let next = next.map_err(handing)?;
        if next.is_none() {
            *pieces = None;
        }
        Ok(next)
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
        let client = Client::on(stream, ClientKind::Koyo, release).map_err(|error| unreached(&error))?;
        Ok(Taker { client })
    }

    /// Writes `piece` of the chats arriving as `arrival` says.
    pub fn take_in(&self, arrival: &Arrival, piece: Handed) -> Result<(), Failure> {
        let params = TakeInParams {
            arrival: arrival.clone(),
            piece,
        };
        (self.client.call::<MoveTakeIn>(params))
            .map(drop)
            .map_err(|error| failed("Couldn't take the chats in there", error))
    }
}

/// The folder of the checkout at `path`, as the chats in it name their `cwd`.
pub fn cwd(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What failed doing `what`, as the agent host or the connection to it said.
fn failed(what: &str, error: impl Display) -> Failure {
    Failure::new(Code::Internal, format!("{what}: {error}"))
}
