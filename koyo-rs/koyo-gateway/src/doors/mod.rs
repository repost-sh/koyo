//! The containers' doors (DESIGN 4, part D): for each Cloud worktree's container, a socket in the
//! gateway's `doors` folder, `<name>.sock`, which the container's proxy device makes its
//! `<data>/gateway/door.sock`. It's the container's one way out to Koyo, HTTP/2 as the hosts
//! socket is, each call passed on by its package:
//!
//! - `koyo.term.v1` and `koyo.chat.v1` to the forwarded sockets of the terminal daemon and the
//!   agent host, naming the container as their caller (`koyo-caller: container <name>`) over
//!   whatever the call named, so the terminal daemon holds the call to the container's worktree
//!   and the agent host takes a CLI chat's report only of that container's chats;
//! - `koyo.app.v1` to the app of the window that acts for the chat the call names (`app`);
//! - any other package is `UNIMPLEMENTED`, gRPC's own answer for a service the door doesn't have.
//!
//! The workspace service opens a door as it makes or starts a container and closes it as it
//! removes one (`OpenDoor`, `CloseDoor`). The folder is the record of the doors open: a gateway
//! starting listens on each socket in it, the claim on its folder making any socket there one a
//! gateway gone left, which it replaces. A door closed ends the connections it took.

mod app;

use std::collections::HashMap;
use std::convert::Infallible;
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use koyo_rpc::Caller;
use koyo_rpc::serve::{KEEPALIVE, KEEPALIVE_TIMEOUT};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, watch};
use tokio::task::JoinHandle;
use tonic::Status;
use tonic::body::Body;

use crate::front::proxy::{Proxy, package};
use crate::gateway::Gateway;

/// The packages a door passes on to this machine's daemons, naming the container as the caller.
const TO_DAEMONS: [&str; 2] = ["koyo.term.v1", "koyo.chat.v1"];
/// The package a door passes on to the app of the window that acts for a call's chat.
const TO_APP: &str = "koyo.app.v1";

/// How long a door waits to take callers again when the system gave it none, as when the process
/// is out of descriptors.
const STARVED_WAIT: Duration = Duration::from_secs(1);

/// A door listening: what takes its connections, and what ends them as it closes.
struct Open {
    accepting: JoinHandle<()>,
    _closing: watch::Sender<()>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

/// The doors open, by their container. A door is opened and closed under the lock, so a socket is
/// made, replaced or taken away by one call at a time.
#[derive(Default)]
pub struct Doors {
    open: Mutex<HashMap<String, Open>>,
}

impl Doors {
    /// Listens on the door of the container `name` from now on: a door open already stays as it
    /// is; a socket a gateway gone left is replaced.
    ///
    /// # Errors
    /// `INVALID_ARGUMENT` for a name that isn't a container's; `INTERNAL` when the socket can't be
    /// made.
    pub async fn open(gateway: &Arc<Gateway>, name: &str) -> Result<(), Status> {
        if !is_name(name) {
            return Err(Status::invalid_argument(format!(
                "{name:?} isn't a container's name: letters, digits and dashes."
            )));
        }
        let mut open = gateway.doors.open.lock().await;
        if open.contains_key(name) {
            return Ok(());
        }
        let path = gateway.config.dir.door(name);
        let made = koyo_rpc::call::blocking(move || made(&path)).await?;
        let listener = made
            .and_then(|listener| {
                listener.set_nonblocking(true)?;
                UnixListener::from_std(listener)
            })
            .map_err(|error| {
                Status::internal(format!("The door of {name} couldn't be made: {error}"))
            })?;
        let (closing, closed) = watch::channel(());
        let accepting = tokio::spawn(accept(
            Arc::clone(gateway),
            name.to_owned(),
            listener,
            closed,
        ));
        open.insert(
            name.to_owned(),
            Open {
                accepting,
                _closing: closing,
            },
        );
        log::info!("opened the door of {name}");
        Ok(())
    }

    /// Stops listening on the door of the container `name`, ends the connections it took, and
    /// takes its socket away. A door that isn't open is closed already.
    ///
    /// # Errors
    /// `INVALID_ARGUMENT` for a name that isn't a container's; `INTERNAL` when the socket can't be
    /// taken away.
    pub async fn close(gateway: &Arc<Gateway>, name: &str) -> Result<(), Status> {
        if !is_name(name) {
            return Err(Status::invalid_argument(format!(
                "{name:?} isn't a container's name: letters, digits and dashes."
            )));
        }
        let mut open = gateway.doors.open.lock().await;
        drop(open.remove(name));
        let path = gateway.config.dir.door(name);
        let removed = koyo_rpc::call::blocking(move || match std::fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        })
        .await?;
        removed.map_err(|error| {
            Status::internal(format!(
                "The door of {name} couldn't be taken away: {error}"
            ))
        })?;
        drop(open);
        log::info!("closed the door of {name}");
        Ok(())
    }

    /// Listens again on every door the folder records, as the gateway starts: a door that can't be
    /// made leaves the others theirs.
    pub async fn reopen(gateway: &Arc<Gateway>) {
        let folder = gateway.config.dir.doors();
        let listed = koyo_rpc::call::blocking(move || std::fs::read_dir(folder)).await;
        let entries = match listed {
            Ok(Ok(entries)) => entries,
            Ok(Err(error)) if error.kind() == io::ErrorKind::NotFound => return,
            Ok(Err(error)) => return log::error!("couldn't read the doors folder: {error}"),
            Err(error) => return log::error!("couldn't read the doors folder: {error}"),
        };
        let names: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let file = entry.file_name().into_string().ok()?;
                file.strip_suffix(".sock").map(str::to_owned)
            })
            .collect();
        for name in names {
            if let Err(error) = Doors::open(gateway, &name).await {
                log::error!(
                    "couldn't open the door of {name} again: {}",
                    error.message()
                );
            }
        }
    }

    /// Stops listening on every door, and ends the connections they took; the sockets stay, the
    /// record of the doors to open as the gateway starts again. Waits for a door being opened or
    /// closed, so it's called where waiting is fine, off the runtime.
    pub fn stop(&self) {
        self.open.blocking_lock().clear();
    }
}

/// The socket at `path`, its folder made this user's alone if it wasn't there, one a gateway
/// gone left replaced, made this user's alone (0600).
fn made(path: &Path) -> io::Result<std::os::unix::net::UnixListener> {
    if let Some(folder) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let listener = koyo_daemon::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

/// Whether `text` is a container's name: letters, digits and dashes.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Takes the connections of the door of `name`, each served until it ends or the door closes.
async fn accept(
    gateway: Arc<Gateway>,
    name: String,
    listener: UnixListener,
    closed: watch::Receiver<()>,
) {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(serve(
                    Arc::clone(&gateway),
                    name.clone(),
                    stream,
                    closed.clone(),
                ));
            }
            Err(error) => {
                log::warn!("the door of {name} took no caller: {error}");
                tokio::time::sleep(STARVED_WAIT).await;
            }
        }
    }
}

/// Serves `stream`, a connection the door of `name` took, as HTTP/2 until it ends or the door
/// closes: the connections it opened to the daemons end with it.
async fn serve(
    gateway: Arc<Gateway>,
    name: String,
    stream: UnixStream,
    mut closed: watch::Receiver<()>,
) {
    let (ending, ended) = watch::channel(());
    let door = Way {
        proxy: Proxy::new(&gateway, &Caller::Container(name.clone()), ended),
        gateway,
        name,
    };
    let mut builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
    builder
        .timer(TokioTimer::new())
        .keep_alive_interval(KEEPALIVE)
        .keep_alive_timeout(KEEPALIVE_TIMEOUT)
        .max_concurrent_streams(None);
    let service = service_fn(move |request| door.clone().pass(request));
    let connection = builder.serve_connection(TokioIo::new(stream), service);
    tokio::select! {
        served = connection => {
            if let Err(error) = served {
                log::debug!("a connection to a door ended: {error}");
            }
        }
        _ = closed.changed() => {}
    }
    drop(ending);
}

/// What a door's connection passes its calls to.
#[derive(Clone)]
struct Way {
    gateway: Arc<Gateway>,
    /// The container whose door it is.
    name: String,
    /// The connection's calls to this machine's daemons.
    proxy: Proxy,
}

impl Way {
    /// The answer to `request`, from where its package goes.
    async fn pass(self, request: Request<Incoming>) -> Result<Response<Body>, Infallible> {
        let package = package(request.uri().path()).to_owned();
        if TO_DAEMONS.contains(&package.as_str()) {
            return Ok(self.proxy.pass(&package, request).await);
        }
        if package == TO_APP {
            return Ok(app::pass(&self.gateway, &self.name, request).await);
        }
        let unoffered = format!("A container's door passes on no {package}.");
        Ok(Status::unimplemented(unoffered).into_http())
    }
}
