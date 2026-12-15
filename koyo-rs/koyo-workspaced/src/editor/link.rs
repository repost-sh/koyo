//! A worktree's Editor's link: the socket the companion extension in each of its workbenches
//! connects to, as `koyo_daemon::editor::wire` says, listened on while its server runs. A
//! workbench is linked once it says hello in this link's version, with the worktree's folder
//! open; then it's told what to show, one line each. What's shown while none is linked waits for
//! the first that links. Nothing checks the program at the other end: on the host the socket is
//! in a folder only the service's user enters, and in a container the other end is Incus's
//! proxy, whose processes may only pose as a workbench of their own worktree.

use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use koyo_daemon::editor::wire::{PROTOCOL, Said, Tell};
use parking_lot::Mutex;

/// The longest line a workbench may say.
const MAX_LINE: u64 = 64 * 1024;

/// A worktree's links, and what waits for one.
pub struct Links {
    /// The folder a workbench of the worktree has open.
    folder: PathBuf,
    linked: Mutex<Vec<(u64, UnixStream)>>,
    queued: Mutex<Vec<Tell>>,
    listening: Mutex<Option<Listening>>,
    next: AtomicU64,
}

/// The link's socket, listened on until it's closed.
struct Listening {
    socket: PathBuf,
    closed: Arc<AtomicBool>,
}

impl Links {
    /// The links of the worktree whose workbenches have `folder` open.
    pub fn new(folder: PathBuf) -> Links {
        Links {
            folder,
            linked: Mutex::default(),
            queued: Mutex::default(),
            listening: Mutex::default(),
            next: AtomicU64::new(1),
        }
    }

    /// Listens on `socket`, which only the service's user may connect to, for workbenches to
    /// link, in place of any socket listened on before.
    pub fn listen(self: &Arc<Self>, socket: &Path) -> io::Result<()> {
        self.close();
        let _ = std::fs::remove_file(socket);
        let listener = koyo_daemon::bind(socket)?;
        std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
        let closed = Arc::new(AtomicBool::new(false));
        let links = Arc::clone(self);
        let stopping = Arc::clone(&closed);
        std::thread::Builder::new()
            .name("workspace-editor-link".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stopping.load(Ordering::Acquire) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    let links = Arc::clone(&links);
                    let heard = std::thread::Builder::new()
                        .name("workspace-editor-linked".into())
                        .spawn(move || links.hear(&stream));
                    if let Err(error) = heard {
                        log::warn!("couldn't hear a workbench: {error}");
                    }
                }
            })?;
        *self.listening.lock() = Some(Listening {
            socket: socket.to_owned(),
            closed,
        });
        Ok(())
    }

    /// Tells every workbench linked `tell`, or keeps it for the first that links.
    pub fn tell(&self, tell: Tell) {
        let mut linked = self.linked.lock();
        let line = match serde_json::to_string(&tell) {
            Ok(line) => line + "\n",
            Err(error) => {
                log::warn!("couldn't write what to show: {error}");
                return;
            }
        };
        linked.retain_mut(|(_, stream)| stream.write_all(line.as_bytes()).is_ok());
        if linked.is_empty() {
            self.queued.lock().push(tell);
        }
    }

    /// How many workbenches are linked.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.linked.lock().len()
    }

    /// Stops listening, and lets every workbench linked go: what waits stays.
    pub fn close(&self) {
        if let Some(listening) = self.listening.lock().take() {
            listening.closed.store(true, Ordering::Release);
            let _ = koyo_daemon::connect(&listening.socket);
            let _ = std::fs::remove_file(&listening.socket);
        }
        for (_, stream) in self.linked.lock().drain(..) {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    /// Hears a workbench on `stream`: linked once it says hello as one of this worktree's, told
    /// what waited first, and let go as it ends.
    fn hear(&self, stream: &UnixStream) {
        let Ok(reading) = stream.try_clone() else {
            return;
        };
        let mut lines = BufReader::new(reading.take(MAX_LINE));
        let mut first = String::new();
        let said = (lines.read_line(&mut first).ok())
            .and_then(|_| serde_json::from_str::<Said>(&first).ok());
        let Some(Said::Hello { protocol, folder }) = said else {
            return;
        };
        if protocol != PROTOCOL || Path::new(&folder) != self.folder {
            log::info!("a workbench of {folder}, link version {protocol}, isn't this one's");
            return;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let Ok(writing) = stream.try_clone() else {
            return;
        };
        let kept: Vec<Tell> = self.queued.lock().drain(..).collect();
        self.linked.lock().push((id, writing));
        for tell in kept {
            self.tell(tell);
        }
        let mut rest = lines.into_inner().into_inner();
        let _ = io::copy(&mut rest, &mut io::sink());
        self.linked.lock().retain(|(each, _)| *each != id);
    }
}
