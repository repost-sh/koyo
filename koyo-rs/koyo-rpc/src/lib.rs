//! How Koyo's processes serve and call the services of `proto/`. They are built of threads and
//! blocking I/O; gRPC runs beside them on a runtime of its own ([`runtime`]). A daemon keeps its
//! accept loops and hands each connection it takes to its server tagged with the listener it
//! came on ([`serve`]), which alone decides who a call is from ([`Caller`]). A client reaches a
//! service over one pipe, to its socket here or to another machine's ([`channel`]); either way
//! it is the same generated client. A refusal carries a typed detail beside its status
//! ([`detail`]).

pub mod caller;
pub mod channel;
pub mod detail;
pub mod runtime;
pub mod serve;

pub use caller::{CALLER_HEADER, Caller};
pub use runtime::runtime;
pub use serve::{Accepted, Origin};
