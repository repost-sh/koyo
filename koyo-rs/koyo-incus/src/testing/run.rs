//! The execs the stand-in runs here, for real ([`Program::Real`](super::Program::Real)): a
//! process of this machine's, in its folder, with the request's environment alone, as the test's
//! own user. A piped exec's standard streams are pipes; a terminal's exec has a terminal of the
//! size asked for, whose session it leads, as Incus makes it. What the control socket says
//! reaches it: a signal is `kill`, a window's size resizes its terminal, and the socket closing
//! before it has ended kills it, as Incus does (F06). It ends with its status, 128 and the
//! signal's number for one a signal killed, once what it wrote has been relayed; with 127 when
//! its program can't be started, and -1 when its folder isn't there. One whose instance stopped
//! while it was starting is killed as it starts.
//!
//! portable-pty starts a terminal's program, and gives it `SHELL` beside the request's
//! environment.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use parking_lot::Mutex;
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::Shared;
use super::exec::{Conn, Session, finish, input, take_control};
use crate::Config;

type Input = Box<dyn Write + Send>;

/// The `PATH` Incus gives an exec whose request sets none.
const INCUS_PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// A process the stand-in started.
pub(super) struct Real {
    pid: libc::pid_t,
    /// Whether it has ended: set before it is reaped, so `pid` is its own while this is unset.
    ended: Mutex<bool>,
    /// What it reads: its standard input, closed when the exec's ends, or its terminal, open
    /// while it runs.
    input: Mutex<Option<Input>>,
    /// Its terminal, for a terminal's exec.
    terminal: Option<Mutex<Box<dyn MasterPty + Send>>>,
}

impl Real {
    /// Sends it the signal numbered `signal`, unless it has ended.
    pub(super) fn kill(&self, signal: i32) {
        let ended = self.ended.lock();
        if !*ended {
            // SAFETY: `kill` only reads its two numbers; the process isn't reaped while `ended`
            // is unset, so `pid` is still the one the stand-in started.
            unsafe { libc::kill(self.pid, signal) };
        }
    }

    /// Gives its terminal `width` columns and `height` rows, which tells its program.
    pub(super) fn resize(&self, width: u16, height: u16) {
        if let Some(terminal) = &self.terminal {
            let size = PtySize {
                rows: height,
                cols: width,
                pixel_width: 0,
                pixel_height: 0,
            };
            drop(terminal.lock().resize(size));
        }
    }

    fn write(&self, data: &[u8]) {
        let mut input = self.input.lock();
        if input.as_mut().is_some_and(|input| input.write_all(data).is_err()) {
            *input = None;
        }
    }

    /// Waits for it to end, and says how: its status, or 128 and the signal that killed it.
    fn wait(&self) -> i32 {
        // SAFETY: a zeroed `siginfo_t` is a valid one, which `waitid` fills.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        loop {
            let options = libc::WEXITED | libc::WNOWAIT;
            // SAFETY: `info` is a `siginfo_t` of this frame's; `WNOWAIT` leaves the process
            // unreaped, so its id stays its own until it is reaped below.
            let waited = unsafe {
                libc::waitid(libc::P_PID, self.pid as libc::id_t, &raw mut info, options)
            };
            if waited == 0 {
                break;
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return -1;
            }
        }
        *self.ended.lock() = true;
        let mut status = 0;
        // SAFETY: `status` is an `int` of this frame's; the process has ended, so this returns
        // at once, reaping it.
        unsafe { libc::waitpid(self.pid, &raw mut status, 0) };
        if libc::WIFSIGNALED(status) {
            128 + libc::WTERMSIG(status)
        } else {
            libc::WEXITSTATUS(status)
        }
    }
}

/// Starts `argv` in `cwd` with `environment` alone, for `session`, piped or in a terminal as it
/// asked; or ends the session as Incus ends an exec that couldn't start.
pub(super) fn start(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    argv: &[String],
    environment: &Config,
    cwd: &Path,
) {
    if !cwd.is_dir() {
        return finish(shared, session, -1);
    }
    let started = if session.interactive {
        terminal(shared, session, argv, environment, cwd)
    } else {
        piped(shared, session, argv, environment, cwd)
    };
    if let Err(status) = started {
        finish(shared, session, status);
    }
}

fn piped(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    argv: &[String],
    environment: &Config,
    cwd: &Path,
) -> Result<(), i32> {
    let Some((name, arguments)) = argv.split_first() else {
        return Err(127);
    };
    let program = found(name, environment, cwd).ok_or(127)?;
    let mut child = Command::new(program)
        .arg0(name)
        .args(arguments)
        .env_clear()
        .envs(environment)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::PermissionDenied => 126,
            _ => 127,
        })?;
    let input = child.stdin.take().map(|stdin| -> Input { Box::new(stdin) });
    let real = began(shared, session, child.id() as libc::pid_t, input, None);
    let outputs = vec![
        relay(child.stdout.take(), session.conn("1")),
        relay(child.stderr.take(), session.conn("2")),
    ];
    feed(shared, session, &real);
    watch(shared, session, real, outputs);
    Ok(())
}

/// The program `name` names, as Incus finds it: `name` itself when it has a `/`, else the first
/// file of that name in the folders of the exec's `PATH`, or of Incus's own when it sets none.
/// It's started by its path, which the standard library spawns as it is: by its name alone, with
/// an environment of its own, it forks the test's process to start it, and the child of a fork
/// taken while another thread held a lock of the system's own never becomes the program.
fn found(name: &str, environment: &Config, cwd: &Path) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(PathBuf::from(name));
    }
    let path = environment.get("PATH").map_or(INCUS_PATH, String::as_str);
    std::env::split_paths(path)
        .map(|folder| folder.join(name))
        .find(|program| cwd.join(program).is_file())
}

fn terminal(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    argv: &[String],
    environment: &Config,
    cwd: &Path,
) -> Result<(), i32> {
    if argv.is_empty() {
        return Err(127);
    }
    let (cols, rows) = session.size;
    let size = PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    };
    let Ok(pair) = native_pty_system().openpty(size) else {
        return Err(-1);
    };
    let (Ok(output), Ok(input)) = (pair.master.try_clone_reader(), pair.master.take_writer())
    else {
        return Err(-1);
    };
    let mut builder = CommandBuilder::from_argv(argv.iter().map(OsString::from).collect());
    builder.env_clear();
    for (key, value) in environment {
        builder.env(key, value);
    }
    builder.cwd(cwd);
    let Ok(mut child) = pair.slave.spawn_command(builder) else {
        return Err(127);
    };
    drop(pair.slave);
    let Some(pid) = child.process_id() else {
        drop(child.kill());
        return Err(-1);
    };
    let real = began(shared, session, pid as libc::pid_t, Some(input), Some(pair.master));
    let outputs = vec![relay(Some(output), session.conn("0"))];
    feed(shared, session, &real);
    watch(shared, session, real, outputs);
    Ok(())
}

/// Keeps the process `pid` started for `session`, and gives its control socket a reader.
fn began(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    pid: libc::pid_t,
    input: Option<Input>,
    terminal: Option<Box<dyn MasterPty + Send>>,
) -> Arc<Real> {
    let real = Arc::new(Real {
        pid,
        ended: Mutex::new(false),
        input: Mutex::new(input),
        terminal: terminal.map(Mutex::new),
    });
    drop(session.real.set(real.clone()));
    if session.progress.lock().killed {
        real.kill(libc::SIGKILL);
    }
    take_control(shared, session);
    real
}

/// Relays what `from` gives to the websocket `to`, to its end, on a thread of its own.
fn relay(
    from: Option<impl Read + Send + 'static>,
    to: Option<Arc<Conn>>,
) -> Option<JoinHandle<()>> {
    let (mut from, to) = (from?, to?);
    let relaying = move || {
        let mut chunk = [0; 16 * 1024];
        loop {
            match from.read(&mut chunk) {
                Ok(0) => return,
                Ok(count) => to.binary(&chunk[..count]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    };
    let named = thread::Builder::new().name("incus-standin-output".to_owned());
    named.spawn(relaying).ok()
}

/// Gives the process the exec's input, on a thread of its own: a piped one's standard input
/// closes when it ends.
fn feed(shared: &Arc<Shared>, session: &Arc<Session>, real: &Arc<Real>) {
    let (shared, session, real) = (shared.clone(), session.clone(), real.clone());
    let _ = thread::Builder::new()
        .name("incus-standin-input".to_owned())
        .spawn(move || {
            input(&shared, &session, |data| real.write(data));
            if !session.interactive {
                drop(real.input.lock().take());
            }
        });
}

/// Ends the exec once the process has ended and what it wrote has been relayed, on a thread of
/// its own.
fn watch(
    shared: &Arc<Shared>,
    session: &Arc<Session>,
    real: Arc<Real>,
    outputs: Vec<Option<JoinHandle<()>>>,
) {
    let (shared, session) = (shared.clone(), session.clone());
    let _ = thread::Builder::new()
        .name("incus-standin-wait".to_owned())
        .spawn(move || {
            let status = real.wait();
            for output in outputs.into_iter().flatten() {
                drop(output.join());
            }
            finish(&shared, &session, status);
        });
}

#[cfg(test)]
mod tests {
    use crate::testing::Standin;
    use crate::{Command, Config, Piped};

    /// Ends the child of a fork of this process before it becomes the program, as libnotify's
    /// handler did when the fork caught another thread in its one-time setup: a forked child
    /// that never becomes its program ends killed (137). No other test here starts a program.
    extern "C" fn killed() {
        // SAFETY: `raise` is async-signal-safe and touches no memory.
        unsafe { libc::raise(libc::SIGKILL) };
    }

    #[test]
    fn a_program_named_by_its_name_alone_is_spawned_never_forked_from_the_tests_process() {
        // SAFETY: the handler runs in a forked child only, and only raises a signal there.
        unsafe { libc::pthread_atfork(None, None, Some(killed)) };
        let standin = Standin::here("run-spawned").unwrap();
        let command = Command {
            argv: vec!["sleep".to_owned(), "600".to_owned()],
            environment: Config::new(),
            user: 1000,
            group: 1000,
            cwd: "/".to_owned(),
        };
        let Piped { stdin, process, .. } = standin.client().exec("web", &command).unwrap();
        standin.wait_for("pong control");
        process.signal(libc::SIGTERM).unwrap();
        assert_eq!(process.wait(), Ok(128 + libc::SIGTERM));
        drop(stdin);
    }
}
