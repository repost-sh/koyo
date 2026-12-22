//! The operations' values as `koyo.app.v1`'s messages, `koyo_proto::app::v1`, and back: a request
//! and a response for each operation, and a message for each value they hold, each module for
//! a file of the schema. An answer goes onto the wire as it is; an input the wire can't carry,
//! as one that gives two things where the request takes one, is [`Invalid`], and so is a message
//! that leaves out what a value needs, names a kind this side doesn't know, or says a number past
//! what its field holds. What the schema says by an empty string, a zero or the zero of an
//! enumeration is a value left out. What a page's script answers is JSON (`json`); a refusal is
//! a status with its `Failure` (`failure`); who calls and what's followed are the session's
//! (`session`).

mod accounts;
mod app;
mod browser;
mod chats;
mod desktop;
mod devices;
mod failure;
mod projects;
mod records;
mod session;
mod settings;
mod tabs;

#[cfg(test)]
mod tests;

use std::fmt::Display;

use koyo_rpc::call::Invalid;

pub use failure::{refusal, refused};

/// `value`, which the wire carries in a field of more bits than `T` has, as `T`: what's past
/// `T` is [`Invalid`].
pub(crate) fn narrow<T>(value: u32, name: &str) -> Result<T, Invalid>
where
    T: TryFrom<u32>,
    T::Error: Display,
{
    T::try_from(value).map_err(|error| Invalid(format!("{name} is {value}: {error}")))
}

/// The value of the enumeration `D` the wire's `value` names, through the schema's own `P`: a
/// number the schema doesn't know, or the one that says nothing, is [`Invalid`].
pub(crate) fn enumerated<P, D>(value: i32, name: &str) -> Result<D, Invalid>
where
    P: TryFrom<i32>,
    P::Error: Display,
    D: TryFrom<P, Error = Invalid>,
{
    let named = P::try_from(value).map_err(|error| Invalid(format!("{name}: {error}")))?;
    D::try_from(named).map_err(|Invalid(why)| Invalid(format!("{name}: {why}")))
}

/// As [`enumerated`], but the enumeration's zero is the value left out.
pub(crate) fn chosen<P, D>(value: i32, name: &str) -> Result<Option<D>, Invalid>
where
    P: TryFrom<i32>,
    P::Error: Display,
    D: TryFrom<P, Error = Invalid>,
{
    (value != 0)
        .then(|| enumerated::<P, D>(value, name))
        .transpose()
}

/// The wire's number for `value`, of an enumeration whose zero leaves it out.
pub(crate) fn number<D, P>(value: Option<D>) -> i32
where
    D: Into<P>,
    P: Into<i32>,
{
    value.map_or(0, |value| value.into().into())
}

/// `value`, unless it's the one the schema leaves a field out with: an empty string, a zero, false.
pub(crate) fn given<T: Default + PartialEq>(value: T) -> Option<T> {
    (value != T::default()).then_some(value)
}

/// Each of `values` as the wire's.
pub(crate) fn all<T: Into<U>, U>(values: Vec<T>) -> Vec<U> {
    values.into_iter().map(Into::into).collect()
}

/// Each of the wire's `values` as the side's own: one that doesn't read makes them all [`Invalid`].
pub(crate) fn read_all<P, D: TryFrom<P, Error = Invalid>>(
    values: Vec<P>,
) -> Result<Vec<D>, Invalid> {
    values.into_iter().map(D::try_from).collect()
}

/// An enumeration of `ops` as one of the schema's, variant by variant, both ways: the schema's
/// `UNSPECIFIED` says none of them, which is [`Invalid`]. Named once when both are named alike.
macro_rules! enumeration {
    ($domain:ty => $wire:ident { $($from:ident => $to:ident),+ $(,)? }) => {
        impl From<$domain> for pb::$wire {
            fn from(value: $domain) -> Self {
                match value {
                    $(<$domain>::$from => pb::$wire::$to,)+
                }
            }
        }

        impl TryFrom<pb::$wire> for $domain {
            type Error = Invalid;

            fn try_from(value: pb::$wire) -> Result<Self, Invalid> {
                match value {
                    $(pb::$wire::$to => Ok(<$domain>::$from),)+
                    pb::$wire::Unspecified => {
                        Err(Invalid(concat!("it names no ", stringify!($wire)).to_owned()))
                    }
                }
            }
        }
    };
    ($name:ident { $($variant:ident),+ $(,)? }) => {
        $crate::convert::enumeration!($name => $name { $($variant => $variant),+ });
    };
}

pub(crate) use enumeration;
