//! The accept loop of a daemon's socket: each connection whose other end is this user is handed
//! on, one from any other user is dropped, and the loop returns once it's told to stop, by the
//! daemon itself or by a signal. A connection's own loop waits the same way, on its socket and
//! a stop ([`Stopping::wait`]).

use std::io::{self, Write as _};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::same_user;

/// Tells [`serve`] to return. Clones tell the same loop.
#[derive(Clone, Debug)]
pub struct Stopper {
    wake: Arc<UnixStream>,
}

/// What a loop waits on besides what it reads ([`Stopping::wait`]): readable once a [`Stopper`]
/// stopped it, and from then on, so any number of loops can wait on one.
#[derive(Debug)]
pub struct Stopping {
    woken: UnixStream,
}

/// What [`Stopping::wait`] woke for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Woken {
    /// There's something to read, or the other end closed.
    Readable,
    Stopped,
}

/// A stopper and the end [`serve`] watches for it.
pub fn stopper() -> io::Result<(Stopper, Stopping)> {
    let (wake, woken) = UnixStream::pair()?;
    Ok((
        Stopper {
            wake: Arc::new(wake),
        },
        Stopping { woken },
    ))
}

impl Stopper {
    /// Has [`serve`] return, now or as soon as it next waits.
    pub fn stop(&self) {
        let _ = (&*self.wake).write_all(b"x");
    }

    /// Stops [`serve`] on SIGTERM and SIGINT, and ignores SIGHUP and SIGPIPE, since a closed
    /// connection is seen on its socket and a lost controlling terminal means nothing to a
    /// daemon. A process has one set of handlers, so the stopper given last is the one they tell.
    pub fn stop_on_signals(&self) -> io::Result<()> {
        let wake = self.wake.try_clone()?;
        SIGNAL_FD.store(wake.as_raw_fd(), Ordering::Relaxed);
        let mut held = SIGNALLED.lock().unwrap_or_else(PoisonError::into_inner);
        *held = Some(wake);
        drop(held);
        let handler: extern "C" fn(libc::c_int) = on_signal;
        let handler = handler as libc::sighandler_t;
        // SAFETY: installing handlers with plain `signal`; the handler only writes to a socket
        // that `SIGNALLED` keeps open for as long as `SIGNAL_FD` names it.
        unsafe {
            libc::signal(libc::SIGTERM, handler);
            libc::signal(libc::SIGINT, handler);
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        }
        Ok(())
    }
}

impl Stopping {
    /// Waits until `source` has something to read, or its other end closed, or this is
    /// stopped, which wins when both are.
    pub fn wait(&self, source: &impl AsRawFd) -> io::Result<Woken> {
        let mut fds = [
            libc::pollfd {
                fd: source.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: self.woken.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        loop {
            // SAFETY: `poll` reads and writes the two pollfd entries of the array given, whose
            // descriptors stay open while it runs.
            if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } >= 0 {
                break;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        Ok(if fds[1].revents == 0 {
            Woken::Readable
        } else {
            Woken::Stopped
        })
    }
}

/// The stopper's end the signal handler writes to, which it can't reach otherwise.
static SIGNAL_FD: AtomicI32 = AtomicI32::new(-1);
/// Keeps the descriptor `SIGNAL_FD` names open.
static SIGNALLED: Mutex<Option<UnixStream>> = Mutex::new(None);

extern "C" fn on_signal(_signal: libc::c_int) {
    let fd = SIGNAL_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        // SAFETY: `write` is async-signal-safe; the buffer is a static byte and the
        // descriptor is the stopper's, which `SIGNALLED` keeps open.
        unsafe { libc::write(fd, c"x".as_ptr().cast(), 1) };
    }
}

/// Accepts connections on `listener` until `stopping` is stopped, handing each whose other end
/// is this user to `on_stream`, which should return at once, leaving the connection to a thread
/// of its own. A connection from another user is dropped, and an accept that fails is logged
/// and the loop goes on.
pub fn serve(listener: &UnixListener, stopping: &Stopping, mut on_stream: impl FnMut(UnixStream)) {
    loop {
        match stopping.wait(listener) {
            Ok(Woken::Readable) => {}
            Ok(Woken::Stopped) => return,
            Err(error) => {
                log::error!("waiting for connections failed: {error}");
                return;
            }
        }
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) => {
                log::warn!("taking a connection failed: {error}");
                continue;
            }
        };
        if !same_user(&stream) {
            log::warn!("refused a connection from another user");
            continue;
        }
        on_stream(stream);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_wins_over_what_there_is_to_read_for_every_wait_after_it() {
        let (stopper, stopping) = stopper().unwrap();
        let (mut writing, read) = UnixStream::pair().unwrap();
        writing.write_all(b"x").unwrap();
        assert_eq!(stopping.wait(&read).unwrap(), Woken::Readable);
        stopper.stop();
        for _ in 0..2 {
            assert_eq!(stopping.wait(&read).unwrap(), Woken::Stopped);
        }
    }
}
