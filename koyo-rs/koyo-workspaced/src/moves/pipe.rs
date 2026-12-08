//! The connection commits are fetched over from another host (`docs/hosts.md` H8): a move's, from
//! its source, or a new worktree's base, from a host that has the project (6.4). Only the host
//! that serves the fetch opens it, so a move needs only the direction from its source to its
//! destination (`docs/remote.md` 9.2). It connects to the fetching host's service through its
//! gateway and says `pack` for the fetch; the fetching host's `git fetch` reaches it through this
//! program's pipe mode (`helper`), which connects to the fetching host's own service and says
//! `join`. That service then answers both and pours each one's bytes into the other until each
//! side ends; the serving host serves the fetch with `upload-pack` on its end, asking for the
//! `GIT_PROTOCOL` git started the pipe with. Whichever of the two arrives first waits for the
//! other a while, no longer.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::net::Shutdown;
use std::os::fd::AsFd as _;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use koyo_frame::lines::{FrameError, read_frame, write_frame};
use koyo_gateway_control::DeviceId;
use koyo_git::Repo;
use koyo_workspace_control::protocol::{MAX_CLIENT_FRAME, MAX_SERVER_FRAME};
use koyo_workspace_control::{ClientError, ClientFrame, FetchId, Hello, ServerFrame};
use parking_lot::{Condvar, Mutex};

use super::reach;
use crate::connection::{Writer, refuse};
use crate::service::Service;

/// How long the source's connection and the fetch's wait for each other.
const WAIT: Duration = Duration::from_secs(30);

/// The fetches that joined, each until the serving host's connection for it takes it.
#[derive(Default)]
pub struct Pipes {
    joining: Mutex<HashMap<FetchId, Joining>>,
    changed: Condvar,
}

/// A fetch's connection, joined.
struct Joining {
    /// The `GIT_PROTOCOL` the fetch asks for.
    protocol: Option<String>,
    reader: BufReader<UnixStream>,
    writer: Arc<Writer>,
}

impl Pipes {
    /// Hands the connection of the fetch `id` to the serving host's, waiting until it takes it;
    /// given back when it doesn't come in time.
    fn join(&self, id: &FetchId, joining: Joining) -> Result<(), Joining> {
        let deadline = Instant::now() + WAIT;
        let mut waiting = self.joining.lock();
        waiting.insert(id.clone(), joining);
        self.changed.notify_all();
        while waiting.contains_key(id) {
            if self.changed.wait_until(&mut waiting, deadline).timed_out() {
                return waiting.remove(id).map_or(Ok(()), Err);
            }
        }
        Ok(())
    }

    /// The connection of the fetch `id`, once it joins; none when it doesn't in time.
    fn take(&self, id: &FetchId) -> Option<Joining> {
        let deadline = Instant::now() + WAIT;
        let mut waiting = self.joining.lock();
        loop {
            if let Some(joining) = waiting.remove(id) {
                self.changed.notify_all();
                return Some(joining);
            }
            if self.changed.wait_until(&mut waiting, deadline).timed_out() {
                let joining = waiting.remove(id);
                self.changed.notify_all();
                return joining;
            }
        }
    }
}

/// Serves the serving host's connection for the fetch `id`, which said `pack`: once the fetch
/// joins, answers both, then carries the bytes of each to the other.
pub fn carry(
    service: &Service,
    reader: BufReader<UnixStream>,
    writer: &Writer,
    id: &FetchId,
) -> Result<(), FrameError> {
    let Some(joining) = service.moves.pipes.take(id) else {
        return refuse(writer, &format!("The fetch {id} didn't come in time."));
    };
    joining.writer.send(&ServerFrame::Joined)?;
    writer.send(&ServerFrame::Fetching {
        protocol: joining.protocol,
    })?;
    Ok(splice(reader, joining.reader)?)
}

/// Serves the connection of the fetch `id`, which said `join`: hands it to the serving host's
/// connection, which carries it from then on, or refuses it when that doesn't come in time.
pub fn join(
    service: &Service,
    reader: BufReader<UnixStream>,
    writer: &Arc<Writer>,
    id: &FetchId,
    protocol: Option<String>,
) -> Result<(), FrameError> {
    let joining = Joining {
        protocol,
        reader,
        writer: Arc::clone(writer),
    };
    match service.moves.pipes.join(id, joining) {
        Ok(()) => Ok(()),
        Err(joining) => refuse(
            &joining.writer,
            "The connection the fetch goes over didn't come in time.",
        ),
    }
}

/// Pours what each of two connections reads into the other until each ends, ending the other's
/// writing then, with no time limit on a write: git on either side may take its time.
fn splice(one: BufReader<UnixStream>, other: BufReader<UnixStream>) -> io::Result<()> {
    let into_one = one.get_ref().try_clone()?;
    let into_other = other.get_ref().try_clone()?;
    into_one.set_write_timeout(None)?;
    into_other.set_write_timeout(None)?;
    std::thread::scope(|scope| {
        scope.spawn(|| pour(one, &into_other));
        pour(other, &into_one);
    });
    Ok(())
}

/// Copies `from` into `to` until `from` ends, then ends `to`'s writing.
fn pour(mut from: impl Read, mut to: &UnixStream) {
    if let Err(error) = io::copy(&mut from, &mut to) {
        log::debug!("a move's connection ended: {error}");
    }
    let _ = to.shutdown(Shutdown::Write);
}

/// Opens the connection of the fetch `id` to the service on `to`, and serves the fetch from
/// `repo` on it once the fetch there joins, on a thread of its own.
pub fn serve_pack(service: &Service, to: DeviceId, repo: Repo, id: &FetchId) -> io::Result<()> {
    let stream = reach::open(&service.gateway, to).map_err(io::Error::other)?;
    let hello = Hello::new(service.release.clone());
    let id = id.clone();
    std::thread::Builder::new()
        .name(format!("pack-{id}"))
        .spawn(move || match serve(&stream, &hello, &repo, &id) {
            Ok(()) => log::info!("the fetch {id} was served"),
            Err(error) => log::warn!("the fetch {id} wasn't served: {error}"),
        })
        .map(drop)
}

impl Service {
    /// The words after this program's own that run it as the pipe the fetch `id` goes through
    /// to this service (`helper`).
    pub(super) fn pipe_words(&self, id: &FetchId) -> Vec<OsString> {
        let socket = self.store.lock().dir().socket();
        let mut words: Vec<OsString> = self.own.words.iter().map(OsString::from).collect();
        words.extend([
            OsString::from("pipe"),
            socket.into_os_string(),
            OsString::from(&id.0),
        ]);
        words
    }
}

/// Says `hello` and `pack` for the fetch `id` on `stream`, then serves the fetch from `repo`
/// with the `GIT_PROTOCOL` it asks for.
fn serve(stream: &UnixStream, hello: &Hello, repo: &Repo, id: &FetchId) -> Result<(), String> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|error| error.to_string())?);
    greet(stream, &mut reader, hello)?;
    let pack = ClientFrame::Pack { fetch: id.clone() };
    write_frame(&mut &*stream, &pack, MAX_CLIENT_FRAME).map_err(said)?;
    let protocol = match read_frame(&mut reader, MAX_SERVER_FRAME) {
        Ok(Some(ServerFrame::Fetching { protocol })) => protocol,
        answer => return Err(unexpected(answer)),
    };
    let served = repo.serve_fetch(protocol.as_deref(), reader, stream);
    let _ = stream.shutdown(Shutdown::Write);
    served.map_err(|error| error.message)
}

/// Runs this program as the pipe a fetch from another host goes through, with `args` naming the
/// fetching host's service's socket and the fetch: joins the serving host's connection there,
/// then carries what git writes to it and what comes back, each piece as it comes, past the line
/// buffer of standard output: git waits on packets that end in no newline. It ends when the
/// serving host's side does, which is after git's side ended, or when the connection is lost.
pub fn helper(release: &str, mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let (Some(socket), Some(id), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: pipe <socket> <fetch>".to_owned());
    };
    let stream = koyo_daemon::connect(Path::new(&socket))
        .map_err(|error| format!("couldn't reach {socket}: {error}"))?;
    let mut reader = BufReader::new(stream.try_clone().map_err(|error| error.to_string())?);
    greet(&stream, &mut reader, &Hello::new(release))?;
    let join = ClientFrame::Join {
        fetch: FetchId(id),
        protocol: std::env::var("GIT_PROTOCOL").ok(),
    };
    write_frame(&mut &stream, &join, MAX_CLIENT_FRAME).map_err(said)?;
    match read_frame(&mut reader, MAX_SERVER_FRAME) {
        Ok(Some(ServerFrame::Joined)) => {}
        answer => return Err(unexpected(answer)),
    }
    let into = stream.try_clone().map_err(|error| error.to_string())?;
    std::thread::Builder::new()
        .name("pipe-in".to_owned())
        .spawn(move || pour(io::stdin().lock(), &into))
        .map_err(|error| error.to_string())?;
    let out = io::stdout().as_fd().try_clone_to_owned();
    let mut out = File::from(out.map_err(|error| error.to_string())?);
    let copied = io::copy(&mut reader, &mut out);
    copied.map(drop).map_err(|error| error.to_string())
}

/// Says `hello` on `stream` and reads the welcome.
fn greet(
    mut stream: &UnixStream,
    reader: &mut BufReader<UnixStream>,
    hello: &Hello,
) -> Result<(), String> {
    let hello = ClientFrame::Hello(hello.clone());
    write_frame(&mut stream, &hello, MAX_CLIENT_FRAME).map_err(said)?;
    match read_frame(reader, MAX_SERVER_FRAME) {
        Ok(Some(ServerFrame::Welcome(_))) => Ok(()),
        Ok(Some(ServerFrame::Behind { behind, .. })) => Err(behind.to_string()),
        answer => Err(unexpected(answer)),
    }
}

/// What the service said in place of the answer expected.
fn unexpected(answer: Result<Option<ServerFrame>, FrameError>) -> String {
    match answer {
        Ok(Some(ServerFrame::Error { error, .. })) => error.message,
        Ok(Some(other)) => format!("the service answered {other:?}"),
        Ok(None) => "the service hung up".to_owned(),
        Err(error) => said(error),
    }
}

/// A frame that couldn't be read or written, as the person reads it.
fn said(error: FrameError) -> String {
    ClientError::from(error).to_string()
}
