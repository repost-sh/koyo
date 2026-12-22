//! The records and calls of this crate as the schema's messages, `koyo_proto::term::v1`, and
//! back. Into the wire nothing fails; out of it a message that leaves out what the record needs,
//! or says a number past what it holds, is [`Invalid`], which the side that read it answers or
//! reports as an argument that isn't valid.

mod calls;
mod events;
mod failure;
mod records;
mod session;
mod wait;

pub use calls::{attach_mode, log_from, pin_cells};
pub use events::log_kind;
pub use failure::{from_failure, refusal, refused, typing_refused};
pub use records::{account, status};

use koyo_rpc::call::{Invalid, required};

/// A count of cells, which a terminal keeps in 16 bits.
fn cells(count: u32, name: &str) -> Result<u16, Invalid> {
    u16::try_from(count).map_err(|error| Invalid(format!("{name} {count}: {error}")))
}

fn text(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}
