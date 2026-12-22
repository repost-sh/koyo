//! One daemon per user and folder: the lock file holds the pid of the one that runs, and only
//! while it holds the lock is the socket beside it trusted. The folder is the user's alone,
//! the socket too, and a connection is served only when the kernel says its other end is the
//! same user. A daemon writes its build beside its socket before it listens, which an app reads
//! before it says a word to it ([`running_daemon`], [`other_build`]).

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::io::AsRawFd as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::DaemonDir;

/// A daemon's lock on its folder and the sockets it listens on there, let go as it's dropped: the
/// sockets removed, then the lock unlocked, rather than each only closed. A process this one was
/// starting meanwhile holds them open too until its program runs, and would keep the lock taken
/// and the sockets answering.
struct Lock {
    file: File,
    sockets: Mutex<Vec<PathBuf>>,
}

impl Lock {
    /// Listens on `path`, a socket of the folder, removed as the folder is let go.
    fn listen(&self, path: &Path) -> io::Result<UnixListener> {
        let listener = listen(path)?;
        let mut sockets = self.sockets.lock().unwrap_or_else(PoisonError::into_inner);
        sockets.push(path.to_owned());
        Ok(listener)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let sockets = self.sockets.get_mut().unwrap_or_else(PoisonError::into_inner);
        for socket in sockets.drain(..) {
            let _ = fs::remove_file(socket);
        }
        if let Err(error) = self.file.unlock() {
            log::warn!("couldn't let a daemon's folder go: {error}");
        }
    }
}

/// A daemon's hold on its folder.
pub struct Claimed {
    /// Held for the daemon's life; dropping it lets the next daemon in.
    lock: Lock,
    pub listener: UnixListener,
}

/// A daemon's claim once it takes no more connections: its lock, held until it ends.
pub struct Closed {
    _lock: Lock,
}

impl Claimed {
    /// Listens on `dir`'s forwarded socket too, the folder this claim holds: the socket the
    /// gateway passes calls from other devices to, made the user's alone (0600). A socket left by
    /// a daemon gone is replaced, as the daemon's own is.
    pub fn listen_forwarded(&self, dir: &DaemonDir) -> io::Result<UnixListener> {
        self.listen_on(&dir.forwarded())
    }

    /// Listens on `path` too, another socket of the folder this claim holds, as the gateway's
    /// hosts socket is: made the user's alone (0600), a socket left by a daemon gone replaced, as
    /// the daemon's own is.
    pub fn listen_on(&self, path: &Path) -> io::Result<UnixListener> {
        self.lock.listen(path)
    }

    /// Stops listening: a client that connects from now on is refused at once rather than left
    /// waiting on a daemon that will never take it. The lock stays the daemon's.
    pub fn close(self) -> Closed {
        Closed { _lock: self.lock }
    }
}

/// Takes `dir`'s lock and socket for the daemon `daemon`, named so in the error that says
/// another one has them: the folder made the user's alone (0700), the pid written into the
/// lock, its build into the version file before the socket listens, its daemon number `number`
/// first, then `about`, lines of what else it's built of, and the socket made the user's alone
/// (0600). A socket left by a daemon gone is replaced; one that still answers without its lock
/// held is refused. The process is let have as many files open as it may first
/// (`open_as_many_as_allowed`), as a daemon serves many at once.
pub fn claim(dir: &DaemonDir, daemon: &str, (number, about): (u32, &str)) -> io::Result<Claimed> {
    crate::open_as_many_as_allowed()?;
    fs::create_dir_all(dir.root())?;
    fs::set_permissions(dir.root(), fs::Permissions::from_mode(0o700))?;
    let lock_path = dir.lock();
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            let pid = fs::read_to_string(&lock_path).unwrap_or_default();
            let pid = if pid.trim().is_empty() {
                "an unknown pid"
            } else {
                pid.trim()
            };
            return Err(io::Error::new(
                ErrorKind::AddrInUse,
                format!(
                    "another {daemon} runs for this user: {pid}, listening on {}",
                    dir.socket().display()
                ),
            ));
        }
        Err(TryLockError::Error(error)) => return Err(error),
    }
    fs::write(dir.version(), format!("daemon {number}\n{about}"))?;
    file.set_len(0)?;
    write!(file, "{}", std::process::id())?;
    let lock = Lock {
        file,
        sockets: Mutex::default(),
    };
    let listener = lock.listen(&dir.socket())?;
    Ok(Claimed {
        lock,
        listener,
    })
}

/// The daemon number the daemon in `dir` wrote of its build before it listened ([`claim`]):
/// none where it wrote none that reads.
pub fn running_daemon(dir: &DaemonDir) -> Option<u32> {
    let written = fs::read_to_string(dir.version()).ok()?;
    (written.lines())
        .find_map(|line| line.strip_prefix("daemon "))
        .and_then(|number| number.trim().parse().ok())
}

/// What the daemon in `dir` wrote of its build, when it isn't `ours`, the daemon number of this
/// build's: "daemon 30", or that it wrote none. Read before a word is said to it, as a daemon of
/// another build may speak another wire altogether.
pub fn other_build(dir: &DaemonDir, ours: u32) -> Option<String> {
    match running_daemon(dir) {
        Some(number) if number == ours => None,
        Some(number) => Some(format!("daemon {number}")),
        None => Some("a daemon that wrote no build".to_owned()),
    }
}

/// Whether a daemon listens in `dir` now.
pub fn listening(dir: &DaemonDir) -> bool {
    crate::connect(&dir.socket()).is_ok()
}

fn listen(path: &Path) -> io::Result<UnixListener> {
    let listener = match crate::bind(path) {
        Ok(listener) => listener,
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            if crate::connect(path).is_ok() {
                return Err(io::Error::new(
                    ErrorKind::AddrInUse,
                    format!("{} is in use without its lock held", path.display()),
                ));
            }
            fs::remove_file(path)?;
            crate::bind(path)?
        }
        Err(error) => return Err(error),
    };
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Whether the other end of `stream` is this user, by the kernel's account.
#[cfg(not(target_os = "linux"))]
pub fn same_user(stream: &UnixStream) -> bool {
    let mut uid: libc::uid_t = libc::uid_t::MAX;
    let mut gid: libc::gid_t = libc::gid_t::MAX;
    // SAFETY: `getpeereid` writes two integers to the pointers given, which point at the two
    // locals above, and reads nothing else; the descriptor is open for as long as `stream` is.
    let result = unsafe { libc::getpeereid(stream.as_raw_fd(), &raw mut uid, &raw mut gid) };
    // SAFETY: `getuid` takes nothing and can't fail.
    result == 0 && uid == unsafe { libc::getuid() }
}

/// Whether the other end of `stream` is this user, by the kernel's account.
#[cfg(target_os = "linux")]
pub fn same_user(stream: &UnixStream) -> bool {
    let mut credentials = libc::ucred {
        pid: 0,
        uid: libc::uid_t::MAX,
        gid: libc::gid_t::MAX,
    };
    let mut len = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: `getsockopt` writes at most `len` bytes, the size of the `ucred` it points at,
    // and the length it wrote to `len`, both locals above; the descriptor is open for as long
    // as `stream` is.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &raw mut len,
        )
    };
    // SAFETY: `getuid` takes nothing and can't fail.
    result == 0 && credentials.uid == unsafe { libc::getuid() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_let_go_is_claimed_again_while_a_process_being_started_holds_its_files_open() {
        let root = std::env::temp_dir().join(format!("koyo-claim-held-{}", std::process::id()));
        let dir = DaemonDir::new(&root, "probe");
        let claimed = claim(&dir, "probe daemon", (7, "")).unwrap();
        let held = (claimed.lock.file.try_clone().unwrap(), claimed.listener.try_clone().unwrap());
        drop(claimed);
        let again = claim(&dir, "probe daemon", (7, "")).map(drop);
        drop(held);
        let _ = fs::remove_dir_all(&root);
        again.unwrap();
    }

    #[test]
    fn a_folder_is_claimed_once_its_build_written_its_sockets_the_users_and_its_connections_this_users() {
        let root = std::env::temp_dir().join(format!("koyo-claim-test-{}", std::process::id()));
        let dir = DaemonDir::new(&root, "probe");
        let claimed = claim(&dir, "probe daemon", (7, "release 1.0\n")).unwrap();
        let forwarded = claimed.listen_forwarded(&dir).unwrap();
        let build = fs::read_to_string(dir.version()).unwrap();
        let mode = fs::metadata(dir.root()).unwrap().permissions().mode() & 0o777;
        let socket_mode = fs::metadata(dir.socket()).unwrap().permissions().mode() & 0o777;
        let forwarded_mode = fs::metadata(dir.forwarded()).unwrap().permissions().mode() & 0o777;
        let pid = fs::read_to_string(dir.lock()).unwrap();
        let again = (claim(&dir, "probe daemon", (8, "")).err()).map(|error| error.to_string());
        let read = (running_daemon(&dir), other_build(&dir, 7), other_build(&dir, 8));
        let kept = fs::read_to_string(dir.version()).unwrap();
        let client = crate::connect(&dir.socket()).unwrap();
        let (served, _) = claimed.listener.accept().unwrap();
        let same = same_user(&served);
        drop((client, served, forwarded, claimed));
        let _ = fs::remove_dir_all(&root);
        assert_eq!((mode, socket_mode, forwarded_mode), (0o700, 0o600, 0o600));
        assert_eq!(pid, std::process::id().to_string());
        let written = "daemon 7\nrelease 1.0\n";
        assert_eq!((build.as_str(), kept.as_str()), (written, written));
        assert_eq!(read, (Some(7), None, Some("daemon 7".to_owned())), "read as it's written");
        assert!(
            again.is_some_and(|message| message.starts_with("another probe daemon runs")),
            "a second claim wasn't refused"
        );
        assert!(same, "this user's own connection wasn't recognised");
    }
}
