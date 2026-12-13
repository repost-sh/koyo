//! A process as the kernel has it: the one at the other end of a socket, the program one runs,
//! and one ended and waited for until it's gone.

use std::io;
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Duration;

/// A process as the kernel vouches for it: its audit token, which a socket's peer has
/// (`LOCAL_PEERTOKEN`) and every mach message carries in its trailer. A process started later
/// under the same pid has another token: the pid's version in it differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pub(super) token: [u32; 8],
}

impl Process {
    /// The process at the other end of `stream`, as the kernel has it. On a socket pair that is
    /// the one that used the other end last: ask once it has spoken.
    ///
    /// # Errors
    /// When the socket isn't connected, or the process at its other end is gone.
    pub fn at_other_end(stream: &UnixStream) -> io::Result<Self> {
        let mut token = [0u32; 8];
        let mut size = libc::socklen_t::try_from(size_of_val(&token)).map_err(io::Error::other)?;
        // SAFETY: a live socket, and an out-pointer of the size the option is said to have.
        let got = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_LOCAL,
                libc::LOCAL_PEERTOKEN,
                (&raw mut token).cast(),
                &raw mut size,
            )
        };
        if got == 0 {
            Ok(Self { token })
        } else {
            let error = io::Error::last_os_error();
            Err(io::Error::new(
                error.kind(),
                format!("no process at the other end of the socket to name: {error}"),
            ))
        }
    }

    /// Its pid.
    #[must_use]
    pub fn pid(&self) -> i32 {
        self.token[5].cast_signed()
    }
}

/// The program the process `pid` runs, as the kernel has it.
#[must_use]
pub fn program(pid: i32) -> Option<PathBuf> {
    let mut path = [0u8; 4096];
    // SAFETY: a buffer of the size the call is told, filled with the path's bytes.
    let length = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), 4096) };
    let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
    Some(PathBuf::from(
        String::from_utf8_lossy(&path[..length]).into_owned(),
    ))
}

/// Whether the process `pid` runs `executable`, each as the file system resolves it.
#[must_use]
pub fn runs(pid: i32, executable: &Path) -> bool {
    let theirs = program(pid).and_then(|theirs| theirs.canonicalize().ok());
    theirs.is_some() && theirs == executable.canonicalize().ok()
}

/// Ends the process `pid` by `end`, a signal to it or to the group it leads, and waits up to
/// `within` for it to exit, watched for from before `end`, so an exit in between isn't missed.
/// Whether it's gone: it is too when it was already, and `end` isn't done then.
///
/// # Errors
/// When the kernel has no queue to watch it with.
pub fn end_and_wait(pid: i32, end: impl FnOnce(), within: Duration) -> io::Result<bool> {
    let watch = libc::kevent {
        ident: usize::try_from(pid).map_err(io::Error::other)?,
        filter: libc::EVFILT_PROC,
        flags: libc::EV_ADD | libc::EV_ONESHOT,
        fflags: libc::NOTE_EXIT,
        data: 0,
        udata: ptr::null_mut(),
    };
    let patience = libc::timespec {
        tv_sec: libc::time_t::try_from(within.as_secs()).map_err(io::Error::other)?,
        tv_nsec: libc::c_long::from(within.subsec_nanos()),
    };
    // SAFETY: a plain syscall.
    let made = unsafe { libc::kqueue() };
    if made < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the queue just made, which nothing else owns.
    let queue = unsafe { OwnedFd::from_raw_fd(made) };
    // SAFETY: a live queue, and the one change to it read from `watch`.
    let watched = unsafe {
        libc::kevent(queue.as_raw_fd(), &raw const watch, 1, ptr::null_mut(), 0, ptr::null())
    };
    if watched < 0 {
        return Ok(true);
    }
    end();
    let mut exited = watch;
    // SAFETY: a live queue, and room for the one event asked for.
    let seen = unsafe {
        libc::kevent(queue.as_raw_fd(), ptr::null(), 0, &raw mut exited, 1, &raw const patience)
    };
    Ok(seen == 1)
}
