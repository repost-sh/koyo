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

pub mod spec;
pub mod wire;

use std::io::{self, BufRead as _, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, bounded};
use parking_lot::Mutex;
use portable_pty::{Child, MasterPty, native_pty_system};

use crate::session::{Input, RING_BYTES, Ring, copy_of, pty_size};
use spec::Start;
use wire::{Cells, Ended, Hello, ToHolder, ToManager, VERSION};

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
    let given = start.given.clone();
    let (held, child, eof) = Held::open(&start)?;
    let listener = koyo_daemon::bind(socket)?;
    writeln!(io::stdout(), "ready {}", held.pid)?;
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
    let _ = held.released.1.recv();
    let _ = std::fs::remove_file(socket);
    if let Some(given) = given {
        let _ = std::fs::remove_file(given);
    }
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

/// A terminal just opened: its holder, the program to wait on, and word of the reader's end.
type Opened = (Arc<Held>, Box<dyn Child + Send + Sync>, Receiver<()>);

/// One terminal, held: its program, its output and the manager attached.
struct Held {
    pid: u32,
    master: Mutex<Box<dyn MasterPty + Send>>,
    input: Input,
    /// The program's output, numbered; locked before `manager`, which is before `ended`.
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
    /// Opens `start`'s terminal and starts its program, and the reader that takes its output.
    fn open(start: &Start) -> io::Result<Opened> {
        let pair = native_pty_system().openpty(pty_size(start.size)).map_err(io::Error::other)?;
        let child = pair.slave.spawn_command(start.spec.builder()).map_err(io::Error::other)?;
        drop(pair.slave);
        let pid = child.process_id().unwrap_or(0);
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        let room = copy_of(pair.master.as_ref())?;
        let input = Input::start(writer, room, start.handle.clone(), "holder-write".into())?;
        let held = Arc::new(Held {
            pid,
            master: Mutex::new(pair.master),
            input,
            ring: Mutex::new(Ring::new(RING_BYTES)),
            manager: Mutex::new(None),
            ended: Mutex::new(None),
            released: bounded(1),
            next: AtomicU64::new(0),
        });
        let (eof_tx, eof) = bounded(1);
        let reading = Arc::clone(&held);
        std::thread::Builder::new()
            .name("holder-read".into())
            .spawn(move || {
                let mut buf = vec![0u8; CHUNK];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => reading.output(&buf[..n]),
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                let _ = eof_tx.send(());
            })?;
        Ok((held, child, eof))
    }

    /// Keeps `bytes`, the program's next output, and sends them to the manager attached.
    fn output(&self, bytes: &[u8]) {
        let mut ring = self.ring.lock();
        let offset = ring.end();
        ring.append(bytes);
        let mut manager = self.manager.lock();
        let sent = (manager.as_mut()).map(|manager| {
            ToManager::Output { offset, bytes: bytes.to_vec() }.write(&mut manager.to)
        });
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
                    let _ = self.input.write(&bytes);
                    Ok(())
                }
                ToHolder::Resize(cells) => {
                    self.resize(cells);
                    Ok(())
                }
                ToHolder::Signal(signal) => self.signal(signal),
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

    /// Makes the terminal `cells`, once the input given before reached it.
    fn resize(&self, cells: Cells) {
        self.input.caught_up();
        let size = portable_pty::PtySize {
            rows: cells.rows,
            cols: cells.cols,
            pixel_width: cells.pixel_width,
            pixel_height: cells.pixel_height,
        };
        let _ = self.master.lock().resize(size);
    }

    /// Sends `signal` to the program's process group, once the input given before reached it.
    fn signal(&self, signal: i32) -> io::Result<()> {
        self.input.caught_up();
        let pid = libc::pid_t::try_from(self.pid).map_err(io::Error::other)?;
        // SAFETY: `killpg` takes two integers and touches no memory.
        unsafe { libc::killpg(pid, signal) };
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
