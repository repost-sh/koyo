//! How many files a daemon may have open: a socket for each client it serves, and for the
//! terminal daemon a terminal's pty and its holder's sockets for each terminal. A Mac starts a
//! process with a soft limit of 256, which a few dozen terminals use up, so a daemon raises its
//! own to as many as it may have as it claims its folder.

use std::io;

/// Apple's `OPEN_MAX` (`sys/syslimits.h`): the most open files macOS takes as a soft limit, where
/// the hard limit is often unlimited, which `setrlimit` refuses for open files (setrlimit(2)).
#[cfg(target_os = "macos")]
const OPEN_MAX: libc::rlim_t = 10_240;

/// Lets this process have as many files open as it may: its soft limit raised to its hard limit,
/// on macOS no higher than `OPEN_MAX`. A soft limit already that high is left as it is.
///
/// # Errors
///
/// What the system says when it can't read or set the limit.
pub fn open_as_many_as_allowed() -> io::Result<()> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `getrlimit` writes the limit into `limit`, a valid `rlimit` this frame owns.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    #[cfg(target_os = "macos")]
    let most = limit.rlim_max.min(OPEN_MAX);
    #[cfg(not(target_os = "macos"))]
    let most = limit.rlim_max;
    if limit.rlim_cur >= most {
        return Ok(());
    }
    limit.rlim_cur = most;
    // SAFETY: `setrlimit` reads `limit`, a valid `rlimit` this frame owns.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::open_as_many_as_allowed;

    /// Raised, the soft limit is at least what a Mac starts a process with, and raising it again
    /// changes nothing.
    #[test]
    fn the_soft_limit_rises_to_as_many_as_allowed_and_stays() {
        open_as_many_as_allowed().unwrap();
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: as in `open_as_many_as_allowed`.
        assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) }, 0);
        assert!(limit.rlim_cur >= 256, "{}", limit.rlim_cur);
        open_as_many_as_allowed().unwrap();
    }
}
