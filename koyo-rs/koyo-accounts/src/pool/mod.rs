//! The pool's Claude accounts. The devices of a pool share three kinds of record, kept by their
//! gateways and merged as the pool is (`koyo_gateway_wire::records`), the later of two writes of
//! one key winning:
//!
//! - [`ACCOUNT`](koyo_gateway_wire::kinds::ACCOUNT), one per account, named by its [`Email`]: the
//!   token `claude setup-token` printed signed in as it, and when the person gave it
//!   ([`SetupToken`]). The token lives in the record alone, and serves every device at once.
//! - [`USAGE`](koyo_gateway_wire::kinds::USAGE), one per account, named as its account: its last
//!   reading, as a chat's reply said it on any device and the window that heard it recorded it
//!   ([`PoolUsage`]).
//! - [`ACCOUNT_IN_USE`](koyo_gateway_wire::kinds::ACCOUNT_IN_USE), one record: the account in
//!   use, which a click on any device with a window writes, and which every process Koyo starts
//!   on every device runs as, on its token ([`PoolView::given`]).
//!
//! - `values.rs`: what each record says.
//! - `view.rs`: the pool as a device follows it, and what a window writes of it.

mod values;
mod view;

#[cfg(test)]
mod tests;

pub use values::{Email, EmailRefused, PoolUsage, SetupToken, TokenRefused};
pub use view::{PoolView, Write};
