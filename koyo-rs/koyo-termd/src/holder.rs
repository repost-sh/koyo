//! A terminal's holder (`DESIGN` 4.1): the process that keeps one terminal's program apart from the
//! terminal daemon, so the daemon can end, or be replaced by another build's, without ending it.
//! Run as `koyo holder --socket <path>` by the daemon, which writes what to run on its standard
//! input ([`spec::Start`]) and reads `ready <pid>` back once the program runs and the socket
//! listens.
//!
//! It starts a session of its own first, out of the process group a Mac's launchd ends with the
//! daemon's job; on Linux the daemon starts it in a scope of its own, out of the cgroup systemd
//! ends with the daemon's unit (`DESIGN` 8). It opens the terminal, starts the program in it as
//! its child, and is the terminal's only reader: each byte it reads is numbered by its offset in
//! the program's output, kept in a ring as big as the daemon's, and sent to the manager attached,
//! if one is, so a manager that ends at any byte leaves no gap. It keeps reading while none is
//! attached, so the program never waits on a full terminal. It serves one manager at a time on
//! its socket ([`wire`]); a manager that attaches takes the place of the one before. Once its
//! program ended and a manager released it, it removes its socket and the program's environment
//! file, and ends.

pub mod manager;
pub mod spec;
pub mod wire;

use std::io::{self, BufRead as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::Mutex;
use portable_pty::Child;

use crate::session::{Command, Pty, RING_BYTES, Ring, open_pty, read_spinning};
use spec::Start;
use wire::{Ended, Hello, ToHolder, ToManager, VERSION};

/// The command's word: `koyo holder`.
pub const WORD: &str = "holder";
/// The most output sent in one frame.
const CHUNK: usize = 64 * 1024;
/// How long the program's last output may take to be read once it ended, before its end is said.
const DRAIN: Duration = Duration::from_millis(500);

/// Runs a holder, given the words after `holder`: `--socket <path>`.
pub fn main(mut args: impl Iterator<Item = String>) -> ExitCode {
    let socket = match (args.next().as_deref(), args.next(), args.next()) {
        (Some("--socket"), Some(socket), None) => PathBuf::from(socket),
        _ => return failed("usage: koyo holder --socket <path>"),
    };
    match run(&socket) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => failed(&format!("koyo holder: {error}")),
    }
}

fn failed(sentence: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "{sentence}");
    ExitCode::FAILURE
}

/// Starts what the standard input says, says it's ready, and holds it until released.
fn run(socket: &Path) -> io::Result<()> {
    // SAFETY: `setsid` takes nothing. It fails only for a process that leads its group already,
    // as one a service manager started does, which is then in a group of its own all the same.
    unsafe { libc::setsid() };
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    let start: Start = serde_json::from_str(&line).map_err(io::Error::other)?;
    let held = hold(&start, socket)?;
    writeln!(io::stdout(), "ready {}", held.pid)?;
    let _ = held.released.1.recv();
    let _ = std::fs::remove_file(socket);
    if let Some(given) = &start.given {
        let _ = std::fs::remove_file(given);
    }
    Ok(())
}

/// Starts `start`'s program and serves its holder's managers on `socket`.
fn hold(start: &Start, socket: &Path) -> io::Result<Arc<Held>> {
    let (held, child, eof) = Held::open(start)?;
    let listener = koyo_daemon::bind(socket)?;
    let waiting = Arc::clone(&held);
    std::thread::Builder::new()
        .name("holder-wait".into())
        .spawn(move || waiting.wait(child, &eof))?;
    let serving = Arc::clone(&held);
    std::thread::Builder::new()
        .name("holder-accept".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let serving = Arc::clone(&serving);
                let _ = std::thread::Builder::new()
                    .name("holder-manager".into())
                    .spawn(move || serving.serve(stream));
            }
        })?;
    Ok(held)
}

/// A holder of `start`'s program at `socket` in this process, for the library's own tests, which
/// have no program of the daemon's to run one with: the holder's code, its process aside.
#[cfg(test)]
pub(crate) fn here(start: &Start, socket: &Path) -> io::Result<()> {
    let held = hold(start, socket)?;
    let socket = socket.to_owned();
    std::thread::spawn(move || {
        let _ = held.released.1.recv();
        let _ = std::fs::remove_file(socket);
    });
    Ok(())
}

/// How the program `pid`, the holder's child, ended, once it has.
fn ended_of(pid: u32) -> Ended {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return Ended { code: None, signal: None };
    };
    let mut status = 0;
    loop {
        // SAFETY: `waitpid` writes the one integer it's handed, which lives across the call.
        let waited = unsafe { libc::waitpid(pid, &raw mut status, 0) };
        if waited == pid {
            break;
        }
        if waited < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Ended { code: None, signal: None };
        }
    }
    if libc::WIFSIGNALED(status) {
        Ended { code: None, signal: Some(libc::WTERMSIG(status)) }
    } else {
        Ended { code: Some(libc::WEXITSTATUS(status)), signal: None }
    }
}

/// Sends `bytes`, output from `offset` on, in frames of at most `CHUNK` each, which a frame's limit
/// (`wire`) is far above.
fn send(to: &mut UnixStream, offset: u64, bytes: &[u8]) -> io::Result<()> {
    let mut at = offset;
    for chunk in bytes.chunks(CHUNK) {
        wire::write_output(to, at, chunk)?;
        at += chunk.len() as u64;
    }
    Ok(())
}

/// A terminal just opened: its holder, the program to wait on, and word of the reader's end.
type Opened = (Arc<Held>, Box<dyn Child + Send + Sync>, Receiver<()>);

/// One terminal, held: its program, its output and the manager attached. Its locks are taken in
/// one order, `ring`, `manager`, `ended`, so the output a manager is sent is each byte once, in
/// order: the reader sends what it read before it reads on, as the daemon's own reader did
/// (a thread of its own for the sending was measured, and slower).
struct Held {
    pid: u32,
    /// The program's terminal: its input, signals and size, in the order they're given.
    pty: Mutex<Pty>,
    /// The program's output, numbered.
    ring: Mutex<Ring>,
    manager: Mutex<Option<Manager>>,
    ended: Mutex<Option<Ended>>,
    released: (Sender<()>, Receiver<()>),
    next: AtomicU64,
}

/// The manager attached: its connection, and which of the holder's connections it is.
struct Manager {
    id: u64,
    to: UnixStream,
}

impl Held {
    /// Opens `start`'s terminal and starts its program, as the daemon did before holders
    /// (`session::pty::open`), and the reader that takes its output.
    fn open(start: &Start) -> io::Result<Opened> {
        let command = Command {
            spec: start.spec.clone(),
            given: None,
        };
        let spawned = open_pty(command, start.size, &start.handle, "holder-write".into())?;
        let held = Arc::new(Held {
            pid: spawned.pty.pid,
            pty: Mutex::new(spawned.pty),
            ring: Mutex::new(Ring::new(RING_BYTES)),
            manager: Mutex::new(None),
            ended: Mutex::new(None),
            released: bounded(1),
            next: AtomicU64::new(0),
        });
        let (eof_tx, eof) = bounded(1);
        let reading = Arc::clone(&held);
        let reader = spawned.reader;
        std::thread::Builder::new()
            .name("holder-read".into())
            .spawn(move || {
                read_spinning(&reader, |bytes| reading.output(bytes));
                let _ = eof_tx.send(());
            })?;
        Ok((held, spawned.child, eof))
    }

    /// Keeps `bytes`, the program's next output, and sends them to the manager attached.
    fn output(&self, bytes: &[u8]) {
        let mut ring = self.ring.lock();
        let offset = ring.end();
        ring.append(bytes);
        let mut manager = self.manager.lock();
        let sent = (manager.as_mut()).map(|manager| send(&mut manager.to, offset, bytes));
        if matches!(sent, Some(Err(_))) {
            *manager = None;
        }
    }

    /// Waits for the program's end, and its last output, then keeps its end and says it. The
    /// holder waits for its child itself, for the code or the signal's number as the system says
    /// them: the PTY's own wait words a signal for a person, its number lost.
    fn wait(&self, child: Box<dyn Child + Send + Sync>, eof: &Receiver<()>) {
        let ended = ended_of(self.pid);
        drop(child);
        let _ = eof.recv_timeout(DRAIN);
        let _ring = self.ring.lock();
        let mut manager = self.manager.lock();
        *self.ended.lock() = Some(ended);
        let said = (manager.as_mut()).map(|manager| ToManager::Exited(ended).write(&mut manager.to));
        if matches!(said, Some(Err(_))) {
            *manager = None;
        }
    }

    /// Serves one connection of a manager until it ends.
    fn serve(&self, stream: UnixStream) {
        wire::widen(&stream);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (Ok(mut to), mut from) = (stream.try_clone(), stream) else {
            return;
        };
        let hello = {
            let ring = self.ring.lock();
            Hello { version: VERSION, pid: self.pid, begins: ring.start(), ends: ring.end() }
        };
        if ToManager::Hello(hello).write(&mut to).is_err() {
            return;
        }
        while let Ok(Some(asked)) = ToHolder::read(&mut from) {
            let went = match asked {
                ToHolder::Attach { from: offset } => self.attach(id, &to, offset),
                ToHolder::Input(bytes) => {
                    let _ = self.pty.lock().write(&bytes);
                    Ok(())
                }
                ToHolder::Resize(size) => {
                    let _ = self.pty.lock().resize(size);
                    Ok(())
                }
                ToHolder::Signal(signal) => {
                    let _ = self.pty.lock().signal(signal);
                    Ok(())
                }
                ToHolder::Release => {
                    self.release();
                    Ok(())
                }
            };
            if went.is_err() {
                break;
            }
        }
        let mut manager = self.manager.lock();
        if manager.as_ref().is_some_and(|manager| manager.id == id) {
            *manager = None;
        }
    }

    /// Makes the manager on connection `id` the one attached, in place of any before: it's sent
    /// the output from `offset` on, or from the ring's start once it no longer reaches back that
    /// far, and the program's end if it ended.
    fn attach(&self, id: u64, to: &UnixStream, offset: u64) -> io::Result<()> {
        let mut writer = to.try_clone()?;
        let ring = self.ring.lock();
        let mut manager = self.manager.lock();
        let mut at = offset.max(ring.start());
        while let Some(bytes) = ring.read(at, CHUNK).filter(|bytes| !bytes.is_empty()) {
            let length = bytes.len() as u64;
            ToManager::Output { offset: at, bytes }.write(&mut writer)?;
            at += length;
        }
        if let Some(ended) = *self.ended.lock() {
            ToManager::Exited(ended).write(&mut writer)?;
        }
        if let Some(before) = manager.replace(Manager { id, to: writer }) {
            let _ = before.to.shutdown(std::net::Shutdown::Both);
        }
        Ok(())
    }

    /// Lets the holder go, once its program ended.
    fn release(&self) {
        if self.ended.lock().is_some() {
            let _ = self.released.0.try_send(());
        }
    }
}

#[cfg(test)]
mod tests;
