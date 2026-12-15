//! The gateway's local half (`docs/remote.md` 5.1): its folder (`paths`), what it keeps there for
//! the machine's other daemons (`start`, `as_host`), the machine's own gateway, which its clients
//! start and replace by another build's (`own`), and reaching it and through it another host of
//! the pool (`reach`), on top of what every device of a pool agrees on and the client of a
//! gateway's own socket (`koyo_pool_api`), which is re-exported here whole, what the socket says
//! at the root, so the gateway and its local callers name both from one crate.

pub mod as_host;
pub mod own;
pub mod paths;
pub mod reach;
pub mod start;

pub use koyo_pool_api::local::{
    Admitted, Client, Code, CodeId, DAEMON_VERSION, Followed, Following, JoinedPool, Listening,
    Member, Snapshot, Snapshots, Status, Updating, Writing,
};
pub use koyo_pool_api::*;
pub use own::OwnGateway;
pub use paths::GatewayDir;
pub use reach::{connect, to_host};
