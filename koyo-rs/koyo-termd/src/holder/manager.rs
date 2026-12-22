//! A holder as its manager reaches it: its socket, named in its terminal's folder; a connection
//! to it, its protocol's version checked; the link a manager attaches with; and the end of its
//! program as a terminal's close gives it, whether a daemon's session ends it or no daemon will
//! take the program back.

use std::ffi::OsStr;
use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use koyo_term_control::Size;
use parking_lot::Mutex;

use super::wire::{self, Hello, ToHolder, ToManager, VERSION};

/// After a close, how long the program gets to end on SIGHUP before SIGKILL.
pub const CLOSE_GRACE: Duration = Duration::from_secs(5);
/// How long a program killed once its grace was over gets to end, before its holder is left as
/// it is.
const KILLED_WITHIN: Duration = Duration::from_secs(1);

/// What a holder's socket is named before and after its program's incarnation.
const NAMED: (&str, &str) = ("holder.", ".sock");

/// The socket of the holder of incarnation `incarnation` of a terminal's program, in the
/// terminal's folder `folder`.
pub fn socket(folder: &Path, incarnation: u32) -> PathBuf {
    let (before, after) = NAMED;
    folder.join(format!("{before}{incarnation}{after}"))
}

/// Whether `path` is named as a holder's socket is ([`socket`]).
pub fn is_socket(path: &Path) -> bool {
    let (before, after) = NAMED;
    (path.file_name().and_then(OsStr::to_str))
        .and_then(|name| name.strip_prefix(before)?.strip_suffix(after))
        .is_some_and(|incarnation| incarnation.parse::<u32>().is_ok())
}

/// The program's terminal as its manager holds it, through its holder.
pub struct Link {
    to: Mutex<UnixStream>,
    pub pid: u32,
}

impl Link {
    /// Gives the program `bytes`, after what it was given before.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.send(&ToHolder::Input(bytes.to_vec()))
    }

    /// Sends `signal` to the program's process group, once the input given before reached it.
    pub fn signal(&self, signal: i32) -> io::Result<()> {
        self.send(&ToHolder::Signal(signal))
    }

    /// Makes the terminal `size`, once the input given before reached it.
    pub fn resize(&self, size: Size) -> io::Result<()> {
        self.send(&ToHolder::Resize(size))
    }

    /// Lets the holder go: the program ended, and its end was taken.
    pub fn release(&self) {
        let _ = self.send(&ToHolder::Release);
    }

    fn send(&self, frame: &ToHolder) -> io::Result<()> {
        frame.write(&mut *self.to.lock())
    }
}

/// A holder attached: the link its manager holds, and the connection its output comes on.
pub struct Linked {
    pub link: Link,
    pub from: UnixStream,
}

/// A holder connected to, not yet attached: what it said as it was.
pub struct Connected {
    stream: UnixStream,
    pub hello: Hello,
}

/// Connects to the holder at `socket`, its version checked.
pub fn connect(socket: &Path) -> io::Result<Connected> {
    let mut stream = koyo_daemon::connect(socket)?;
    wire::widen(&stream);
    let Some(ToManager::Hello(hello)) = ToManager::read(&mut stream)? else {
        return Err(io::Error::other("the holder said no hello"));
    };
    check(hello)?;
    Ok(Connected { stream, hello })
}

impl Connected {
    /// Attaches from `from`: the holder sends its output from there, then as it comes.
    pub fn attach(self, from: u64) -> io::Result<Linked> {
        let from_holder = self.stream.try_clone()?;
        let mut to = self.stream;
        ToHolder::Attach { from }.write(&mut to)?;
        Ok(Linked {
            link: Link {
                to: Mutex::new(to),
                pid: self.hello.pid,
            },
            from: from_holder,
        })
    }
}

/// Refuses a holder whose protocol this daemon doesn't speak.
fn check(hello: Hello) -> io::Result<()> {
    if hello.version == VERSION {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the holder speaks version {} of its protocol, and this daemon {VERSION}",
        hello.version
    )))
}

/// Ends the program the holder on `link` keeps, as a terminal's close does: hangs it up, kills it
/// once [`CLOSE_GRACE`] is over if it hasn't ended by then, and lets the holder go once it ended,
/// which then ends too. `exited(wait)` says whether the program's end came within `wait`.
pub fn end(link: &Link, mut exited: impl FnMut(Duration) -> bool) {
    let _ = link.signal(libc::SIGHUP);
    let ended = exited(CLOSE_GRACE) || {
        let _ = link.signal(libc::SIGKILL);
        exited(KILLED_WITHIN)
    };
    if ended {
        link.release();
    }
}

/// Closes the terminal the holder at `socket` keeps when no daemon will take its program back,
/// as [`end`] ends it, the program's end heard from the holder itself.
pub fn close(socket: &Path) -> io::Result<()> {
    let connected = connect(socket)?;
    let from = connected.hello.ends;
    let Linked { link, mut from } = connected.attach(from)?;
    end(&link, |wait| exited_within(&mut from, wait));
    Ok(())
}

/// Whether the holder says on `from` that its program ended within `wait`.
fn exited_within(from: &mut UnixStream, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || from.set_read_timeout(Some(left)).is_err() {
            return false;
        }
        match ToManager::read(from) {
            Ok(Some(ToManager::Exited(_))) => return true,
            Ok(Some(_)) => {}
            Ok(None) | Err(_) => return false,
        }
    }
}
