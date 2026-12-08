//! The pseudo-terminal a terminal's program runs in, opened and spawned as agent-terminal
//! does with portable-pty, with the environment `docs/terminals.md` 5.3 lists.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, BorrowedFd, RawFd};
use std::path::{Path, PathBuf};

use koyo_term_control::{Handle, Size, WorktreeRef};
use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

use super::integration::{self, Injection};
use crate::host::Host;

/// The program's terminal as the session holds it. Its reads and writes are non-blocking
/// (the reader spins on an empty queue, `docs/terminals.md` 5.3), so it's written to only
/// through `write_all`, which waits for room.
pub struct Pty {
    pub master: Box<dyn MasterPty + Send>,
    writer: Box<dyn Write + Send>,
    pub pid: u32,
}

/// Writes all of `bytes` to the program, waiting for room while it doesn't read.
pub fn write_all(pty: &mut Pty, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match pty.writer.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => bytes = &bytes[n..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                wait_for(descriptor(pty.master.as_ref())?, libc::POLLOUT)?;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    pty.writer.flush()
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
    /// Hangs the program up and waits up to `grace` for it to end, then kills it.
    pub(super) fn end_program(&mut self, grace: std::time::Duration) {
        let Some(pty) = &self.pty else { return };
        let pid = pty.pid;
        let _ = signal_group(pid, libc::SIGHUP);
        if self.exit_rx.recv_timeout(grace).is_err() {
            let _ = signal_group(pid, libc::SIGKILL);
            let _ = self.exit_rx.recv_timeout(std::time::Duration::from_secs(1));
        }
        self.pty = None;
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
    pub cwd: &'a Path,
    /// What the terminal was opened with, over the rest of its environment.
    pub env: &'a BTreeMap<String, String>,
    pub size: Size,
    /// Whether the theme the terminal follows is dark, once one was said.
    pub dark: Option<bool>,
}

/// Starts `start`'s program (or `host`'s login shell when it names none) in its folder at its
/// size, in the environment it gets on `host`.
pub fn spawn(start: &Start<'_>, host: &Host) -> io::Result<Spawned> {
    if !start.cwd.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "the working directory {} doesn't exist",
                start.cwd.display()
            ),
        ));
    }
    let pair = native_pty_system()
        .openpty(pty_size(start.size))
        .map_err(io::Error::other)?;
    let shell = (start.env.get("SHELL")).map_or_else(|| host.shell.clone(), PathBuf::from);
    let asked = match start.command {
        [] => vec![shell.to_string_lossy().into_owned(), "--login".to_owned()],
        command => command.to_vec(),
    };
    let base: Vec<(OsString, OsString)> = (host.base_environment().into_iter())
        .filter(|(key, _)| key.to_str().is_some_and(inherits))
        .collect();
    let (env, injection) = environment(start, &asked, &base, host);
    let mut builder = match (injection.argv, start.command) {
        (Some(injected), _) => {
            CommandBuilder::from_argv(injected.into_iter().map(OsString::from).collect())
        }
        (None, []) => CommandBuilder::new_default_prog(),
        (None, [program, args @ ..]) => {
            let mut builder = CommandBuilder::new(program);
            builder.args(args);
            builder
        }
    };
    builder.env_clear();
    for (key, value) in base {
        builder.env(key, value);
    }
    builder.cwd(start.cwd);
    if start.command.is_empty() {
        builder.env("SHELL", &shell);
    }
    for (key, value) in env {
        builder.env(key, value);
    }
    let child = pair
        .slave
        .spawn_command(builder)
        .map_err(io::Error::other)?;
    drop(pair.slave);
    let reader = reader_of(pair.master.as_ref())?;
    set_nonblocking(reader.as_raw_fd())?;
    let writer = pair.master.take_writer().map_err(io::Error::other)?;
    let pid = child.process_id().unwrap_or(0);
    Ok(Spawned {
        pty: Pty {
            master: pair.master,
            writer,
            pid,
        },
        reader,
        child,
    })
}

/// A copy of `master`'s descriptor for the reader to own: it reads and waits on it for as
/// long as it runs, whatever happens to the master meanwhile.
fn reader_of(master: &dyn MasterPty) -> io::Result<File> {
    let fd = descriptor(master)?;
    // SAFETY: `master` holds `fd` open while it's borrowed here; the copy is the file's own.
    let fd = unsafe { BorrowedFd::borrow_raw(fd) }.try_clone_to_owned()?;
    Ok(File::from(fd))
}

pub fn pty_size(size: Size) -> PtySize {
    PtySize {
        rows: size.rows.max(1),
        cols: size.cols.max(1),
        pixel_width: (u32::from(size.cols) * size.cell_width_px).min(u32::from(u16::MAX)) as u16,
        pixel_height: (u32::from(size.rows) * size.cell_height_px).min(u32::from(u16::MAX)) as u16,
    }
}

/// Whether a program gets `key` of the login shell's environment, or of the daemon's when that
/// couldn't be read: what macOS gives an app started from the Dock or the Finder, and the
/// locale, and none of the rest. The daemon runs with the environment of whatever started it,
/// an app run from a shell or an agent's `koyo mcp`, and what they set (an agent's session
/// markers, a build's variables) isn't the terminal's.
fn inherits(key: &str) -> bool {
    const KEPT: [&str; 10] = [
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "PATH",
        "TMPDIR",
        "LANG",
        "SSH_AUTH_SOCK",
        "COMMAND_MODE",
        "__CF_USER_TEXT_ENCODING",
    ];
    KEPT.contains(&key) || key.starts_with("LC_")
}

/// What the program gets over `base`, what it inherits ([`inherits`]): what identifies the
/// terminal, and the shell integration for `argv`, with the argv it needs when it needs
/// another; `TERM` is Ghostty's own when its terminfo could be written, `xterm-256color`
/// otherwise. `COLORFGBG` says whether the app's theme is `dark`, once it's known.
/// `FORCE_HYPERLINK` says the terminal opens the links a program makes of its text (OSC 8),
/// which programs that don't know `TERM_PROGRAM=Koyo` otherwise print as plain text: Claude
/// Code's `[Image #1]` among them, a link to the picture only where links are said to work.
/// Node's `supports-hyperlinks` takes it before asking whether its output is a terminal, so
/// such a program writes links into a pipe or a file too: the price until they know Koyo.
/// On a host, what its file gives a program started now of Koyo's copies ([`Host::as_host`]):
/// their folder first on `base`'s `PATH`, and each copy's variables, so a `claude` typed there
/// runs Koyo's copy in its own folders, whether the gateway runs or not. Then what the gateway
/// gives it of the pool's account in use ([`Host::start_environment`]), the account's token
/// where the machine's own login is another account, so a Claude Code started in the terminal
/// runs as the account the pool uses.
fn environment(
    start: &Start<'_>,
    argv: &[String],
    base: &[(OsString, OsString)],
    host: &Host,
) -> (Vec<(String, String)>, Injection) {
    let mut env: Vec<(String, String)> = Vec::new();
    match koyo_term_engine::terminfo_dir() {
        Ok(dir) => {
            env.push(("TERM".into(), koyo_term_engine::TERM.into()));
            env.push(("TERMINFO".into(), dir.to_string_lossy().into_owned()));
        }
        Err(error) => {
            log::warn!(
                "no terminfo for {}: {error}; children get xterm-256color",
                koyo_term_engine::TERM
            );
            env.push(("TERM".into(), "xterm-256color".into()));
        }
    }
    let resources = koyo_term_engine::shell_integration_dir().ok();
    if let Some(dir) = &resources {
        env.push((
            "GHOSTTY_RESOURCES_DIR".into(),
            dir.to_string_lossy().into_owned(),
        ));
    }
    env.push(("COLORTERM".into(), "truecolor".into()));
    env.push(("FORCE_HYPERLINK".into(), "1".into()));
    if let Some(dark) = start.dark {
        let colors = if dark { "15;0" } else { "0;15" };
        env.push(("COLORFGBG".into(), colors.into()));
    }
    env.push(("TERM_PROGRAM".into(), "Koyo".into()));
    env.push((
        "TERM_PROGRAM_VERSION".into(),
        env!("CARGO_PKG_VERSION").into(),
    ));
    env.push(("KOYO_TERMINAL".into(), start.handle.as_str().to_owned()));
    if let Some(worktree) = start.worktree {
        env.push((
            "KOYO_WORKTREE".into(),
            worktree.path.to_string_lossy().into_owned(),
        ));
    }
    if let Some(as_host) = host.as_host() {
        let copies = as_host.given.set_over(base).into_iter();
        let lossy = |text: OsString| text.to_string_lossy().into_owned();
        env.extend(copies.map(|(name, value)| (lossy(name), lossy(value))));
    }
    let given = host.start_environment();
    env.extend(given.vars().map(|(name, value)| (name.to_owned(), value.to_owned())));
    for (key, value) in start.env {
        env.push((key.clone(), value.clone()));
    }
    let Some(dir) = &resources else {
        return (env, Injection::default());
    };
    let get = |key: &str| {
        (start.env.get(key).cloned()).or_else(|| {
            let (_, value) = base.iter().find(|(name, _)| name == key)?;
            value.to_str().map(str::to_owned)
        })
    };
    let bash_version = |path: &str| host.bash_version(Path::new(path));
    let mut injection = integration::inject(argv, dir, get, bash_version);
    env.append(&mut injection.env);
    (env, injection)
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
mod tests {
    use super::*;

    use std::io::Read;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    /// What `spawned` prints, a chunk at a time, read on a thread so a test can give up.
    fn printed(spawned: &mut Spawned) -> Receiver<Vec<u8>> {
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
    fn read_until(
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
        Host::new("0", "/koyo".into(), "/data".into(), shell)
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
            cwd,
            env,
            size: Size::cells(200, 100),
            dark: None,
        }
    }

    static HANDLE: std::sync::LazyLock<Handle> =
        std::sync::LazyLock::new(|| Handle("term_test".into()));

    #[test]
    fn a_program_gets_the_login_shells_environment_as_the_app_would() {
        let env = BTreeMap::from([("ASKED_FOR".to_owned(), "yes".to_owned())]);
        let cwd = std::env::current_dir().unwrap();
        let command = ["/bin/sh", "-c", "/usr/bin/env; echo end-of-environment"].map(str::to_owned);
        let mut spawned = spawn(&start(&command, &env, &cwd), &host()).unwrap();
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

    #[test]
    fn an_empty_command_is_the_login_shell() {
        let env = BTreeMap::from([("SHELL".to_owned(), "/bin/sh".to_owned())]);
        let cwd = std::env::current_dir().unwrap();
        let start = Start {
            size: Size::cells(80, 24),
            ..start(&[], &env, &cwd)
        };
        let mut spawned = spawn(&start, &host()).unwrap();
        let printed = printed(&mut spawned);
        let mut seen = Vec::new();
        let ready = read_until(&printed, &mut seen, |text| text.trim_end().ends_with('$'));
        if ready {
            write_all(&mut spawned.pty, b"echo \"zero=$0\"; exit\n").unwrap();
        }
        let answered = ready && read_until(&printed, &mut seen, |text| text.contains("zero=-sh"));
        let _ = spawned.child.kill();
        let _ = spawned.child.wait();
        let seen = String::from_utf8_lossy(&seen);
        assert!(ready, "the shell showed no prompt: {seen:?}");
        assert!(answered, "not a login shell: {seen:?}");
    }
}
