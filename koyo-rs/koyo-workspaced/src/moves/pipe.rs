//! The fetch of commits from another host: a move's, from its source, or a new worktree's base,
//! from a host that has the project. Only the host that serves the fetch opens it, so a move needs
//! only the direction from its source to its destination. It calls the fetching host's service
//! through its gateway, `Pack`, naming the fetch first; the fetching host's `git fetch` reaches
//! its own service through this program's pipe mode (`helper`), `Join`, naming the fetch and the
//! `GIT_PROTOCOL` git started the pipe with. That service then answers both, the source told the
//! `GIT_PROTOCOL` to serve the fetch with by `upload-pack`, and carries each one's bytes to the
//! other until each ends its stream, HTTP/2 pacing them, with no time limit: git on either side
//! may take its time. Whichever of the two arrives first waits for the other [`WAIT`], no longer.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::time::Duration;

use koyo_git::{Repo, relay};
use koyo_proto::workspace::v1 as pb;
use koyo_workspace_control::convert::refusal;
use koyo_workspace_control::{Client, Code, Failure, FetchId, Pack};
use parking_lot::Mutex;
use tokio::sync::{Notify, oneshot};
use tokio::time::Instant;
use tokio_stream::{Stream, StreamExt as _};
use tonic::{Status, Streaming};

use crate::service::Service;

/// How long the source's stream and the fetch's wait for each other.
const WAIT: Duration = Duration::from_secs(30);

/// What the service sends the host that has the commits.
pub type Packed = Pin<Box<dyn Stream<Item = Result<pb::PackResponse, Status>> + Send>>;
/// What the service sends this host's fetch.
pub type Joined = Pin<Box<dyn Stream<Item = Result<pb::JoinResponse, Status>> + Send>>;

/// The fetches that joined, each until the serving host's stream for it takes it.
#[derive(Default)]
pub struct Pipes {
    joining: Mutex<HashMap<FetchId, Joining>>,
    joined: Notify,
}

/// A fetch joined: the `GIT_PROTOCOL` it asks for, what it sends, and where the serving host's
/// stream goes once that takes it.
struct Joining {
    protocol: Option<String>,
    sent: Streaming<pb::JoinRequest>,
    taken: oneshot::Sender<Streaming<pb::PackRequest>>,
}

/// A fetch's place among those joined, given up with its stream: what the serving host didn't
/// take of it goes then.
struct Waiting<'a> {
    pipes: &'a Pipes,
    id: FetchId,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.pipes.joining.lock().remove(&self.id);
    }
}

impl Pipes {
    /// The fetch `id`, once it joins; none when it doesn't in time.
    async fn take(&self, id: &FetchId) -> Option<Joining> {
        let deadline = Instant::now() + WAIT;
        loop {
            let mut joined = pin!(self.joined.notified());
            joined.as_mut().enable();
            if let Some(joining) = self.joining.lock().remove(id) {
                return Some(joining);
            }
            if tokio::time::timeout_at(deadline, joined).await.is_err() {
                return self.joining.lock().remove(id);
            }
        }
    }
}

/// Serves the stream of the host that has the commits, whose first message names its fetch:
/// once the fetch joins, says what it asks for, then carries each one's bytes to the other.
pub async fn pack(
    service: &Arc<Service>,
    mut sent: Streaming<pb::PackRequest>,
) -> Result<Packed, Status> {
    let first = sent.message().await?.and_then(|first| first.kind);
    let Some(pb::pack_request::Kind::Fetch(fetch)) = first else {
        return Err(Status::invalid_argument("a pack's first message names its fetch"));
    };
    let id = FetchId(fetch);
    let Some(joining) = service.moves.pipes.take(&id).await else {
        let late = format!("The fetch {id} didn't come in time.");
        return Err(refusal(&Failure::new(Code::NotFound, late)));
    };
    let _ = joining.taken.send(sent);
    let fetching = pb::PackResponse {
        kind: Some(pb::pack_response::Kind::Fetching(
            pb::pack_response::Fetching {
                protocol: joining.protocol,
            },
        )),
    };
    let fetched = joining.sent.filter_map(|message| match message {
        Ok(pb::JoinRequest {
            kind: Some(pb::join_request::Kind::Data(data)),
        }) => Some(Ok(pb::PackResponse {
            kind: Some(pb::pack_response::Kind::Data(data)),
        })),
        Ok(_) => None,
        Err(status) => Some(Err(status)),
    });
    Ok(Box::pin(tokio_stream::once(Ok(fetching)).chain(fetched)))
}

/// Serves the stream of this host's fetch, whose first message names it: hands it to the
/// serving host's stream, then carries what that sends, or refuses it when that doesn't come in
/// time.
pub async fn join(
    service: &Arc<Service>,
    mut sent: Streaming<pb::JoinRequest>,
) -> Result<Joined, Status> {
    let first = sent.message().await?.and_then(|first| first.kind);
    let Some(pb::join_request::Kind::Joining(joining)) = first else {
        return Err(Status::invalid_argument("a join's first message names its fetch"));
    };
    let id = FetchId(joining.fetch);
    let (taken, mut packed) = oneshot::channel();
    let pipes = &service.moves.pipes;
    let joining = Joining {
        protocol: joining.protocol,
        sent,
        taken,
    };
    pipes.joining.lock().insert(id.clone(), joining);
    let _waiting = Waiting {
        pipes,
        id: id.clone(),
    };
    pipes.joined.notify_waiters();
    let waited = tokio::time::timeout(WAIT, &mut packed).await;
    let packed = match waited {
        Ok(packed) => packed,
        Err(_late) if pipes.joining.lock().remove(&id).is_some() => {
            let late = "The connection the fetch goes over didn't come in time.";
            return Err(refusal(&Failure::new(Code::NotFound, late)));
        }
        Err(_taken) => packed.await,
    };
    let packed = packed.map_err(|_gone| Status::cancelled("the fetch's source let it go"))?;
    let served = packed.filter_map(|message| match message {
        Ok(pb::PackRequest {
            kind: Some(pb::pack_request::Kind::Data(data)),
        }) => Some(Ok(pb::JoinResponse { data })),
        Ok(_) => None,
        Err(status) => Some(Err(status)),
    });
    Ok(Box::pin(served))
}

/// Opens the stream of the fetch `id` to `client`'s service, and serves the fetch from `repo` on
/// it once the fetch there joins, on a thread of its own, which then does `served` to `repo`,
/// however the fetch ended.
pub fn serve_pack(
    client: Client,
    repo: Repo,
    id: &FetchId,
    served: impl FnOnce(&Repo) + Send + 'static,
) -> io::Result<()> {
    let id = id.clone();
    std::thread::Builder::new()
        .name(format!("pack-{id}"))
        .spawn(move || {
            match serve(&client, &repo, &id) {
                Ok(()) => log::info!("the fetch {id} was served"),
                Err(error) => log::warn!("the fetch {id} wasn't served: {error}"),
            }
            served(&repo);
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

/// Opens the fetch `id` on `client`'s service, then serves it from `repo` with the
/// `GIT_PROTOCOL` it asks for.
fn serve(client: &Client, repo: &Repo, id: &FetchId) -> Result<(), String> {
    let Pack {
        protocol,
        incoming,
        outgoing,
    } = client.pack(id).map_err(|error| error.to_string())?;
    let served = repo.serve_fetch(protocol.as_deref(), incoming, outgoing);
    served.map_err(|error| error.message)
}

/// Runs this program as the pipe a fetch from another host goes through, with `args` naming the
/// fetching host's service's socket and the fetch: joins the serving host's stream there, then
/// relays what git writes to it and what comes back ([`relay`]): git waits on packets that end
/// in no newline. It ends when the serving host's side does, which is after git's side ended, or
/// when the connection is lost.
pub fn helper(release: &str, mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let (Some(socket), Some(id), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: pipe <socket> <fetch>".to_owned());
    };
    let stream = koyo_daemon::connect(Path::new(&socket))
        .map_err(|error| format!("couldn't reach {socket}: {error}"))?;
    let client = Client::on(stream, release).map_err(|error| error.to_string())?;
    let protocol = std::env::var("GIT_PROTOCOL").ok();
    let (incoming, outgoing) = (client.join(&FetchId(id), protocol))
        .map_err(|error| error.to_string())?;
    std::thread::Builder::new()
        .name("pipe-in".to_owned())
        .spawn(move || {
            if let Err(error) = relay(io::stdin().lock(), outgoing) {
                log::debug!("a fetch's pipe ended: {error}");
            }
        })
        .map_err(|error| error.to_string())?;
    relay(incoming, io::stdout().lock()).map_err(|error| error.to_string())
}
