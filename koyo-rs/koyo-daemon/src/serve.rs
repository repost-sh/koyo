//! The accept loop of a daemon's socket: each connection whose other end is this user is handed
//! on, one from any other user is dropped, and the loop returns once it's told to stop, by the
//! daemon itself or by a signal.

use std::io::{self, Write as _};
use std::os::unix::io::AsRawFd as _;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::same_user;

/// Tells [`serve`] to return. Clones tell the same loop.
#[derive(Clone, Debug)]
pub struct Stopper {
    wake: Arc<UnixStream>,
}

/// What [`serve`] waits on besides its listener: readable once a [`Stopper`] stopped it.
#[derive(Debug)]
pub struct Stopping {
    woken: UnixStream,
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
        let mut fds = [
            libc::pollfd {
                fd: listener.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: stopping.woken.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: `poll` reads and writes the two pollfd entries of the array given, whose
        // descriptors stay open while it runs.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            log::error!("waiting for connections failed: {error}");
            return;
        }
        if fds[1].revents != 0 {
            return;
        }
        if fds[0].revents == 0 {
            continue;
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
