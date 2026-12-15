//! A worktree's Editor's server as a process: code-server, from the tree of the host's install,
//! started where the worktree is, listening on a socket only the service's user reaches, in the
//! environment of a login shell, its log in `server.log` in its folder. On the host it leads a
//! process group of its own, named in `server.pid`, so one a service that died left is ended
//! before the next starts; in a container it's Koyo's exec there, which Incus ends with the
//! service, reached on the host through the container's `koyo-editor` device. It's ready once
//! `GET /healthz` on its socket answers 200.

use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_daemon::editor::{self, Listen, wire::ENV_LINK};
use koyo_incus::Config;
use koyo_place::{Exec, Running, Shell};
use parking_lot::Mutex;

use super::Where;
use super::link::Links;
use crate::service::Service;

/// How long a server may take to end once asked, before it's killed.
const ENDS_WITHIN: Duration = Duration::from_secs(3);
/// How often a start looks again.
const LOOK: Duration = Duration::from_millis(50);

/// A server that runs.
pub enum Server {
    /// On the host: its process, which leads a group of its own.
    Here(Mutex<Child>),
    /// In a container: Koyo's exec there.
    Contained(Running),
}

/// Starts the server of the worktree at `place` from `tree`, its folder `dir`, for start
/// `start`, its workbenches linking to `links`, and waits until it's ready: it, and the secret
/// its pages carry; else why it didn't start.
pub fn start(
    service: &Arc<Service>,
    (tree, dir): (&Path, &Path),
    place: &Where,
    (start, links): (u64, Arc<Links>),
) -> Result<(Server, String), String> {
    let within = service.editors.within;
    let folder = || -> io::Result<()> {
        fs::create_dir_all(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
    };
    folder().map_err(|error| format!("Couldn't make its folder: {error}"))?;
    let secret = secret().map_err(|error| error.to_string())?;
    links
        .listen(&dir.join("link.sock"))
        .map_err(|error| format!("Couldn't listen for its workbenches: {error}"))?;
    let server = match place {
        Where::Here { .. } => here(tree, dir, &secret),
        Where::Contained { name, path } => contained(service, (tree, dir), (name, path), &secret),
    };
    let server = server.inspect_err(|_| links.close())?;
    log::info!("the Editor of {} starts ({start})", place.path().display());
    match ready(&server, dir, within) {
        Ok(()) => Ok((server, secret)),
        Err(why) => {
            server.stop();
            links.close();
            Err(why)
        }
    }
}

/// Starts the server on this host, in its folder, as the settings there say.
fn here(tree: &Path, dir: &Path, secret: &str) -> Result<Server, String> {
    let failed = |error: io::Error| error.to_string();
    let named = dir.join("server.pid");
    editor::end_left_over(&named, &editor::node_in(tree), ENDS_WITHIN);
    let socket = dir.join("server.sock");
    let _ = fs::remove_file(&socket);
    let settings = dir.join("user/User/settings.json");
    if !settings.exists() {
        fs::create_dir_all(dir.join("user/User")).map_err(failed)?;
        fs::write(&settings, editor::settings()).map_err(failed)?;
    }
    let config = dir.join("config.yaml");
    let text = editor::config(&Listen::Socket(socket), secret, dir);
    private(&config, text.as_bytes()).map_err(failed)?;
    let login = koyo_daemon::login::of_user()?;
    let log = fs::File::create(dir.join("server.log")).map_err(failed)?;
    let argv = editor::argv(tree, &config);
    let child = Command::new(&argv[0])
        .args(&argv[1..])
        .env_clear()
        .envs(login)
        .env(ENV_LINK, dir.join("link.sock"))
        .env("NODE_COMPILE_CACHE", dir.join("v8-cache"))
        .current_dir(dir)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(failed)?)
        .stderr(log)
        .spawn()
        .map_err(failed)?;
    fs::write(&named, child.id().to_string()).map_err(failed)?;
    Ok(Server::Here(Mutex::new(child)))
}

/// Starts the server in the worktree's container `name`, at `worktree` there, in a login shell,
/// its settings in `<home>/.koyo/editor`, which the container's devices join to `dir` here.
fn contained(
    service: &Arc<Service>,
    (tree, dir): (&Path, &Path),
    (name, worktree): (&str, &Path),
    secret: &str,
) -> Result<Server, String> {
    let container = service.places.container(name);
    let incus = |error: koyo_incus::IncusError| error.to_string();
    let inside = Path::new(container.home()).join(".koyo/editor");
    let config = inside.join("config.yaml");
    let text = editor::config(&Listen::Socket(inside.join("server.sock")), secret, &inside);
    let path = |path: &Path| path.to_string_lossy().into_owned();
    container.write(&path(&config), text.as_bytes(), 0o600).map_err(incus)?;
    let settings = path(&inside.join("user/User/settings.json"));
    if container.read(&settings).map_err(incus)?.is_none() {
        for folder in ["user", "user/User"] {
            let folder = path(&inside.join(folder));
            container.make_folder(&folder, 0o700).map_err(incus)?;
        }
        container
            .write(&settings, editor::settings().as_bytes(), 0o600)
            .map_err(incus)?;
    }
    let argv: Vec<String> = (editor::argv(tree, &config).into_iter())
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let environment = Config::from([
        (ENV_LINK.to_owned(), path(&inside.join("link.sock"))),
        ("NODE_COMPILE_CACHE".to_owned(), path(&inside.join("v8-cache"))),
    ]);
    let cwd = path(worktree);
    let exec = Exec {
        argv: &argv,
        cwd: &cwd,
        environment: &environment,
    };
    let piped = container.start(&exec, Shell::Login).map_err(incus)?;
    let log = fs::File::create(dir.join("server.log")).map_err(|error| error.to_string())?;
    for (mut output, name) in [(piped.stdout, "out"), (piped.stderr, "err")] {
        let mut log = log.try_clone().map_err(|error| error.to_string())?;
        std::thread::Builder::new()
            .name(format!("workspace-editor-std{name}"))
            .spawn(move || io::copy(&mut output, &mut log))
            .map_err(|error| error.to_string())?;
    }
    Ok(Server::Contained(piped.running))
}

/// Waits until `server` answers on its socket in `dir`, within `within`, or has ended: why it
/// didn't start then, as the last line it logged says.
fn ready(server: &Server, dir: &Path, within: Duration) -> Result<(), String> {
    let socket = dir.join("server.sock");
    let started = Instant::now();
    loop {
        if healthy(&socket) {
            return Ok(());
        }
        if server.ended() {
            return Err(last_words(dir));
        }
        if started.elapsed() > within {
            return Err(format!("Its server didn't listen within {} s.", within.as_secs()));
        }
        std::thread::park_timeout(LOOK);
    }
}

/// Whether the server on `socket` answers `GET /healthz` with 200.
fn healthy(socket: &Path) -> bool {
    let Ok(mut stream) = koyo_daemon::connect(socket) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let asked = stream.write_all(b"GET /healthz HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
    let mut head = [0u8; 12];
    asked.is_ok() && stream.read_exact(&mut head).is_ok() && head.ends_with(b" 200")
}

/// What the server last wrote to its log in `dir`.
fn last_words(dir: &Path) -> String {
    let log = fs::read_to_string(dir.join("server.log")).unwrap_or_default();
    let last = log.lines().rev().find(|line| !line.trim().is_empty());
    last.map_or_else(|| "Its server stopped as it started.".to_owned(), str::to_owned)
}

/// Writes `bytes` to `path`, which only the service's user may read.
fn private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.write_all(bytes)
}

/// A start's secret: 32 random bytes, in hex.
fn secret() -> io::Result<String> {
    let bytes = koyo_gateway_control::random::<32>()?;
    Ok(bytes.iter().fold(String::with_capacity(64), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    }))
}

impl Server {
    /// Whether it has ended.
    fn ended(&self) -> bool {
        match self {
            Server::Here(child) => matches!(child.lock().try_wait(), Ok(Some(_)) | Err(_)),
            Server::Contained(_) => false,
        }
    }

    /// Waits until it ends.
    pub fn wait(&self) {
        match self {
            Server::Here(_) => {
                while !self.ended() {
                    std::thread::park_timeout(Duration::from_millis(200));
                }
            }
            Server::Contained(running) => {
                let _ = running.wait();
            }
        }
    }

    /// Ends it and what it started: asked first, killed if it hasn't gone in time.
    pub fn stop(&self) {
        match self {
            Server::Here(child) => {
                let group = rustix::process::Pid::from_raw(child.lock().id().cast_signed());
                let signal = |signal| {
                    if let Some(group) = group {
                        let _ = rustix::process::kill_process_group(group, signal);
                    }
                };
                signal(rustix::process::Signal::TERM);
                let asked = Instant::now();
                while !self.ended() && asked.elapsed() < ENDS_WITHIN {
                    std::thread::park_timeout(LOOK);
                }
                signal(rustix::process::Signal::KILL);
            }
            Server::Contained(running) => {
                let _ = running.signal("TERM");
                std::thread::park_timeout(ENDS_WITHIN);
                let _ = running.signal("KILL");
            }
        }
    }
}
