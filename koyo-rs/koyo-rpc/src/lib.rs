//! How Koyo's processes serve and call the services of `proto/`. They are built of threads and
//! blocking I/O; gRPC runs beside them on a runtime of its own ([`runtime`]). A daemon keeps its
//! accept loops and hands each connection it takes to its server with the listener it came on,
//! which alone decides who a call is from ([`Caller`]): the connection is served by services
//! made for that listener ([`serve`]). A client reaches a service over one pipe, to its socket
//! here or to another machine's, and knows when that pipe's connection ended ([`channel`]);
//! either way it is the same generated client. Between the devices of a pool, the connection is
//! TLS, each end pinned to the other's key ([`tls`]). A refusal carries a typed detail beside its
//! status ([`detail`]). What a call's end says, and what a message lacks, every service reads
//! alike ([`call`]), and JSON as the wire carries it ([`json`]).

pub mod call;
pub mod caller;
pub mod channel;
pub mod detail;
pub mod json;
pub mod runtime;
pub mod serve;
pub mod tls;

pub use caller::{CALLER_HEADER, CHAT_HEADER, Caller, DoorChat};
pub use runtime::runtime;
pub use serve::{Accepted, Origin};
