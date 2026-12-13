//! One daemon per user and folder: the lock file holds the pid of the one that runs, and only
//! while it holds the lock is the socket beside it trusted. The folder is the user's alone,
//! the socket too, and a connection is served only when the kernel says its other end is the
//! same user.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::io::AsRawFd as _;
use std::os::unix::net::{UnixListener, UnixStream};

use crate::DaemonDir;

/// A daemon's hold on its folder.
pub struct Claimed {
    /// Held for the daemon's life; dropping it lets the next daemon in.
    _lock: File,
    pub listener: UnixListener,
}

/// A daemon's claim once it takes no more connections: its lock, held until it ends.
pub struct Closed {
    _lock: File,
}

impl Claimed {
    /// Stops listening: a client that connects from now on is refused at once rather than left
    /// waiting on a daemon that will never take it. The lock stays the daemon's.
    pub fn close(self) -> Closed {
        Closed { _lock: self._lock }
    }
}

/// Takes `dir`'s lock and socket for the daemon `daemon`, named so in the error that says
/// another one has them: the folder made the user's alone (0700), the pid written into the
/// lock, `build` into the version file before the socket listens, and the socket made the
/// user's alone (0600). A socket left by a daemon gone is replaced; one that still answers
/// without its lock held is refused.
pub fn claim(dir: &DaemonDir, daemon: &str, build: &str) -> io::Result<Claimed> {
    fs::create_dir_all(dir.root())?;
    fs::set_permissions(dir.root(), fs::Permissions::from_mode(0o700))?;
    let lock_path = dir.lock();
    let mut lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)?;
    match lock.try_lock() {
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
    fs::write(dir.version(), build)?;
    let listener = listen(dir)?;
    lock.set_len(0)?;
    write!(lock, "{}", std::process::id())?;
    Ok(Claimed {
        _lock: lock,
        listener,
    })
}

fn listen(dir: &DaemonDir) -> io::Result<UnixListener> {
    let path = dir.socket();
    let listener = match crate::bind(&path) {
        Ok(listener) => listener,
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            if crate::connect(&path).is_ok() {
                return Err(io::Error::new(
                    ErrorKind::AddrInUse,
                    format!("{} is in use without its lock held", path.display()),
                ));
            }
            fs::remove_file(&path)?;
            crate::bind(&path)?
        }
        Err(error) => return Err(error),
    };
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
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
    fn a_folder_is_claimed_once_its_build_written_and_its_connections_are_this_user() {
        let root = std::env::temp_dir().join(format!("koyo-claim-test-{}", std::process::id()));
        let dir = DaemonDir::new(&root, "probe");
        let claimed = claim(&dir, "probe daemon", "daemon 7\n").unwrap();
        let build = fs::read_to_string(dir.version()).unwrap();
        let mode = fs::metadata(dir.root()).unwrap().permissions().mode() & 0o777;
        let socket_mode = fs::metadata(dir.socket()).unwrap().permissions().mode() & 0o777;
        let pid = fs::read_to_string(dir.lock()).unwrap();
        let again = (claim(&dir, "probe daemon", "daemon 8\n").err()).map(|error| error.to_string());
        let kept = fs::read_to_string(dir.version()).unwrap();
        let client = crate::connect(&dir.socket()).unwrap();
        let (served, _) = claimed.listener.accept().unwrap();
        let same = same_user(&served);
        drop((client, served, claimed));
        let _ = fs::remove_dir_all(&root);
        assert_eq!((mode, socket_mode), (0o700, 0o600));
        assert_eq!(pid, std::process::id().to_string());
        assert_eq!((build.as_str(), kept.as_str()), ("daemon 7\n", "daemon 7\n"));
        assert!(
            again.is_some_and(|message| message.starts_with("another probe daemon runs")),
            "a second claim wasn't refused"
        );
        assert!(same, "this user's own connection wasn't recognised");
    }
}
