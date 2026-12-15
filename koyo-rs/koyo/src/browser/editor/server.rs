//! The Editor's server as a process: code-server, the build of VS Code's server Koyo ships
//! (`script/editor-server`), one for every worktree's workbench. It listens on this Mac alone,
//! on a port that's the same at each start, so the workbench finds what it kept under its
//! address, and lets in only who holds the secret made for this start, which the Editor's
//! pages carry as a cookie. It runs in the environment the person's login shell has, as their
//! terminals do, so what extensions start finds the tools on their `PATH`. Its settings, its
//! extensions and its log are in a folder of Koyo's data; the folder also names the process,
//! so a server a crashed Koyo left is ended before the next one starts.

use std::fmt;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use koyo_daemon::editor::{self, Listen};

use super::link::{Event, Sink};
use koyo_daemon::editor::wire::ENV_LINK;
use crate::blocking::{self, Blocking};

/// The port the server listens on unless the environment names another ([`ENV_PORT`]).
pub const PORT: u16 = 6274;
/// The environment variable that names the server's port for a Koyo that isn't the released
/// one, as `KOYO_DATA_DIR` names its data: two Koyos on one Mac each need a port of their own
/// (`script/bundle`).
pub const ENV_PORT: &str = "KOYO_EDITOR_PORT";
/// How long the server may take to listen.
const LISTENS_WITHIN: Duration = Duration::from_secs(30);
/// How long the server may take to end: once asked, before it's killed; once killed, before
/// its port is tried all the same.
const ENDS_WITHIN: Duration = Duration::from_secs(3);
/// How often a start or a stop looks again.
const LOOK: Duration = Duration::from_millis(10);
/// How long the warm-up request may take before it's let go.
const WARM_TIMEOUT: Duration = Duration::from_secs(10);

/// What a start needs: the server's tree, the folder its data goes in, and its port.
#[derive(Clone, Debug)]
pub struct Launch {
    /// The server's assembled tree, whose `lib/node` runs it directly.
    pub tree: PathBuf,
    /// The Editor's folder in Koyo's data.
    pub dir: PathBuf,
    pub port: u16,
}

/// Why the server didn't start, as the Editor's pane says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    /// This build of Koyo carries no server.
    Missing,
    /// Another program listens on the server's port.
    PortTaken(u16),
    /// It couldn't be started, or went before it listened.
    Other(String),
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failed::Missing => f.write_str("The Editor isn't in this build of Koyo."),
            Failed::PortTaken(port) => write!(
                f,
                "The Editor can't start: another program on this Mac is using port {port}."
            ),
            Failed::Other(why) => write!(f, "The Editor couldn't start: {why}"),
        }
    }
}

impl From<io::Error> for Failed {
    fn from(error: io::Error) -> Self {
        Failed::Other(error.to_string())
    }
}

/// The server's address, which its pages load from and its cookie is for.
pub fn address(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

/// The port the environment asks for, or the released Koyo's.
pub fn port() -> u16 {
    std::env::var(ENV_PORT)
        .ok()
        .and_then(|port| port.parse().ok())
        .unwrap_or(PORT)
}

/// The server's tree in this build: inside the bundle, or for a debug build that isn't
/// bundled with it, where `script/editor-server` assembles it. A test has none: it starts no
/// server.
pub fn tree(_: Blocking<'_>) -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    editor::tree(&std::env::current_exe().ok()?)
}

/// A server that runs.
pub struct Process {
    /// Its process, which leads a group of its own with what it started.
    pid: i32,
    /// Set once it has ended.
    gone: Arc<AtomicBool>,
    /// The file that names it while it runs.
    named: PathBuf,
}

/// A server that listens, the secret its pages carry, and the port it listens on.
pub struct Started {
    pub process: Process,
    pub secret: String,
    pub port: u16,
}

/// Makes the Editor's folder in Koyo's data, which only the person may look in: the secret
/// and the link's socket are there.
pub fn folder(dir: &Path, _: Blocking<'_>) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

/// Starts the server for start `start` in its folder ([`folder`]), its extension hosts told
/// to link to `socket`, and waits until it listens; `sink` hears once it has ended. A server
/// an earlier Koyo left running out of the same folder is ended first.
pub fn start(
    launch: &Launch,
    socket: &Path,
    (start, sink): (u64, Sink),
    may: Blocking<'_>,
) -> Result<Started, Failed> {
    let named = launch.dir.join("server.pid");
    editor::end_left_over(&named, &editor::node_in(&launch.tree), ENDS_WITHIN);
    if TcpListener::bind((Ipv4Addr::LOCALHOST, launch.port)).is_err() {
        return Err(Failed::PortTaken(launch.port));
    }
    seed_settings(&launch.dir, may)?;
    let secret = koyo_browser_ipc::client::token()?;
    let config = launch.dir.join("config.yaml");
    write_config(&config, launch, &secret, may)?;
    let log = fs::File::create(launch.dir.join("server.log"))?;
    let argv = editor::argv(&launch.tree, &config);
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .env_clear()
        .envs(crate::login_shell::environment(may).iter().cloned())
        .env(ENV_LINK, socket)
        .env("NODE_COMPILE_CACHE", launch.dir.join("v8-cache"))
        .current_dir(&launch.dir)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    let pid = i32::try_from(child.id()).map_err(|error| Failed::Other(error.to_string()))?;
    fs::write(&named, pid.to_string())?;
    let gone = Arc::new(AtomicBool::new(false));
    let ended = gone.clone();
    blocking::thread("editor-server-wait", move |_| {
        let _ = child.wait();
        ended.store(true, Ordering::Release);
        let _ = sink.unbounded_send(Event::Exited { start });
    })?;
    let process = Process { pid, gone, named };
    match listens(&process, launch, may) {
        Ok(stream) => {
            warm_vscode(stream, launch.port, secret.clone());
            Ok(Started {
                process,
                secret,
                port: launch.port,
            })
        }
        Err(failed) => {
            process.stop(may);
            Err(failed)
        }
    }
}

/// Waits until the server takes connections on its port, or has gone, returning the first
/// connected stream.
fn listens(process: &Process, launch: &Launch, may: Blocking<'_>) -> Result<TcpStream, Failed> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, launch.port));
    let started = Instant::now();
    loop {
        if process.gone.load(Ordering::Acquire) {
            return Err(Failed::Other(last_words(&launch.dir, may)));
        }
        if let Ok(stream) = TcpStream::connect_timeout(&address, Duration::from_millis(200)) {
            return Ok(stream);
        }
        if started.elapsed() > LISTENS_WITHIN {
            return Err(Failed::Other("its server took too long to start.".into()));
        }
        std::thread::park_timeout(LOOK);
    }
}

/// Asks the newly listening server for `/version` off the main thread so code-server loads
/// VS Code's server module in parallel with the browser engine starting and opening the page.
fn warm_vscode(mut stream: TcpStream, port: u16, secret: String) {
    let _ = blocking::thread("editor-server-warm", move |_| {
        let _ = stream.set_read_timeout(Some(WARM_TIMEOUT));
        let _ = stream.set_write_timeout(Some(WARM_TIMEOUT));
        let cookie = editor::COOKIE;
        let request = format!(
            "GET /version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}={secret}\r\nConnection: close\r\n\r\n"
        );
        if stream.write_all(request.as_bytes()).is_ok() {
            let mut sink = [0u8; 512];
            while matches!(stream.read(&mut sink), Ok(read) if read > 0) {}
        }
    });
}

/// What the server last wrote to its log, for a start that failed.
fn last_words(dir: &Path, _: Blocking<'_>) -> String {
    let log = fs::read_to_string(dir.join("server.log")).unwrap_or_default();
    let last = log.lines().rev().find(|line| !line.trim().is_empty());
    last.map_or_else(|| "its server stopped as it started.".to_owned(), str::to_owned)
}

/// Writes the settings a workbench starts with (`editor::settings`), only where there are
/// none, with the folder the server keeps its own socket in, which it expects to find.
fn seed_settings(dir: &Path, _: Blocking<'_>) -> io::Result<()> {
    let user = dir.join("user/User");
    fs::create_dir_all(&user)?;
    let settings = user.join("settings.json");
    if settings.exists() {
        return Ok(());
    }
    fs::write(settings, editor::settings())
}

/// The server's settings (`editor::config`), on its port, in a file only the person may read.
fn write_config(config: &Path, launch: &Launch, secret: &str, _: Blocking<'_>) -> io::Result<()> {
    let text = editor::config(&Listen::Port(launch.port), secret, &launch.dir);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(config)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(text.as_bytes())
}

impl Process {
    /// Ends the server and everything it started: asked first, killed if it hasn't gone in
    /// time, and what it started killed with it.
    pub fn stop(self, _: Blocking<'_>) {
        signal(self.pid, libc::SIGTERM);
        let asked = Instant::now();
        while !self.gone.load(Ordering::Acquire) && asked.elapsed() < ENDS_WITHIN {
            std::thread::park_timeout(LOOK);
        }
        signal(self.pid, libc::SIGKILL);
        let _ = fs::remove_file(&self.named);
    }
}

/// Signals the group the process `pid` leads.
fn signal(pid: i32, signal: i32) {
    // SAFETY: a signal to the process group the server was started as the leader of.
    unsafe {
        libc::killpg(pid, signal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_servers_settings_are_for_its_port_and_only_the_person_reads_them() {
        let dir = Path::new(env!("KOYO_TARGET_DIR")).join("tmp/editor-config");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a scratch folder");
        let launch = Launch {
            tree: PathBuf::from("/nowhere"),
            dir: dir.join("An \"Editor\""),
            port: 6299,
        };
        fs::create_dir_all(&launch.dir).expect("the server's folder");
        let config = dir.join("config.yaml");
        blocking::in_test(|may| write_config(&config, &launch, "5ec2e7", may))
            .expect("the settings are written");
        let written = fs::read_to_string(&config).expect("the settings are read");
        assert!(written.starts_with("bind-addr: 127.0.0.1:6299\n"));
        let mode = fs::metadata(&config).expect("the file is there").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_port_taken_is_said_plainly() {
        assert_eq!(
            Failed::PortTaken(6274).to_string(),
            "The Editor can't start: another program on this Mac is using port 6274."
        );
    }
}
