//! This machine's agent host (`docs/chat.md` 4.1, C9): the one in the app's data folder, which
//! the app starts when none runs, replaces when an idle one of another build runs, and stops for
//! good as it quits with Stop everything. Only this type starts, replaces or stops a host; a
//! client of any other host only connects (`docs/remote.md` 6.8), as the terminals' `OwnDaemon`
//! has it for theirs.

use std::future::Future;
use std::io;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use koyo_daemon::DaemonDir;
use parking_lot::Mutex;

use crate::agent_client::AgentClient;
use crate::client::{self, ClientError, Connected, stop_host};
use crate::protocol::methods::{Empty, HelloParams, MachineReload};
use crate::protocol::wire::HOST_VERSION;

/// What starts the host, and whether it may be started at all.
struct Starter {
    dir: DaemonDir,
    /// What every connection says first: the app's kind and release.
    hello: HelloParams,
    command: Box<dyn Fn() -> Command + Send + Sync>,
    /// Whether the host was stopped for good: nothing connects to it, or starts it, again.
    ended: AtomicBool,
    /// Held while a connection is made, and while the host is stopped, so neither meets the
    /// other halfway.
    starting: Mutex<()>,
}

/// The host in the app's data folder and the client of it. Clones share both.
#[derive(Clone)]
pub struct OwnHost {
    starter: Arc<Starter>,
    client: Arc<AgentClient>,
}

impl OwnHost {
    /// The host in `dir`, started with `command` when none runs, and a client of it that says
    /// `hello` on each connection. Nothing connects until the client's first request.
    pub fn new(
        dir: DaemonDir,
        hello: HelloParams,
        command: impl Fn() -> Command + Send + Sync + 'static,
    ) -> io::Result<OwnHost> {
        let starter = Arc::new(Starter {
            dir,
            hello,
            command: Box::new(command),
            ended: AtomicBool::new(false),
            starting: Mutex::new(()),
        });
        let connecting = Arc::clone(&starter);
        let client = AgentClient::over(move || connecting.connection())?;
        Ok(OwnHost { starter, client })
    }

    /// The client of it.
    pub fn client(&self) -> &Arc<AgentClient> {
        &self.client
    }

    /// Its folder, where it listens.
    pub fn dir(&self) -> &DaemonDir {
        &self.starter.dir
    }

    /// Has the host read the machine's settings again (`machine.reload`), once they were written
    /// to its folder: now, after what's asked already, if a connection is open; with none,
    /// nothing is asked and no host is started, as every connection has it read them first.
    pub fn reload_machine(
        &self,
    ) -> Option<impl Future<Output = Result<Empty, ClientError>> + Send + 'static + use<>> {
        self.client.ordered_if_open::<MachineReload>(Empty {})
    }

    /// Stops a host of another build, once the person chose to: the next request starts this
    /// build's in its place. Its running turns stop (`docs/chat.md` C9). Blocks like a request.
    pub fn replace(&self) -> Result<(), ClientError> {
        let _starting = self.starter.starting.lock();
        stop_host(&self.starter.dir, &self.starter.hello)
    }

    /// Stops the host for good, as quitting with Stop everything does: its running turns stop
    /// and what its chats run in the background ends, and the client starts it no more. Blocks
    /// like a request.
    pub fn stop_for_good(&self) -> Result<(), ClientError> {
        let _starting = self.starter.starting.lock();
        self.starter.ended.store(true, Ordering::Release);
        stop_host(&self.starter.dir, &self.starter.hello)
    }
}

impl Starter {
    /// A connection to the host, started if none runs, of this build: by way of
    /// [`Self::of_this_build`]. It has the host read the machine's settings first, which may
    /// have been written while no connection was open.
    fn connection(&self) -> Result<Connected, ClientError> {
        let _starting = self.starting.lock();
        if self.ended.load(Ordering::Acquire) {
            return Err(ClientError::Closed);
        }
        let connected = client::connect_or_start(&self.dir, &self.command, &self.hello)?;
        let connected = self.of_this_build(connected)?.agreed()?;
        connected.client.request::<MachineReload>(&Empty {})?;
        Ok(connected)
    }

    /// `connected` if it met a host of this build (`docs/chat.md` C9); else one of another
    /// build that's busy is left to the person, and one that's idle is replaced, without
    /// asking, by the one this starts.
    fn of_this_build(&self, connected: Connected) -> Result<Connected, ClientError> {
        if connected.hello.version == HOST_VERSION {
            return Ok(connected);
        }
        if connected.hello.busy {
            return Err(ClientError::OtherBuild);
        }
        log::info!(
            "replacing the idle agent host of version {}",
            connected.hello.version
        );
        drop(connected);
        stop_host(&self.dir, &self.hello)?;
        client::connect_or_start(&self.dir, &self.command, &self.hello)
    }
}
