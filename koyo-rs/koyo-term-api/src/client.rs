//! A session with the daemon, as the app, the command line, the MCP relay, the phone and the
//! tests hold one: opened over one pipe to the daemon (`koyo_rpc::channel`), which it lasts as
//! long as, its events handed to a channel the caller drains, each call answered in its own
//! time. A call waits, so it's made where waiting is fine: a thread of the caller's own, or a
//! blocking task, never a task of a runtime. Reaching the daemon again once the pipe's
//! connection ended is opening another session.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use koyo_frame::{Behind, Side};
use koyo_proto::term::v1 as pb;
use koyo_proto::term::v1::terminal_service_client::TerminalServiceClient;
use koyo_rpc::channel::{Ended, Pipe};
use tonic::metadata::{AsciiMetadataValue, MetadataValue};
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::Channel;
use tonic::{Code, Request, Status};

use koyo_rpc::call::{Invalid, caused_by, deadline, timed_out};

use crate::convert::refused;
use crate::event::Event;
use crate::protocol::{Hello, OLDEST_DAEMON, ProtocolError, Welcome};

mod attach;
mod calls;

pub use attach::{Attachment, Frame, Output, Reading, SnapshotChunk, Typist};

/// How long a call may take before the caller gives up on it.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// The metadata every call of a session names it in.
pub const SESSION_HEADER: &str = "koyo-session";
/// The largest message either side takes.
pub const MAX_MESSAGE: usize = 16 << 20;

#[derive(Debug)]
pub enum ClientError {
    /// The daemon refused, saying why.
    Protocol(ProtocolError),
    /// The session ended before the answer came.
    Closed,
    Timeout,
    /// Nothing answered: the daemon couldn't be reached.
    Offline(std::io::Error),
    /// The daemon lacks the call: it is behind.
    Behind(Behind),
    /// The app's own daemon is another build's, which it replaces (`OwnDaemon`).
    OtherBuild(String),
    /// Starting or stopping the daemon failed.
    Io(std::io::Error),
    /// The host answered, and this service isn't running there: the words of the gateway the
    /// call went through.
    Down(String),
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientError::Protocol(error) => write!(f, "{}", error.message),
            ClientError::Closed => f.write_str("the daemon closed the connection"),
            ClientError::Timeout => f.write_str("the daemon didn't answer in time"),
            ClientError::Offline(error) => write!(f, "the terminals can't be reached: {error}"),
            ClientError::Behind(behind) => write!(f, "{behind}"),
            ClientError::OtherBuild(which) => f.write_str(which),
            ClientError::Io(error) => write!(f, "{error}"),
            ClientError::Down(words) => f.write_str(words),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<std::io::Error> for ClientError {
    fn from(error: std::io::Error) -> Self {
        ClientError::Io(error)
    }
}

impl From<ProtocolError> for ClientError {
    fn from(error: ProtocolError) -> Self {
        ClientError::Protocol(error)
    }
}

impl From<Invalid> for ClientError {
    fn from(invalid: Invalid) -> Self {
        ClientError::Protocol(ProtocolError::new(
            crate::protocol::ErrorCode::Internal,
            format!("the daemon answered what this client can't read: {invalid}"),
        ))
    }
}

impl ClientError {
    /// What a status a call ended with says, to a client of Koyo's `release`.
    fn of(status: &Status, release: &str) -> ClientError {
        if timed_out(status) {
            return ClientError::Timeout;
        }
        if caused_by::<tonic::transport::Error>(status) {
            return ClientError::Closed;
        }
        if service_down(status) {
            return ClientError::Down(status.message().to_owned());
        }
        match status.code() {
            Code::Unimplemented if koyo_rpc::detail::of::<pb::Failure>(status).is_none() => {
                ClientError::Behind(Behind {
                    side: Side::Host,
                    needs: release.to_owned(),
                })
            }
            Code::Unavailable | Code::Cancelled | Code::Aborted => ClientError::Closed,
            _ => ClientError::Protocol(refused(status)),
        }
    }
}

/// Whether `status` is the gateway's word that the host answered and the service isn't running
/// there.
fn service_down(status: &Status) -> bool {
    use koyo_proto::pool::v1::{ErrorCode, Failure};
    koyo_rpc::detail::of::<Failure>(status).is_some_and(|failure| failure.code() == ErrorCode::ServiceDown)
}

/// Names the session on every call.
#[derive(Clone)]
struct SessionName(AsciiMetadataValue);

impl Interceptor for SessionName {
    fn call(&mut self, mut request: Request<()>) -> Result<Request<()>, Status> {
        request
            .metadata_mut()
            .insert(SESSION_HEADER, self.0.clone());
        Ok(request)
    }
}

type Rpc = TerminalServiceClient<InterceptedService<Channel, SessionName>>;

/// A live session; shared through its `Arc`, usable from any thread.
pub struct Connection {
    rpc: Rpc,
    welcome: Welcome,
    /// The release of Koyo this side came with, which a daemon behind needs.
    release: String,
    closed: Arc<AtomicBool>,
    /// The end of the connection the session is on.
    ended: Ended,
    watching: tokio::task::AbortHandle,
}

impl Connection {
    /// Opens a session as `hello` says over `pipe`, the daemon's socket or a pipe to another
    /// machine's: the session, and every event it hears, which the receiver may stop reading.
    /// The session lasts until it's closed, here or by the daemon, or the pipe's connection
    /// ends; then the events end. Nothing connected is [`ClientError::Offline`].
    pub fn on(
        pipe: impl Into<Pipe>,
        hello: &Hello,
    ) -> Result<(Arc<Connection>, Receiver<Event>), ClientError> {
        let pipe = pipe.into();
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let (connection, events) = runtime.block_on(async move {
            let (channel, ended) = koyo_rpc::channel::on(pipe)
                .await
                .map_err(|error| ClientError::Offline(std::io::Error::other(error)))?;
            Connection::opening(channel, ended, hello).await
        })?;
        Ok((Arc::new(connection), events))
    }

    /// Opens a session as `hello` says on `channel`, a connection to the daemon that other
    /// clients may share, as a phone's connection to a host's gateway carries every client of
    /// that host: the session, and every event it hears. The session lasts until it's closed,
    /// here or by the daemon, or the channel's connection ends, as `ended` says.
    pub fn on_channel(
        channel: Channel,
        ended: Ended,
        hello: &Hello,
    ) -> Result<(Arc<Connection>, Receiver<Event>), ClientError> {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        let (connection, events) = runtime.block_on(Connection::opening(channel, ended, hello))?;
        Ok((Arc::new(connection), events))
    }

    async fn opening(
        channel: Channel,
        ended: Ended,
        hello: &Hello,
    ) -> Result<(Connection, Receiver<Event>), ClientError> {
        let release = hello.release.clone();
        let failed = |status: &Status| ClientError::of(status, &release);
        let mut plain = TerminalServiceClient::new(channel.clone());
        let mut watch = within(plain.watch(timely(pb::WatchRequest::from(hello))))
            .await?
            .map_err(|status| failed(&status))?
            .into_inner();
        let first = within(watch.message())
            .await?
            .map_err(|status| failed(&status))?;
        let welcome: Welcome = match first.and_then(|first| first.kind) {
            Some(pb::watch_response::Kind::Welcome(welcome)) => welcome.try_into()?,
            _ => return Err(ClientError::Closed),
        };
        if welcome.daemon_version < OLDEST_DAEMON {
            return Err(ClientError::Behind(Behind {
                side: Side::Host,
                needs: release,
            }));
        }
        let session: AsciiMetadataValue = MetadataValue::try_from(welcome.session.as_str())
            .map_err(|error| Invalid(format!("a session named {:?}: {error}", welcome.session)))?;
        let closed = Arc::new(AtomicBool::new(false));
        let (events, heard) = crossbeam_channel::unbounded();
        let watching = tokio::spawn(hear(watch, events, Arc::clone(&closed))).abort_handle();
        let rpc = TerminalServiceClient::with_interceptor(channel, SessionName(session))
            .max_decoding_message_size(MAX_MESSAGE)
            .max_encoding_message_size(MAX_MESSAGE);
        let connection = Connection {
            rpc,
            welcome,
            release,
            closed,
            ended,
            watching,
        };
        Ok((connection, heard))
    }

    /// The session the daemon made.
    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    /// Ends the session: the daemon lets go of what it set, and its events stop.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.watching.abort();
    }

    /// Whether the session ended, here or by the daemon, or with its connection.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire) || self.ended.is_ended()
    }

    /// Runs one call of the session with `message`, which the daemon must answer within
    /// [`REQUEST_TIMEOUT`], and waits for its answer.
    fn call<M, T, F>(
        &self,
        message: M,
        call: impl FnOnce(Rpc, Request<M>) -> F,
    ) -> Result<T, ClientError>
    where
        F: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        self.call_within(message, REQUEST_TIMEOUT, call)
    }

    /// Runs one call of the session with `message`, which the daemon must answer within
    /// `timeout`, and waits for its answer.
    fn call_within<M, T, F>(
        &self,
        message: M,
        timeout: Duration,
        call: impl FnOnce(Rpc, Request<M>) -> F,
    ) -> Result<T, ClientError>
    where
        F: Future<Output = Result<tonic::Response<T>, Status>>,
    {
        let runtime = koyo_rpc::runtime().map_err(ClientError::Offline)?;
        match runtime.block_on(call(self.rpc.clone(), deadline(message, timeout))) {
            Ok(answer) => Ok(answer.into_inner()),
            Err(status) => Err(ClientError::of(&status, &self.release)),
        }
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.watching.abort();
    }
}

/// `message` as a request that the daemon must answer within [`REQUEST_TIMEOUT`].
fn timely<T>(message: T) -> Request<T> {
    deadline(message, REQUEST_TIMEOUT)
}

/// What `step` gives within [`REQUEST_TIMEOUT`].
async fn within<T>(step: impl Future<Output = T>) -> Result<T, ClientError> {
    koyo_rpc::call::within(REQUEST_TIMEOUT, step)
        .await
        .map_err(|_elapsed| ClientError::Timeout)
}

/// Hands the session's events on until its stream ends, then marks it closed.
async fn hear(
    mut watch: tonic::Streaming<pb::WatchResponse>,
    events: Sender<Event>,
    closed: Arc<AtomicBool>,
) {
    while let Ok(Some(message)) = watch.message().await {
        let Some(pb::watch_response::Kind::Event(event)) = message.kind else {
            continue;
        };
        match Event::try_from(event) {
            Ok(event) => {
                let _ = events.send(event);
            }
            Err(error) => log::warn!("dropping an event this client can't read: {error}"),
        }
    }
    closed.store(true, Ordering::Release);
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
