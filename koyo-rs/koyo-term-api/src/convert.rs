//! The records and calls of this crate as the schema's messages, `koyo_proto::term::v1`, and
//! back. Into the wire nothing fails; out of it a message that leaves out what the record needs,
//! or says a number past what it holds, is [`Invalid`], which the side that read it answers or
//! reports as an argument that isn't valid.

mod calls;
mod events;
mod failure;
mod records;
mod session;

pub use calls::{attach_mode, log_from, pin_cells, signal};
pub use events::log_kind;
pub use failure::{from_failure, refusal, refused, typing_refused};
pub use records::{account, status};

/// What a message of the wire lacks, or holds that the record can't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invalid(pub String);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Invalid {}

impl From<Invalid> for tonic::Status {
    fn from(invalid: Invalid) -> Self {
        tonic::Status::invalid_argument(invalid.0)
    }
}

/// `field`, which a message must have.
pub fn required<T>(field: Option<T>, name: &str) -> Result<T, Invalid> {
    field.ok_or_else(|| Invalid(format!("{name} is missing")))
}

/// A count of cells, which a terminal keeps in 16 bits.
fn cells(count: u32, name: &str) -> Result<u16, Invalid> {
    u16::try_from(count).map_err(|error| Invalid(format!("{name} {count}: {error}")))
}

fn text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}
