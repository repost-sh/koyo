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

use koyo_browser_ipc::mach;

use super::link::{Event, Sink};
use super::wire::ENV_LINK;
use crate::blocking::{self, Blocking};

/// The port the server listens on unless the environment names another ([`ENV_PORT`]).
pub const PORT: u16 = 6274;
/// The environment variable that names the server's port for a Koyo that isn't the released
/// one, as `KOYO_DATA_DIR` names its data: two Koyos on one Mac each need a port of their own
/// (`script/bundle`).
pub const ENV_PORT: &str = "KOYO_EDITOR_PORT";
/// The cookie code-server knows a signed-in browser by.
pub const COOKIE: &str = "code-server-session";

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
    let bundled = std::env::current_exe().ok().and_then(|executable| {
        Some(executable.parent()?.parent()?.join("Resources/editor-server"))
    });
    let built = cfg!(debug_assertions)
        .then(|| Path::new(env!("KOYO_TARGET_DIR")).join("editor-server"));
    (bundled.into_iter().chain(built)).find(|tree| node_in(tree).is_file())
}

/// The Node the server and its extension hosts run in, which names their processes.
pub fn node_in(tree: &Path) -> PathBuf {
    tree.join("lib/node")
}

/// The single-process launcher built alongside the companion extension, which skips
/// code-server's parent wrapper process to halve server RAM and startup time.
fn launcher_in(tree: &Path) -> PathBuf {
    tree.join("lib/vscode/extensions/koyo-editor/launch.js")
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
    end_left_over(&named, &launch.tree, may);
    if TcpListener::bind((Ipv4Addr::LOCALHOST, launch.port)).is_err() {
        return Err(Failed::PortTaken(launch.port));
    }
    seed_settings(&launch.dir, may)?;
    let secret = koyo_browser_ipc::client::token()?;
    let config = launch.dir.join("config.yaml");
    write_config(&config, launch, &secret, may)?;
    let log = fs::File::create(launch.dir.join("server.log"))?;
    let launcher = launcher_in(&launch.tree);
    let mut command = Command::new(node_in(&launch.tree));
    if launcher.is_file() {
        command.arg(&launcher).arg(&launch.tree);
    } else {
        command.arg(&launch.tree);
    }
    let mut child = command
        .arg("--config")
        .arg(&config)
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
        let request = format!(
            "GET /version HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {COOKIE}={secret}\r\nConnection: close\r\n\r\n"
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

/// The settings a workbench starts with, where an extension's defaults don't reach: the ones
/// VS Code keeps to the person's own settings, and the ones it reads before any extension has
/// said its defaults, which the first load would otherwise show without. No menu button, no
/// AI chat and its side bar, no welcome page, no telemetry, and no asking before it closes:
/// in a browser's tab the workbench asks "Leave site?" of whoever closes it with a key held,
/// which a ⌘Q pressed in the Editor would meet. They're the person's settings from then on:
/// the file is written only where there is none, with the folder the server keeps its own
/// socket in, which it expects to find.
fn seed_settings(dir: &Path, _: Blocking<'_>) -> io::Result<()> {
    let user = dir.join("user/User");
    fs::create_dir_all(&user)?;
    let settings = user.join("settings.json");
    if settings.exists() {
        return Ok(());
    }
    let seeded = serde_json::json!({
        "window.menuBarVisibility": "hidden",
        "window.confirmBeforeClose": "never",
        "chat.disableAIFeatures": true,
        "workbench.secondarySideBar.defaultVisibility": "hidden",
        "workbench.statusBar.visible": false,
        "workbench.startupEditor": "none",
        "telemetry.telemetryLevel": "off",
    });
    let text = serde_json::to_string_pretty(&seeded).map_err(io::Error::other)?;
    fs::write(settings, text + "\n")
}

/// The server's settings, which code-server reads from one file: where it listens, the
/// secret, where its data goes (VS Code's shared data too, which it would keep in the
/// person's home), and what it leaves out that Koyo has no use for. Only the person may read
/// it.
fn write_config(config: &Path, launch: &Launch, secret: &str, _: Blocking<'_>) -> io::Result<()> {
    let quoted = |text: &str| serde_json::Value::from(text).to_string();
    let path = |name: &str| quoted(&launch.dir.join(name).to_string_lossy());
    let lines = [
        format!("bind-addr: 127.0.0.1:{}", launch.port),
        "auth: password".to_owned(),
        format!("hashed-password: {}", quoted(secret)),
        "cert: false".to_owned(),
        format!("user-data-dir: {}", path("user")),
        format!("extensions-dir: {}", path("extensions")),
        "disable-telemetry: true".to_owned(),
        "disable-update-check: true".to_owned(),
        "disable-workspace-trust: true".to_owned(),
        "disable-getting-started-override: true".to_owned(),
        "disable-file-downloads: true".to_owned(),
        "disable-proxy: true".to_owned(),
        "ignore-last-opened: true".to_owned(),
        "app-name: Koyo".to_owned(),
        "vscode-option:".to_owned(),
        format!("  - {}", quoted(&format!("shared-data-dir={}", launch.dir.join("shared").display()))),
    ];
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(config)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(lines.join("\n").as_bytes())?;
    file.write_all(b"\n")
}

/// Ends the server the file `named` names, when it's one of this build's still running, and
/// waits for it to be gone: a Koyo that crashed left it, and it holds the port.
fn end_left_over(named: &Path, tree: &Path, _: Blocking<'_>) {
    let pid = fs::read_to_string(named)
        .ok()
        .and_then(|pid| pid.trim().parse::<i32>().ok());
    let _ = fs::remove_file(named);
    let Some(pid) = pid.filter(|pid| mach::runs(*pid, &node_in(tree))) else {
        return;
    };
    log::info!("ending the Editor's server an earlier Koyo left (process {pid})");
    let _ = mach::end_and_wait(pid, || signal(pid, libc::SIGKILL), ENDS_WITHIN);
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
    fn the_servers_settings_name_its_port_its_secret_and_its_folders() {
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
        assert!(written.contains("bind-addr: 127.0.0.1:6299\n"));
        assert!(written.contains("hashed-password: \"5ec2e7\"\n"));
        assert!(written.contains("disable-proxy: true\n"));
        assert!(written.contains("ignore-last-opened: true\n"));
        let user = launch.dir.join("user");
        let quoted = serde_json::Value::from(user.to_string_lossy()).to_string();
        assert!(written.contains(&format!("user-data-dir: {quoted}\n")));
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
