//! The account in use for this machine's daemons (`docs/hosts.md` 5.2, Tokens;
//! `koyo_accounts::pool`). The gateway's process follows the pool's account in use and the
//! accounts' records as a local client follows them (`following`), and keeps
//! `claude-account.json` in its folder current, readable by its user alone: the account in use
//! with its token for hosts, or no file while the pool says none. The terminal daemon and the
//! agent host read it whenever they start a process. The file goes as the gateway stops: a
//! machine whose gateway doesn't run is in no pool, and its own login serves.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::Arc;

use koyo_accounts::pool::{self, IN_USE_FILE, InUseFile, PoolView};
use koyo_gateway_control::framing::{self, FrameError};
use koyo_gateway_control::{Failure, Followed, GatewayDir, Key, Page, Record, Value, kept};
use parking_lot::Mutex;

use crate::gateway::Gateway;

/// The file, and what it was made of.
pub struct InUse {
    path: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The account in use and the accounts' records.
    pool: PoolView,
    written: Written,
    stopped: bool,
}

/// What the file says as this gateway last made it: nothing yet, so one left by a gateway that
/// didn't stop is made right with the first records.
#[derive(Default, PartialEq)]
enum Written {
    #[default]
    NotYet,
    Removed,
    Saved(InUseFile),
}

impl InUse {
    /// The file in the gateway's folder `dir`.
    pub fn new(dir: &GatewayDir) -> Arc<InUse> {
        Arc::new(InUse {
            path: dir.root().join(IN_USE_FILE),
            state: Mutex::default(),
        })
    }

    /// Follows the account in use and the accounts' records into the file, each kind on a
    /// thread of its own, for as long as the daemon runs.
    pub fn follow(self: &Arc<Self>, gateway: &Gateway) -> io::Result<()> {
        for kind in [pool::IN_USE, pool::ACCOUNT] {
            let (ours, theirs) = UnixStream::pair()?;
            let followed = kind.parse().map_err(io::Error::other)?;
            gateway.follow_records(followed, theirs)?;
            let this = Arc::clone(self);
            std::thread::Builder::new()
                .name(format!("gateway-{kind}"))
                .spawn(move || {
                    if let Err(error) = this.read(&ours) {
                        log::warn!("stopped following the pool's {kind} records: {error}");
                    }
                })?;
        }
        Ok(())
    }

    /// The gateway stops: the file goes, and nothing writes it again.
    pub fn stop(&self) {
        let mut state = self.state.lock();
        state.stopped = true;
        self.remove();
    }

    /// Reads what the gateway sends a follower of one kind, taking each record in.
    fn read(&self, stream: &UnixStream) -> Result<(), FrameError> {
        framing::read::<Result<(), Failure>>(stream)?
            .map_err(|failure| FrameError::from(io::Error::other(failure.to_string())))?;
        loop {
            let page: Page = framing::read(stream)?;
            self.change(&page.records, &[]);
            if page.last {
                break;
            }
        }
        loop {
            match framing::read(stream)? {
                Followed::Taken(records) => self.change(&records, &[]),
                Followed::Dropped(keys) => self.change(&[], &keys),
            }
        }
    }

    /// Takes in records `taken` and keys `dropped`, and writes the file if what it says
    /// changed.
    fn change(&self, taken: &[Record], dropped: &[Key]) {
        let mut state = self.state.lock();
        for record in taken {
            let bytes = match record.value() {
                Value::Bytes(bytes) => Some(bytes.as_slice()),
                Value::Removed | Value::Contents { .. } => None,
            };
            let key = record.key();
            state.pool.take(key.kind.as_str(), key.name.as_str(), bytes);
        }
        for key in dropped {
            state.pool.take(key.kind.as_str(), key.name.as_str(), None);
        }
        let pool = &state.pool;
        let file = (pool.in_use.as_ref())
            .map(|choice| InUseFile::of(choice, pool.accounts.get(&choice.name())));
        let written = file.map_or(Written::Removed, Written::Saved);
        if state.stopped || state.written == written {
            return;
        }
        match &written {
            Written::Saved(file) => {
                if let Err(error) = kept::save(&self.path, file) {
                    log::error!("couldn't write {}: {error}", self.path.display());
                    return;
                }
                log::info!("the account in use is {}", file.key.email);
            }
            Written::Removed | Written::NotYet => self.remove(),
        }
        state.written = written;
    }

    fn remove(&self) {
        match std::fs::remove_file(&self.path) {
            Ok(()) => log::info!("no account in use"),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => log::error!("couldn't remove {}: {error}", self.path.display()),
        }
    }
}
