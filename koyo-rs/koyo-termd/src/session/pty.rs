//! The pseudo-terminal a terminal's program runs in, opened and spawned as agent-terminal
//! does with portable-pty, with the environment the host gives it (`environment.rs`).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read as _};
use std::os::fd::{AsRawFd, BorrowedFd, RawFd};
use std::path::{Path, PathBuf};

use koyo_place::Place;
use koyo_place::container_exec::Given;
use koyo_term_control::{Account, CliChat, Handle, Size, WorktreeRef};
use portable_pty::{Child, MasterPty, PtySize, native_pty_system};

use super::contained;
use super::input::Input;
use super::environment::{self, inherits};
use crate::holder::spec::Spec;
use crate::host::Host;

/// The program's terminal as the session holds it. Its reads are non-blocking (the reader
/// spins on an empty queue); what's written to it, the signals sent to
/// its program and its size go in order, without the session's thread waiting on the program
/// (`session::input`).
pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    input: Input,
    pub pid: u32,
    /// The file of its program's environment that `koyo container exec` takes, kept while the
    /// program runs, so what the helper never took goes with it.
    _given: Option<Given>,
}

impl Pty {
    /// Gives the program `bytes`, after what it was given before; refused once its input ended.
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        self.input.write(bytes)
    }

    /// Sends `signal` to the program's process group once the input given before reached its
    /// terminal, or at once while that waits on the program to read.
    pub fn signal(&self, signal: i32) -> io::Result<()> {
        self.input.caught_up();
        signal_group(self.pid, signal)
    }

    /// Makes the terminal `size` once the input given before reached it, or at once while that
    /// waits on the program to read: the program hears of the size after what was typed first.
    pub fn resize(&self, size: Size) -> io::Result<()> {
        self.input.caught_up();
        self.master.resize(pty_size(size)).map_err(io::Error::other)
    }
}

/// A read at least this large filled what the kernel hands over (about a kilobyte on macOS):
/// the program is writing as fast as it can.
const FULL_READ: usize = 1000;
/// How many times the reader reads again at once on an empty queue after a full read, before
/// it waits in `poll`: Ghostty's 16; 64, 256 or more were no faster (measured).
const SPIN_MOST: u32 = 16;

/// Reads the program's output from `reader`, a copy of its terminal's descriptor that doesn't
/// block, handing it to `take` a batch at a time, until the program's side closes. A macOS PTY
/// gives a flood a kilobyte a read, and the program writing waits on each: one more call between
/// reads slows it by about a quarter (measured), so the reader only reads, into one buffer, and
/// hands it on once the terminal ran dry or the buffer is full, not at each read. Waiting in
/// `poll` on each empty queue is slow too, as the program's next write has to wake it: once a
/// read comes back full, the reader reads again at once on an empty queue, up to `SPIN_MOST`
/// times, as Ghostty's reader does, and only then hands on what it read and waits. A short read,
/// a keystroke's echo, is handed on at the next empty queue.
pub fn read_spinning(mut reader: &File, mut take: impl FnMut(&[u8])) {
    let mut buf = vec![0u8; 64 * 1024];
    let mut filled = 0;
    let mut spins = SPIN_MOST;
    loop {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => {
                filled += n;
                spins = if n >= FULL_READ { 0 } else { SPIN_MOST };
                if filled == buf.len() {
                    take(&buf[..filled]);
                    filled = 0;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if spins < SPIN_MOST {
                    spins += 1;
                    continue;
                }
                if filled > 0 {
                    take(&buf[..filled]);
                    filled = 0;
                }
                if wait_for(reader.as_raw_fd(), libc::POLLIN).is_err() {
                    break;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    if filled > 0 {
        take(&buf[..filled]);
    }
}

/// Waits until `fd` is ready for `events` (`POLLIN`, `POLLOUT`), or its other side closed.
pub fn wait_for(fd: RawFd, events: libc::c_short) -> io::Result<()> {
    let mut fds = [libc::pollfd {
        fd,
        events,
        revents: 0,
    }];
    loop {
        // SAFETY: `poll` reads and writes the one pollfd given; its caller holds `fd` open.
        if unsafe { libc::poll(fds.as_mut_ptr(), 1, -1) } >= 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn descriptor(master: &dyn MasterPty) -> io::Result<RawFd> {
    master
        .as_raw_fd()
        .ok_or_else(|| io::Error::other("the PTY has no descriptor"))
}

fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    // SAFETY: `fcntl` reads and sets the flags of a descriptor its caller holds open.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    // SAFETY: as above.
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl super::Session {
    /// Hangs the program up and waits up to `grace` for it to end, then kills it; once it ended,
    /// its holder is let go.
    pub(super) fn end_program(&mut self, grace: std::time::Duration) {
        let Some(link) = self.pty.take() else { return };
        let _ = link.signal(libc::SIGHUP);
        let ended = self.exit_rx.recv_timeout(grace).is_ok() || {
            let _ = link.signal(libc::SIGKILL);
            self.exit_rx.recv_timeout(std::time::Duration::from_secs(1)).is_ok()
        };
        if ended {
            link.release();
        }
    }
}

pub struct Spawned {
    pub pty: Pty,
    /// The master's descriptor, the reader's own copy.
    pub reader: File,
    pub child: Box<dyn Child + Send + Sync>,
}

/// What a terminal's program is started as.
pub struct Start<'a> {
    pub handle: &'a Handle,
    pub worktree: Option<&'a WorktreeRef>,
    /// The program and its arguments; empty for the user's login shell.
    pub command: &'a [String],
    /// The chat whose CLI `command` runs, `koyo cli-chat run`, which runs here and starts the
    /// CLI where `cwd` is itself.
    pub chat: Option<&'a CliChat>,
    pub cwd: &'a Path,
    /// The folder whose place it runs in (`host::runs_in`).
    pub runs_in: &'a Path,
    /// What the terminal was opened with, over the rest of its environment.
    pub env: &'a BTreeMap<String, String>,
    /// Whether the program runs as the pool's account in use.
    pub account: Account,
    /// Whether the theme the terminal follows is dark, once one was said.
    pub dark: Option<bool>,
}

/// What starts a terminal's program: the command, and the file of its environment it hands
/// `koyo container exec` when it runs in a container, which goes with the program.
pub struct Command {
    pub(crate) spec: Spec,
    pub(crate) given: Option<Given>,
}

/// What starts `start`'s program (or the login shell when it names none) where its terminal
/// runs (`Host::place`), here or in its worktree's container, in the environment it gets there.
/// It may wait a while: on the login shell, whose environment the first program here starts
/// from, or on Incus, asked what the container's shell takes.
pub fn command(start: &Start<'_>, host: &Host) -> io::Result<Command> {
    let (place, cwd) = host.place(start.runs_in, start.cwd);
    let start = Start { cwd: &cwd, ..*start };
    match place {
        Place::Here => Ok(Command {
            spec: here(&start, host)?,
            given: None,
        }),
        Place::Container(container) => contained::command(&start, host, &container),
    }
}

/// Opens `of`'s terminal, of `size`, and starts `command` in it, which waits on nothing; the
/// thread writing its input is named `thread`.
pub fn open(command: Command, size: Size, of: &Handle, thread: String) -> io::Result<Spawned> {
    let pair = native_pty_system()
        .openpty(pty_size(size))
        .map_err(io::Error::other)?;
    let reader = copy_of(pair.master.as_ref())?;
    set_nonblocking(reader.as_raw_fd())?;
    let writer = pair.master.take_writer().map_err(io::Error::other)?;
    let input = Input::start(writer, copy_of(pair.master.as_ref())?, of.clone(), thread)?;
    let child = pair
        .slave
        .spawn_command(command.spec.builder())
        .map_err(io::Error::other)?;
    drop(pair.slave);
    let pid = child.process_id().unwrap_or(0);
    Ok(Spawned {
        pty: Pty {
            master: pair.master,
            input,
            pid,
            _given: command.given,
        },
        reader,
        child,
    })
}

/// What starts `start`'s program here (or `host`'s login shell when it names none) in its
/// folder, in the environment it gets on `host`.
fn here(start: &Start<'_>, host: &Host) -> io::Result<Spec> {
    if !start.cwd.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "the working directory {} doesn't exist",
                start.cwd.display()
            ),
        ));
    }
    let shell = (start.env.get("SHELL")).map_or_else(|| host.shell.clone(), PathBuf::from);
    let asked = match start.command {
        [] => vec![shell.to_string_lossy().into_owned(), "--login".to_owned()],
        command => command.to_vec(),
    };
    let base: Vec<(OsString, OsString)> = (host.base_environment().into_iter())
        .filter(|(key, _)| key.to_str().is_some_and(inherits))
        .collect();
    let (env, injection) = environment::here(start, &asked, &base, host);
    let program = match (injection.argv, start.command) {
        (Some(injected), _) => Some(injected.into_iter().map(OsString::from).collect()),
        (None, []) => None,
        (None, command) => Some(command.iter().map(OsString::from).collect()),
    };
    let mut spec = Spec {
        program,
        env: base,
        cwd: start.cwd.as_os_str().to_owned(),
    };
    if start.command.is_empty() {
        spec.env.push(("SHELL".into(), shell.into_os_string()));
    }
    spec.env.extend(env.into_iter().map(|(key, value)| (key.into(), value.into())));
    Ok(spec)
}

/// A copy of `master`'s descriptor for the reader or the writer to own: it reads or writes and
/// waits on it for as long as it runs, whatever happens to the master meanwhile.
fn copy_of(master: &dyn MasterPty) -> io::Result<File> {
    let fd = descriptor(master)?;
    // SAFETY: `master` holds `fd` open while it's borrowed here; the copy is the file's own.
    let fd = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
    Ok(File::from(fd))
}

fn pty_size(size: Size) -> PtySize {
    PtySize {
        rows: size.rows.max(1),
        cols: size.cols.max(1),
        pixel_width: (u32::from(size.cols) * size.cell_width_px).min(u32::from(u16::MAX)) as u16,
        pixel_height: (u32::from(size.rows) * size.cell_height_px).min(u32::from(u16::MAX)) as u16,
    }
}

/// Sends `signal` to the child's whole process group, so a shell's foreground job gets it too.
pub fn signal_group(pid: u32, signal: i32) -> io::Result<()> {
    // SAFETY: `killpg` takes two integers and touches no memory.
    let result = unsafe { libc::killpg(pid as libc::pid_t, signal) };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use std::io::Read;

    use koyo_term_control::Signal;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    /// What `spawned` prints, a chunk at a time, read on a thread so a test can give up.
    pub(crate) fn printed(spawned: &mut Spawned) -> Receiver<Vec<u8>> {
        let mut reader = spawned.reader.try_clone().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            loop {
                let n = match reader.read(&mut chunk) {
                    Ok(n @ 1..) => n,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        let _ = wait_for(reader.as_raw_fd(), libc::POLLIN);
                        continue;
                    }
                    _ => break,
                };
                if tx.send(chunk[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
        rx
    }

    /// Reads into `seen` until `done` holds of it, for up to ten seconds; whether it did.
    pub(crate) fn read_until(
        printed: &Receiver<Vec<u8>>,
        seen: &mut Vec<u8>,
        done: impl Fn(&str) -> bool,
    ) -> bool {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&String::from_utf8_lossy(seen)) {
            match printed.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(chunk) => seen.extend_from_slice(&chunk),
                Err(_) => return false,
            }
        }
        true
    }

    /// A host whose login shell exports a `PATH` of its own, and what isn't a terminal's.
    fn host() -> Host {
        let login = "printf 'PATH=/usr/bin:/bin:/login/bin\\0HOME=/home/me\\0CARGO_PKG_NAME=x\\0'";
        let shell = crate::host::tests::stub_shell("login", login);
        let places = koyo_place::Site::server().places();
        Host::new("0", "/koyo".into(), ("/data".into(), "/data/term".into()), shell, places)
    }

    fn start<'a>(
        command: &'a [String],
        env: &'a BTreeMap<String, String>,
        cwd: &'a Path,
    ) -> Start<'a> {
        Start {
            handle: &HANDLE,
            worktree: None,
            command,
            chat: None,
            cwd,
            runs_in: cwd,
            env,
            account: Account::InUse,
            dark: None,
        }
    }

    /// Starts `start`'s program on the test's host in a terminal of `size`.
    fn spawn(start: &Start<'_>, size: Size) -> Spawned {
        open(command(start, &host()).unwrap(), size, &HANDLE, "term-test-write".into()).unwrap()
    }

    static HANDLE: std::sync::LazyLock<Handle> =
        std::sync::LazyLock::new(|| Handle("term_test".into()));

    #[test]
    fn a_program_gets_the_login_shells_environment_as_the_app_would() {
        let env = BTreeMap::from([("ASKED_FOR".to_owned(), "yes".to_owned())]);
        let cwd = std::env::current_dir().unwrap();
        let command = ["/bin/sh", "-c", "/usr/bin/env; echo end-of-environment"].map(str::to_owned);
        let mut spawned = spawn(&start(&command, &env, &cwd), Size::cells(200, 100));
        let printed = printed(&mut spawned);
        let mut seen = Vec::new();
        let done = read_until(&printed, &mut seen, |text| {
            text.contains("end-of-environment")
        });
        let _ = spawned.child.wait();
        let seen = String::from_utf8_lossy(&seen);
        assert!(done, "{seen}");
        assert!(seen.contains("ASKED_FOR=yes"), "{seen}");
        assert!(seen.contains("PATH=/usr/bin:/bin:/login/bin"), "{seen}");
        assert!(seen.contains("HOME=/home/me"), "{seen}");
        assert!(!seen.contains("CARGO_PKG_NAME="), "{seen}");
        assert!(seen.contains("FORCE_HYPERLINK=1"), "{seen}");
    }

    /// Each signal a client sends reaches the program as itself, by this system's own number:
    /// Linux and macOS number `SIGTSTP` and `SIGCONT` apart, and the one's `SIGCONT` is the
    /// other's `SIGSTOP`.
    #[test]
    fn each_signal_reaches_the_program_as_itself() {
        let signals = [
            (Signal::Int, "INT"),
            (Signal::Term, "TERM"),
            (Signal::Hup, "HUP"),
            (Signal::Tstp, "TSTP"),
            (Signal::Cont, "CONT"),
        ];
        let traps = r#"for s in INT TERM HUP TSTP CONT; do trap "echo got-$s" "$s"; done
echo ready; while :; do sleep 1 & wait $!; done"#;
        let command = ["/bin/sh", "-c", traps].map(str::to_owned);
        let (env, cwd) = (BTreeMap::new(), std::env::current_dir().unwrap());
        let mut spawned = spawn(&start(&command, &env, &cwd), Size::cells(200, 100));
        let printed = printed(&mut spawned);
        let mut seen = Vec::new();
        let mut reached = Vec::new();
        if read_until(&printed, &mut seen, |text| text.contains("ready")) {
            for (signal, name) in signals {
                spawned.pty.signal(signal.number()).unwrap();
                let got = format!("got-{name}");
                if !read_until(&printed, &mut seen, |text| text.contains(&got)) {
                    break;
                }
                reached.push(name);
            }
        }
        let _ = signal_group(spawned.pty.pid, libc::SIGKILL);
        let _ = spawned.child.wait();
        let seen = String::from_utf8_lossy(&seen);
        assert_eq!(reached, signals.map(|(_, name)| name), "{seen}");
    }

    #[test]
    fn an_empty_command_is_the_login_shell() {
        let env = BTreeMap::from([("SHELL".to_owned(), "/bin/sh".to_owned())]);
        let cwd = std::env::current_dir().unwrap();
        let mut spawned = spawn(&start(&[], &env, &cwd), Size::cells(80, 24));
        let printed = printed(&mut spawned);
        let mut seen = Vec::new();
        let ready = read_until(&printed, &mut seen, |text| text.trim_end().ends_with('$'));
        if ready {
            spawned.pty.write(b"echo \"zero=$0\"; exit\n").unwrap();
        }
        let answered = ready && read_until(&printed, &mut seen, |text| text.contains("zero=-sh"));
        let _ = spawned.child.kill();
        let _ = spawned.child.wait();
        let seen = String::from_utf8_lossy(&seen);
        assert!(ready, "the shell showed no prompt: {seen:?}");
        assert!(answered, "not a login shell: {seen:?}");
    }
}
