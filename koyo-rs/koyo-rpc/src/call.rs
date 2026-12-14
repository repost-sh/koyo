//! What a client makes of a call, and a server of a call's work, the same for every service: a
//! call with a deadline ([`deadline`], [`within`]), its end read as the deadline passing or the
//! connection ending ([`timed_out`], [`caused_by`]), a message missing what its value needs
//! ([`Invalid`], [`required`]), and a call's work done where it may block, a lost thread
//! answered as the server's fault ([`blocking`]).

use std::future::Future;
use std::time::Duration;

use tokio::time::error::Elapsed;
use tonic::{Code, Request, Status};

/// What a message of the wire lacks, or holds that its value can't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid(pub String);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Invalid {}

impl From<Invalid> for Status {
    fn from(invalid: Invalid) -> Self {
        Status::invalid_argument(invalid.0)
    }
}

/// `field`, which a message must have.
pub fn required<T>(field: Option<T>, name: &str) -> Result<T, Invalid> {
    field.ok_or_else(|| Invalid(format!("{name} is missing")))
}

/// `message` as a request the service must answer within `timeout`.
pub fn deadline<T>(message: T, timeout: Duration) -> Request<T> {
    let mut request = Request::new(message);
    request.set_timeout(timeout);
    request
}

/// What `step` gives within `timeout`: how long a stream's call may take to be answered, its
/// stream then lasting as long as it does.
pub async fn within<T>(timeout: Duration, step: impl Future<Output = T>) -> Result<T, Elapsed> {
    tokio::time::timeout(timeout, step).await
}

/// Whether `status` is a call's deadline passing: tonic says its own as cancelled, with the
/// expiry as its cause.
pub fn timed_out(status: &Status) -> bool {
    status.code() == Code::DeadlineExceeded || caused_by::<tonic::TimeoutExpired>(status)
}

/// Whether an error of type `E` is among the causes of `status`: the connection's, for a call
/// that ended with it.
pub fn caused_by<E: std::error::Error + 'static>(status: &Status) -> bool {
    let mut cause = std::error::Error::source(status);
    while let Some(error) = cause {
        if error.is::<E>() {
            return true;
        }
        cause = error.source();
    }
    false
}

/// What `work` gives, done where it may block, as a call's work that touches git, a file or a
/// process is: a thread that ended before it answered is the server's fault.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Status> {
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        log::error!("a call's thread ended before it answered: {error}");
        Status::internal("the call's thread ended before it answered")
    })
}
