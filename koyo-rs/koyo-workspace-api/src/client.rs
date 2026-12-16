//! A blocking client of the workspace service, over one pipe to it (`koyo_rpc::channel`): the app's
//! own through its socket (`koyo_workspace_control::OwnWorkspace`), a host's through the gateway's
//! hosts socket, or a host's by a phone. The client only reaches the service, and never starts or
//! stops it; it lasts as long as the pipe's connection, which it says the end of
//! ([`Client::is_closed`]), and reaching the service again once that ended is making another
//! (`crate::session` does, for whoever keeps one). Each call is typed and has a deadline; a follow
//! is a stream of states handed to a receiver until the caller lets go (`follow`); a fetch of
//! commits is a stream of git's bytes each way (`pipe`). A call waits, so it's made where waiting
//! is fine: a thread of the caller's own, or a blocking task, never a task of a runtime.

use std::future::Future;
use std::io;
use std::time::Duration;

use koyo_frame::{Behind, Side};
use koyo_proto::workspace::v1 as pb;
use koyo_proto::workspace::v1::editor_service_client::EditorServiceClient;
use koyo_proto::workspace::v1::workspace_service_client::WorkspaceServiceClient;
use koyo_rpc::channel::{Ended, Pipe};
use tonic::transport::Channel;
use tonic::{Code, Request, Status};

use koyo_rpc::call::{Invalid, caused_by, deadline, timed_out};

use crate::convert::refused;
use crate::failure::{self, Failure};

mod calls;
mod containers;
mod editor;
mod environment;
mod follow;
mod moves;
mod pipe;
mod pool;

pub use follow::Following;
pub use pipe::{Incoming, Outgoing, Pack};

/// How long a call may take: creating a worktree may fetch its base first.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
/// The largest message the client takes: room for a repository of many thousand branches.
pub const MAX_ANSWER: usize = 16 << 20;
/// The largest message the service takes.
pub const MAX_CALL: usize = 1 << 20;

#[derive(Debug)]
pub enum ClientError {
    /// Nothing connected: the service couldn't be reached.
    Offline(io::Error),
    /// The service lacks the call: it is behind.
    Behind(Behind),
    /// The service did what it could, and says what stopped it.
    Failed(Failure),
    /// The connection ended before the answer came.
    Closed,
    Timeout,
    /// The app's own service is another build's, which it replaces (`OwnWorkspace`).
    OtherBuild(String),
    /// Starting or stopping the service failed.
    Io(io::Error),
    /// The host answered, and this service isn't running there: the words of the gateway the
    /// call went through.
    Down(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Offline(error) => write!(f, "the workspace can't be reached: {error}"),
            ClientError::Behind(behind) => write!(f, "{behind}"),
            ClientError::Failed(failure) => write!(f, "{failure}"),
            ClientError::Closed => f.write_str("the workspace service closed the connection"),
            ClientError::Timeout => f.write_str("the workspace service didn't answer in time"),
            ClientError::OtherBuild(which) => f.write_str(which),
            ClientError::Io(error) => write!(f, "{error}"),
            ClientError::Down(words) => f.write_str(words),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<io::Error> for ClientError {
    fn from(error: io::Error) -> Self {
        ClientError::Io(error)
    }
}

impl From<Invalid> for ClientError {
    fn from(invalid: Invalid) -> Self {
        ClientError::Failed(Failure::new(
            failure::Code::Internal,
            format!("the workspace service answered what this client can't read: {invalid}"),
        ))
    }
}

impl ClientError {
    /// What a status a call ended with says, to a client of Koyo's `release`: the service's
    /// failure when it carries one; a call it lacks, the service behind; the connection gone,
    /// closed; a call to another host the gateway in between couldn't reach, as its refusal says,
    /// the service not reached.
    fn of(status: &Status, release: &str) -> ClientError {
        if timed_out(status) {
            return ClientError::Timeout;
        }
        if caused_by::<tonic::transport::Error>(status) {
            return ClientError::Closed;
        }
        if koyo_rpc::detail::of::<koyo_proto::pool::v1::Failure>(status).is_some() {
            let refused = koyo_pool_api::convert::refused(status);
            if host_unreached(&refused.code) {
                return ClientError::Offline(io::Error::other(refused));
            }
            if matches!(refused.code, koyo_pool_api::ErrorCode::ServiceDown { .. }) {
                return ClientError::Down(refused.message);
            }
        }
        if koyo_rpc::detail::of::<pb::Failure>(status).is_some() {
            return ClientError::Failed(refused(status));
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

/// Whether a gateway's refusal of a call to another host, `code`, says it couldn't reach that
/// host: it isn't a member that listens, it proved another key, or this machine isn't on the
/// network. One whose daemon there didn't take the call is a connection that closed.
fn host_unreached(code: &koyo_pool_api::ErrorCode) -> bool {
    use koyo_pool_api::ErrorCode;
    matches!(
        code,
        ErrorCode::Unreachable { .. }
            | ErrorCode::UnknownDevice
            | ErrorCode::NotAHost
            | ErrorCode::WrongKey { .. }
            | ErrorCode::NoNetwork
            | ErrorCode::Off
    )
}

type Rpc = WorkspaceServiceClient<Channel>;
type EditorRpc = EditorServiceClient<Channel>;

/// A client of one workspace service, over one connection. Its clones share it; calls may come
/// from many threads at once.
#[derive(Clone)]
pub struct Client {
    rpc: Rpc,
    /// The same connection's client of the host's Editors.
    editor: EditorRpc,
    /// The release of Koyo this side came with, which a service behind needs.
    release: String,
    /// The end of its connection.
    ended: Ended,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("release", &self.release)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// A client of the service at the other end of `pipe`, its socket or a pipe to another
    /// machine's, as Koyo's `release`, connected now. Nothing connected is
    /// [`ClientError::Offline`].
    pub fn on(pipe: impl Into<Pipe>, release: impl Into<String>) -> Result<Client, ClientError> {
        let pipe = pipe.into();
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let (channel, ended) = runtime
            .block_on(koyo_rpc::channel::on(pipe))
            .map_err(|error| ClientError::Offline(io::Error::other(error)))?;
        Ok(Client::on_channel(channel, ended, release))
    }

    /// A client of the service on `channel`, a connection whose end `ended` says, which other
    /// clients may share: a phone's connection to a host's gateway carries every client of that
    /// host. As Koyo's `release`.
    pub fn on_channel(channel: Channel, ended: Ended, release: impl Into<String>) -> Client {
        let editor = EditorServiceClient::new(channel.clone())
            .max_decoding_message_size(MAX_ANSWER)
            .max_encoding_message_size(MAX_CALL);
        let rpc = WorkspaceServiceClient::new(channel)
            .max_decoding_message_size(MAX_ANSWER)
            .max_encoding_message_size(MAX_CALL);
        Client {
            rpc,
            editor,
            release: release.into(),
            ended,
        }
    }

    /// Whether its connection ended: every call on it fails from then on.
    pub fn is_closed(&self) -> bool {
        self.ended.is_ended()
    }

    /// Comes once its connection ended.
    pub fn closed(&self) -> impl Future<Output = ()> + Send + 'static {
        self.ended.clone().wait()
    }

    /// Runs one call with `message`, which the service must answer within [`REQUEST_TIMEOUT`],
    /// and waits for its answer.
    fn call<M, T, F>(
        &self,
        message: M,
        call: impl FnOnce(Rpc, Request<M>) -> F,
    ) -> Result<T, ClientError>
    where
        F: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        self.call_on(self.rpc.clone(), (message, REQUEST_TIMEOUT), call)
    }

    /// Runs one call of `rpc`'s with the message `message`, which the service must answer within
    /// its `timeout`, and waits for its answer.
    fn call_on<C, M, T, F>(
        &self,
        rpc: C,
        (message, timeout): (M, Duration),
        call: impl FnOnce(C, Request<M>) -> F,
    ) -> Result<T, ClientError>
    where
        F: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        match runtime.block_on(call(rpc, deadline(message, timeout))) {
            Ok(answer) => Ok(answer.into_inner()),
            Err(status) => Err(ClientError::of(&status, &self.release)),
        }
    }
}

/// What `step` gives within [`REQUEST_TIMEOUT`]: how long a stream's call may take to be
/// answered, its stream then lasting as long as it does.
async fn within<T>(step: impl Future<Output = T>) -> Result<T, ClientError> {
    koyo_rpc::call::within(REQUEST_TIMEOUT, step)
        .await
        .map_err(|_elapsed| ClientError::Timeout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gateways_word_that_the_service_is_down_is_down_and_a_bare_end_is_closed() {
        let package = "koyo.workspace.v1".to_owned();
        let words = "workspace isn't running on this host";
        let failure = koyo_pool_api::Failure::new(koyo_pool_api::ErrorCode::ServiceDown { package }, words);
        let down = koyo_pool_api::convert::refusal(&failure);
        assert!(matches!(ClientError::of(&down, "0.1.0"), ClientError::Down(said) if said == words));
        let gone = Status::unavailable("connection closed");
        assert!(matches!(ClientError::of(&gone, "0.1.0"), ClientError::Closed));
    }
}
