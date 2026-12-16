//! A terminal's program as the daemon reaches it: through its holder (`crate::holder`), a process
//! of its own that keeps the program, so the daemon may end, or another build's take its place,
//! with the program running on. The daemon starts the holder as `<koyo> holder`, in a scope of its
//! own where systemd runs the daemon (`DESIGN` 8), hands it what to run, and attaches. What the
//! session gives the program, its signals and its size go to the holder in order, on the one
//! connection; what the program prints, and its end, come back on it to the session's handoff.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::Sender;
use koyo_term_control::{Exit, Handle, Size};
use parking_lot::Mutex;

use super::handoff::Handoff;
use super::pty::Command;
use crate::holder::spec::Start;
use crate::holder::wire::{Hello, ToHolder, ToManager, VERSION};

/// The program's terminal as the session holds it, through its holder.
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

/// A holder attached: the link the session holds, and the connection its output comes on.
pub struct Linked {
    pub link: Link,
    pub from: UnixStream,
}

/// Starts a holder at `socket` for `command`, in a terminal of `size`, with Koyo's own program
/// `koyo`, and attaches to it from its output's first byte; returns once the program runs.
pub fn start(
    koyo: &Path,
    command: Command,
    size: Size,
    handle: &Handle,
    socket: &Path,
) -> io::Result<Linked> {
    let start = Start {
        handle: handle.clone(),
        spec: command.spec,
        size,
        given: command.given.map(|given| given.hand_on().into_os_string()),
    };
    begin(koyo, &start, socket)?;
    connect(socket)?.attach(0)
}

#[cfg(not(test))]
use program::begin;

/// The holder of `start` at `socket`, in the library's own tests: in this process
/// (`holder::here`).
#[cfg(test)]
fn begin(_: &Path, start: &Start, socket: &Path) -> io::Result<()> {
    crate::holder::here(start, socket)
}

/// A holder connected to, not yet attached: what it said as it was.
pub struct Connected {
    stream: UnixStream,
    pub hello: Hello,
}

/// Connects to the holder at `socket`, its version checked.
pub fn connect(socket: &Path) -> io::Result<Connected> {
    let mut stream = koyo_daemon::connect(socket)?;
    crate::holder::wire::widen(&stream);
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

/// Hands what the holder on `from` sends to `handoff`, and the program's end to `exit`, on a
/// thread named `name`. A holder gone before it said the program's end says the end of one whose
/// end no one knows.
pub fn relay(
    handoff: &Arc<Handoff>,
    mut from: UnixStream,
    exit: Sender<Exit>,
    name: String,
) -> io::Result<JoinHandle<()>> {
    let handoff = Arc::clone(handoff);
    std::thread::Builder::new().name(name).spawn(move || {
        let mut ended = None;
        loop {
            let frame = match ToManager::read(&mut from) {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(error) => {
                    log::warn!("the connection to a holder broke: {error}");
                    break;
                }
            };
            match frame {
                ToManager::Output { bytes, .. } => {
                    if handoff.push(&bytes) {
                        handoff.wait_for_room();
                    }
                }
                ToManager::Exited(said) => {
                    ended = Some(Exit {
                        code: said.code,
                        signal: said.signal,
                        daemon_restart: false,
                    });
                    break;
                }
                ToManager::Hello(_) => {}
            }
        }
        handoff.close();
        let _ = exit.send(ended.unwrap_or(Exit {
            code: None,
            signal: None,
            daemon_restart: false,
        }));
    })
}

/// Starting a holder as a process of its own: what the daemon does, outside the library's own
/// tests.
#[cfg(not(test))]
mod program {
    use std::io::{self, BufRead as _, BufReader, Write as _};
    use std::path::Path;
    use std::process::Stdio;

    use crate::holder::WORD;
    use crate::holder::spec::Start;

    /// Runs the holder of `start` at `socket` as `koyo holder`, and returns once it says it's ready.
    pub(super) fn begin(koyo: &Path, start: &Start, socket: &Path) -> io::Result<()> {
        let line = serde_json::to_string(start).map_err(io::Error::other)?;
        let mut holder = holder_command(koyo, socket)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = holder.stdin.take() {
            writeln!(stdin, "{line}")?;
        }
        let mut said = String::new();
        if let Some(stdout) = holder.stdout.take() {
            BufReader::new(stdout).read_line(&mut said)?;
        }
        std::thread::Builder::new()
            .name(format!("holder-{}", start.handle))
            .spawn(move || holder.wait())?;
        if said.starts_with("ready ") {
            Ok(())
        } else {
            Err(io::Error::other(format!("{}'s holder didn't start", start.handle)))
        }
    }

    /// The command that runs a holder at `socket`: in a scope of its own when systemd runs this
    /// daemon as a unit, which says so in `INVOCATION_ID`, so the unit's restart or stop leaves it;
    /// else as it is, a session of its own leaving whatever ends this daemon.
    fn holder_command(koyo: &Path, socket: &Path) -> std::process::Command {
        let words = [koyo.as_os_str(), WORD.as_ref(), "--socket".as_ref(), socket.as_os_str()];
        if cfg!(target_os = "linux") && std::env::var_os("INVOCATION_ID").is_some() {
            let mut command = std::process::Command::new("systemd-run");
            command.args(["--user", "--scope", "--quiet", "--collect", "--"]).args(words);
            return command;
        }
        let mut command = std::process::Command::new(koyo);
        command.args(&words[1..]);
        command
    }
}
