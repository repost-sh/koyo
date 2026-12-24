//! What a client makes of a call, and a server of a call's work, the same for every service: a
//! call with a deadline ([`deadline`], [`within`]), its end read as the deadline passing or the
//! connection ending ([`timed_out`], [`cut_off`]), a message missing what its value needs
//! ([`Invalid`], [`required`]), a value and the messages that say it converted both ways
//! ([`said_as!`](crate::said_as)), and a call's work done where it may block, a lost thread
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

impl From<std::convert::Infallible> for Invalid {
    fn from(never: std::convert::Infallible) -> Self {
        match never {}
    }
}

impl From<Invalid> for Status {
    fn from(invalid: Invalid) -> Self {
        Status::invalid_argument(invalid.0)
    }
}

/// `value` as the side's `D`, a conversion that can't fail or one that answers [`Invalid`].
///
/// # Errors
/// Why `value` isn't a `D`.
pub fn converted<P, D>(value: P) -> Result<D, Invalid>
where
    D: TryFrom<P>,
    Invalid: From<D::Error>,
{
    D::try_from(value).map_err(Invalid::from)
}

/// What a field of a message reads as: a value the message may leave out, or one that may not
/// read, [`Invalid`].
pub trait Read {
    /// What it reads as.
    type Value;

    /// It read.
    ///
    /// # Errors
    /// Why it doesn't read.
    fn read(self) -> Result<Self::Value, Invalid>;
}

impl<T> Read for Option<T> {
    type Value = Option<T>;

    fn read(self) -> Result<Option<T>, Invalid> {
        Ok(self)
    }
}

impl<T> Read for Result<T, Invalid> {
    type Value = T;

    fn read(self) -> Result<T, Invalid> {
        self
    }
}

/// `field`, which a message must have.
pub fn required<T>(field: Option<T>, name: &str) -> Result<T, Invalid> {
    field.ok_or_else(|| Invalid(format!("{name} is missing")))
}

/// The conversions of a value and each message of the wire that says it, both ways, as `pb`
/// at the call names its messages. Out of the wire a message that lacks what the value needs
/// is [`Invalid`].
///
/// - `said_as!(Value => field in AWire, BWire)`: the value is the one field `field` of each
///   message, converted by `Into` and `TryInto`.
/// - `said_as!(Value.inner => field in AWire, BWire)`: the value's one field `inner` is the one
///   field `field` of each message, converted so.
/// - `said_as!(Value { a; b: into, read } in AWire, BWire)`: the value is each message's
///   fields of the same names, every one of either, `a` moved as it is, `b` converted by the
///   function `into` and read back by `read`, which answers what [`Read`] reads: an `Option`
///   of a field the message may leave out, or a `Result` of [`Invalid`]. With no fields,
///   `Value {}`, both are empty.
#[macro_export]
macro_rules! said_as {
    (@into $value:expr) => {
        $value
    };
    (@into $value:expr, $into:expr) => {
        ($into)($value)
    };
    (@read $value:expr) => {
        $value
    };
    (@read $value:expr, $read:expr) => {
        $crate::call::Read::read(($read)($value))?
    };
    (@fields $value:ident { $($field:ident $(: $into:expr, $read:expr)?);* $(;)? } $wire:ident) => {
        impl From<$value> for pb::$wire {
            fn from(value: $value) -> Self {
                let $value { $($field: _),* } = &value;
                pb::$wire {
                    $($field: $crate::said_as!(@into value.$field $(, $into)?)),*
                }
            }
        }

        impl TryFrom<pb::$wire> for $value {
            type Error = $crate::call::Invalid;

            fn try_from(wire: pb::$wire) -> Result<Self, $crate::call::Invalid> {
                let pb::$wire { $($field: _),* } = &wire;
                Ok($value {
                    $($field: $crate::said_as!(@read wire.$field $(, $read)?)),*
                })
            }
        }
    };
    ($value:ty => $field:ident in $($wire:ident),+ $(,)?) => {
        $(
            impl From<$value> for pb::$wire {
                fn from(value: $value) -> Self {
                    pb::$wire {
                        $field: Some(value.into()),
                    }
                }
            }

            impl TryFrom<pb::$wire> for $value {
                type Error = $crate::call::Invalid;

                fn try_from(wire: pb::$wire) -> Result<Self, $crate::call::Invalid> {
                    $crate::call::converted($crate::call::required(wire.$field, stringify!($field))?)
                }
            }
        )+
    };
    ($value:ident . $inner:ident => $field:ident in $($wire:ident),+ $(,)?) => {
        $(
            impl From<$value> for pb::$wire {
                fn from(value: $value) -> Self {
                    pb::$wire {
                        $field: Some(value.$inner.into()),
                    }
                }
            }

            impl TryFrom<pb::$wire> for $value {
                type Error = $crate::call::Invalid;

                fn try_from(wire: pb::$wire) -> Result<Self, $crate::call::Invalid> {
                    let $inner = $crate::call::required(wire.$field, stringify!($field))?;
                    Ok($value {
                        $inner: $crate::call::converted($inner)?,
                    })
                }
            }
        )+
    };
    ($value:ident $fields:tt in $($wire:ident),+ $(,)?) => {
        $($crate::said_as!(@fields $value $fields $wire);)+
    };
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

/// Whether `status` is of a call cut off before the server said how it ended, its connection gone
/// or its stream broken off, midway through its answer too: this end's words for it, and no refusal.
#[must_use]
pub fn cut_off(status: &Status) -> bool {
    caused_by::<tonic::transport::Error>(status) || caused_by::<hyper::Error>(status)
}

/// Whether an error of type `E` is among the causes of `status`.
fn caused_by<E: std::error::Error + 'static>(status: &Status) -> bool {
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
