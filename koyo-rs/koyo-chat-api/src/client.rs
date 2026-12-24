//! A blocking client of the agent host over one connection (`koyo_rpc::channel`): this machine's
//! own through its socket (`koyo_agent::own::OwnHost`), a host's through the gateway, or a host's
//! by a phone. The client only reaches the host, and never starts or stops it; it lasts as long
//! as the connection, which it says the end of ([`Client::is_closed`]), and reaching the host
//! again once that ended is making another (`crate::session` does, for whoever keeps one).
//!
//! A client opens a session as it connects (`OpenSession`), which every call names, and which
//! lasts as long as the client: who it is, the window of Koyo's app it may be, and what it has
//! under way are the host's for that long. Each call is typed and has a deadline (`methods`); a
//! follow is a stream of changes handed on until the caller lets go (`follow`); a move's hold and
//! hand-over are streams of their own (`moves`), as are a file's pieces (`attachments`). A call
//! waits, so it's made where waiting is fine: a thread of the caller's own, or a blocking task,
//! never a task of a runtime.

mod attachments;
mod follow;
mod moves;

use std::future::Future;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use koyo_frame::{Behind, Side};
use koyo_proto::chat::v1 as pb;
use koyo_proto::chat::v1::chat_service_client::ChatServiceClient;
use koyo_proto::chat::v1::cli_chat_service_client::CliChatServiceClient;
use koyo_proto::chat::v1::move_service_client::MoveServiceClient;
use koyo_rpc::call::{Invalid, caused_by, deadline, timed_out};
use koyo_rpc::channel::{Ended, Pipe};
use tonic::metadata::MetadataValue;
use tonic::transport::Channel;
use tonic::{Code, Request, Status};

pub use attachments::EachThumbnail;
pub use follow::{Followed, Following};
pub use moves::Pieces;

use crate::cli::{ReportParams, Reported};
use crate::convert::failure::refused;
use crate::failure::{self, Failure};
use crate::methods::{ClientKind, Method};

/// How long a call may take before the caller gives up on it.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// The largest message the client takes: a chat's snapshot of many long rows.
pub const MAX_ANSWER: usize = 64 << 20;
/// The largest message the host takes (`koyo-js/koyo-agent-host/src/rpc/server.ts`).
pub const MAX_CALL: usize = 8 << 20;
/// The metadata every call names its session in.
pub const SESSION_HEADER: &str = "koyo-session";

#[derive(Debug)]
pub enum ClientError {
    /// Nothing connected: the host couldn't be reached.
    Offline(io::Error),
    /// The host lacks the call: it is behind.
    Behind(Behind),
    /// The host refused the call, and says why.
    Failed(Failure),
    /// The connection ended before the answer came.
    Closed,
    Timeout,
    /// A host of another build is in use; only the person can choose to stop it
    /// (`docs/chat.md` C9).
    OtherBuild,
    /// Starting or stopping the host, or reading what's sent up, failed.
    Io(io::Error),
    /// The host answered, and this service isn't running there: the words of the gateway the
    /// call went through.
    Down(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Offline(error) => write!(f, "the agent host can't be reached: {error}"),
            ClientError::Behind(behind) => write!(f, "{behind}"),
            ClientError::Failed(failure) => write!(f, "{failure}"),
            ClientError::Closed => f.write_str("the agent host closed the connection"),
            ClientError::Timeout => f.write_str("the agent host didn't answer in time"),
            ClientError::OtherBuild => f.write_str("the agent host is another build's, in use"),
            ClientError::Io(error) => write!(f, "{error}"),
            ClientError::Down(words) => f.write_str(words),
        }
    }
}

impl std::error::Error for ClientError {}

/// Whether `status` is the gateway's word that the host answered and the service isn't running
/// there.
fn service_down(status: &Status) -> bool {
    use koyo_proto::pool::v1::{ErrorCode, Failure};
    koyo_rpc::detail::of::<Failure>(status).is_some_and(|failure| failure.code() == ErrorCode::ServiceDown)
}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        ClientError::Io(error)
    }
}

impl From<Invalid> for ClientError {
    fn from(invalid: Invalid) -> Self {
        ClientError::Failed(Failure::new(
            failure::Code::Internal,
            format!("the agent host answered what this client can't read: {invalid}"),
        ))
    }
}

impl ClientError {
    /// What a status a call ended with says, to a client of Koyo's `release`: the host's refusal
    /// when it carries one; a call it lacks, the host behind; the connection gone, closed.
    pub fn of(status: &Status, release: &str) -> ClientError {
        if timed_out(status) {
            return ClientError::Timeout;
        }
        if caused_by::<tonic::transport::Error>(status) {
            return ClientError::Closed;
        }
        if koyo_rpc::detail::of::<pb::Failure>(status).is_some() {
            return ClientError::Failed(refused(status));
        }
        if service_down(status) {
            return ClientError::Down(status.message().to_owned());
        }
        match status.code() {
            Code::Unimplemented => ClientError::Behind(Behind {
                side: Side::Host,
                needs: release.to_owned(),
            }),
            Code::Unavailable | Code::Cancelled | Code::Aborted => ClientError::Closed,
            _ => ClientError::Failed(refused(status)),
        }
    }
}

/// A call's answer, and how many changes the caller's session was sent by its follow of the
/// chats before it: once it has taken that many in, it has every change the call made. A call
/// that changes no list of the chats says none.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer<T> {
    pub value: T,
    pub told: u64,
}

impl<T> Answer<T> {
    /// `value`, which says nothing of what the session was told.
    pub fn of(value: T) -> Answer<T> {
        Answer { value, told: 0 }
    }
}

/// The host's services, each a client on the connection.
#[derive(Clone)]
pub(crate) struct Rpcs {
    pub(crate) chat: ChatServiceClient<Channel>,
    pub(crate) cli: CliChatServiceClient<Channel>,
    pub(crate) moves: MoveServiceClient<Channel>,
}

impl Rpcs {
    fn on(channel: Channel) -> Rpcs {
        Rpcs {
            chat: ChatServiceClient::new(channel.clone())
                .max_decoding_message_size(MAX_ANSWER)
                .max_encoding_message_size(MAX_CALL),
            cli: CliChatServiceClient::new(channel.clone())
                .max_decoding_message_size(MAX_ANSWER)
                .max_encoding_message_size(MAX_CALL),
            moves: MoveServiceClient::new(channel)
                .max_decoding_message_size(MAX_ANSWER)
                .max_encoding_message_size(MAX_CALL),
        }
    }
}

/// The client's session with the host, kept open as long as the client is: its stream is heard
/// on the runtime, and let go of as the last clone of the client goes.
struct Kept {
    id: String,
    hearing: tokio::task::AbortHandle,
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.hearing.abort();
    }
}

/// A client of one agent host, over one connection, in one session. Its clones share both; calls
/// may come from many threads at once.
#[derive(Clone)]
pub struct Client {
    rpcs: Rpcs,
    session: Arc<Kept>,
    /// The release of Koyo this side came with, which a host behind needs.
    release: String,
    /// The end of its connection.
    ended: Ended,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("session", &self.session.id)
            .field("release", &self.release)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// A client of the host at the other end of `pipe`, its socket or a pipe to another
    /// machine's, as a client of `kind` of Koyo's `release`: connected now, its session opened.
    /// Nothing connected is [`ClientError::Offline`].
    pub fn on(
        pipe: impl Into<Pipe>,
        kind: ClientKind,
        release: impl Into<String>,
    ) -> Result<Client, ClientError> {
        let pipe = pipe.into();
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let (channel, ended) = runtime
            .block_on(koyo_rpc::channel::on(pipe))
            .map_err(|error| ClientError::Offline(io::Error::other(error)))?;
        Client::on_channel(channel, ended, kind, release)
    }

    /// A client of the host on `channel`, a connection whose end `ended` says, which other
    /// clients may share: a phone's connection to a host's gateway carries every client of that
    /// host. As a client of `kind` of Koyo's `release`, its session opened now.
    pub fn on_channel(
        channel: Channel,
        ended: Ended,
        kind: ClientKind,
        release: impl Into<String>,
    ) -> Result<Client, ClientError> {
        let release = release.into();
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let rpcs = Rpcs::on(channel);
        let opening = pb::OpenSessionRequest {
            kind: pb::ClientKind::from(kind).into(),
            release: release.clone(),
        };
        let opened = runtime.block_on(within(open_session(rpcs.clone(), opening)))?;
        let (id, mut stream) = opened.map_err(|status| ClientError::of(&status, &release))?;
        let hearing = runtime
            .spawn(async move { while let Ok(Some(_)) = stream.message().await {} })
            .abort_handle();
        Ok(Client {
            rpcs,
            session: Arc::new(Kept { id, hearing }),
            release,
            ended,
        })
    }

    /// Whether its connection ended: every call on it fails from then on.
    pub fn is_closed(&self) -> bool {
        self.ended.is_ended()
    }

    /// Comes once its connection ended.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + 'static {
        self.ended.clone().wait()
    }

    /// Asks the host for `M`, and waits for the answer.
    pub fn call<M: Method>(&self, params: M::Params) -> Result<M::Result, ClientError> {
        self.call_within::<M>(params, REQUEST_TIMEOUT)
    }

    /// Asks the host for `M`, and waits `timeout` at most for the answer.
    pub fn call_within<M: Method>(
        &self,
        params: M::Params,
        timeout: Duration,
    ) -> Result<M::Result, ClientError> {
        M::call(self, params, timeout).map(|answer| answer.value)
    }

    /// `message` as a request of this client's session, which the host must answer within
    /// `timeout`, if it's given.
    pub(crate) fn request<T>(&self, message: T, timeout: Option<Duration>) -> Request<T> {
        let mut request = match timeout {
            Some(timeout) => deadline(message, timeout),
            None => Request::new(message),
        };
        if let Ok(session) = MetadataValue::try_from(self.session.id.as_str()) {
            request.metadata_mut().insert(SESSION_HEADER, session);
        }
        request
    }

    /// Runs one call with `message`, which the host must answer within `timeout`, and waits for
    /// its answer.
    pub(crate) fn unary<M, P, T, F>(
        &self,
        message: M,
        timeout: Duration,
        call: impl FnOnce(Rpcs, Request<M>) -> F,
    ) -> Result<Answer<T>, ClientError>
    where
        F: Future<Output = Result<tonic::Response<P>, Status>>,
        Answer<T>: TryFrom<P, Error = Invalid>,
    {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let request = self.request(message, Some(timeout));
        match runtime.block_on(call(self.rpcs.clone(), request)) {
            Ok(answer) => Ok(Answer::try_from(answer.into_inner())?),
            Err(status) => Err(ClientError::of(&status, &self.release)),
        }
    }
}

/// Tells the host at the other end of `pipe` what a CLI chat's CLI said, `params`, in no session,
/// within `timeout`, as a client of Koyo's `release`: how `koyo cli-chat report` passes a report
/// on, here on the host's socket, or in a container through its door, whose calls the host takes
/// as that container's.
///
/// # Errors
/// [`ClientError::Offline`] when nothing connected; the host's refusal; the call's end.
pub fn report(
    pipe: impl Into<Pipe>,
    params: ReportParams,
    release: &str,
    timeout: Duration,
) -> Result<Reported, ClientError> {
    let pipe = pipe.into();
    let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
    runtime.block_on(async move {
        let (channel, _ended) = koyo_rpc::channel::on(pipe)
            .await
            .map_err(|error| ClientError::Offline(io::Error::other(error)))?;
        let mut cli = CliChatServiceClient::new(channel)
            .max_decoding_message_size(MAX_ANSWER)
            .max_encoding_message_size(MAX_CALL);
        let asked = deadline(pb::ReportCliChatRequest::from(params), timeout);
        match cli.report_cli_chat(asked).await {
            Ok(answer) => Ok(Answer::<Reported>::try_from(answer.into_inner())?.value),
            Err(status) => Err(ClientError::of(&status, release)),
        }
    })
}

/// Opens a session on `rpcs`: its id, from its welcome, and its stream, which the session lasts
/// as long as.
async fn open_session(
    mut rpcs: Rpcs,
    opening: pb::OpenSessionRequest,
) -> Result<(String, tonic::Streaming<pb::OpenSessionResponse>), Status> {
    let mut stream = rpcs.chat.open_session(opening).await?.into_inner();
    match stream.message().await? {
        Some(pb::OpenSessionResponse {
            kind: Some(pb::open_session_response::Kind::Welcome(welcome)),
        }) => Ok((welcome.session, stream)),
        _ => Err(Status::internal(
            "the agent host didn't welcome the session",
        )),
    }
}

/// What `step` gives within [`REQUEST_TIMEOUT`]: how long a stream's call may take to be
/// answered, its stream then lasting as long as it does.
pub(crate) async fn within<T>(step: impl Future<Output = T>) -> Result<T, ClientError> {
    koyo_rpc::call::within(REQUEST_TIMEOUT, step)
        .await
        .map_err(|_elapsed| ClientError::Timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gateways_word_that_the_service_is_down_is_down_and_a_bare_end_is_closed() {
        let failure = koyo_proto::pool::v1::Failure {
            code: koyo_proto::pool::v1::ErrorCode::ServiceDown.into(),
            retryable: true,
            details: None,
        };
        let words = "the service isn't running on this host";
        let down = koyo_rpc::detail::status(Code::Unavailable, words, &failure);
        assert!(matches!(ClientError::of(&down, "0.1.0"), ClientError::Down(said) if said == words));
        let gone = Status::unavailable("connection closed");
        assert!(matches!(ClientError::of(&gone, "0.1.0"), ClientError::Closed));
    }
}
