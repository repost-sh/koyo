//! This machine's agent host (`docs/chat.md` 4.1, C9): the one in the app's data folder, which
//! the app starts when none runs, replaces when an idle one of another build runs, and stops for
//! good as it quits with Stop everything. Only this type starts, replaces or stops a host; a
//! client of any other host only connects (`docs/remote.md` 6.8), as the terminals' `OwnDaemon`
//! has it for theirs. The host writes its build beside its socket before it listens
//! (`koyo_daemon::claim`'s way), which is read before a word is said to it: a host of another
//! build may speak another wire altogether.

use std::future::Future;
use std::io;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use koyo_daemon::DaemonDir;
use parking_lot::Mutex;

use crate::HOST_VERSION;
use crate::client::{self, Client, ClientError, stop_host};
use crate::methods::{ClientKind, Empty, GetHostStatus, MachineReload};
use crate::session::Session;

/// What starts the host, and whether it may be started at all.
struct Starter {
    dir: DaemonDir,
    /// The release of Koyo the app came with, which its sessions say.
    release: String,
    command: Box<dyn Fn() -> Command + Send + Sync>,
    /// Whether the host was stopped for good: nothing connects to it, or starts it, again.
    ended: AtomicBool,
    /// Held while a connection is made, and while the host is stopped, so neither meets the
    /// other halfway.
    starting: Mutex<()>,
}

/// The host in the app's data folder and the session the app keeps with it. Clones share both.
#[derive(Clone)]
pub struct OwnHost {
    starter: Arc<Starter>,
    session: Arc<Session>,
}

impl OwnHost {
    /// The host in `dir`, started with `command` when none runs, and a session of Koyo's app of
    /// `release` with it. Nothing connects until the session's first call.
    pub fn new(
        dir: DaemonDir,
        release: impl Into<String>,
        command: impl Fn() -> Command + Send + Sync + 'static,
    ) -> io::Result<OwnHost> {
        let starter = Arc::new(Starter {
            dir,
            release: release.into(),
            command: Box::new(command),
            ended: AtomicBool::new(false),
            starting: Mutex::new(()),
        });
        let connecting = Arc::clone(&starter);
        let session = Session::new(move || connecting.client())?;
        Ok(OwnHost { starter, session })
    }

    /// The session with it.
    pub fn session(&self) -> &Arc<Session> {
        &self.session
    }

    /// Its folder, where it listens.
    pub fn dir(&self) -> &DaemonDir {
        &self.starter.dir
    }

    /// Has the host read the machine's settings again (`ReloadMachine`), once they were written
    /// to its folder: now, after what's asked already, if a connection is open; with none,
    /// nothing is asked and no host is started, as every connection has it read them first.
    pub fn reload_machine(
        &self,
    ) -> Option<impl Future<Output = Result<Empty, ClientError>> + Send + 'static + use<>> {
        self.session.ordered_if_open::<MachineReload>(Empty {})
    }

    /// Stops a host of another build, once the person chose to: the next call starts this
    /// build's in its place. Its running turns stop (`docs/chat.md` C9). Blocks like a call.
    pub fn replace(&self) -> Result<(), ClientError> {
        let _starting = self.starter.starting.lock();
        stop_host(&self.starter.dir, &self.starter.release)
    }

    /// Stops the host for good, as quitting with Stop everything does: its running turns stop
    /// and what its chats run in the background ends, and the session starts it no more. Blocks
    /// like a call.
    pub fn stop_for_good(&self) -> Result<(), ClientError> {
        let _starting = self.starter.starting.lock();
        self.starter.ended.store(true, Ordering::Release);
        stop_host(&self.starter.dir, &self.starter.release)
    }
}

impl Starter {
    /// A client of the host, started if none runs, of this build: by way of
    /// [`Self::make_current`]. It has the host read the machine's settings first, which may
    /// have been written while no connection was open.
    fn client(&self) -> Result<Client, ClientError> {
        let _starting = self.starting.lock();
        if self.ended.load(Ordering::Acquire) {
            return Err(ClientError::Closed);
        }
        self.make_current()?;
        let client =
            client::connect_or_start(&self.dir, &self.command, ClientKind::App, &self.release)?;
        client.call::<MachineReload>(Empty {})?;
        Ok(client)
    }

    /// Has the host that runs be of this build (`docs/chat.md` C9), as the build it wrote beside
    /// its socket says: one of another build that's busy is left to the person, and one that's
    /// idle is replaced, without asking, by the one the next connection starts. One that wrote no
    /// build is of a build from before it did, and replaced.
    fn make_current(&self) -> Result<(), ClientError> {
        let Some(other) = koyo_daemon::other_build(&self.dir, HOST_VERSION) else {
            return Ok(());
        };
        if !koyo_daemon::listening(&self.dir) {
            return Ok(());
        }
        if koyo_daemon::running_daemon(&self.dir).is_some() && self.busy()? {
            return Err(ClientError::OtherBuild);
        }
        log::info!("replacing the idle agent host of {other}");
        stop_host(&self.dir, &self.release)
    }

    /// Whether the host that runs, of another build, says it's busy.
    fn busy(&self) -> Result<bool, ClientError> {
        let Some(client) = client::connect_if_running(&self.dir, ClientKind::App, &self.release)?
        else {
            return Ok(false);
        };
        Ok(client.call::<GetHostStatus>(Empty {})?.busy)
    }
}
