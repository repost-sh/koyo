//! The front door (DESIGN 1): the gateway's TLS port on the network, its connections with the
//! pool's other devices, and what passes through them. A device proves its key in the handshake
//! (`tls`); a member's connection is kept by its key, and ended when it's removed (`peers`); the
//! gateway serves `koyo.pool.v1` on it in its own process and passes every other package's calls
//! on to the daemon that serves it (`proxy`). Its own connection to each host of the pool
//! (`out`) carries the exchange of the pool both ways, and every call this machine's processes
//! make of that host through the hosts socket (`hosts`).

pub mod hosts;
pub mod out;
pub mod peers;
pub mod proxy;
pub mod tls;

use std::time::Duration;

use hyper::server::conn::http2::Builder;
use hyper_util::rt::{TokioExecutor, TokioTimer};

/// How long a listener of the gateway's waits to take callers again when the system gave it none,
/// as when the process is out of descriptors.
pub const STARVED_WAIT: Duration = Duration::from_secs(1);

/// How the gateway serves a connection, as HTTP/2: pinged once it's idle for `keepalive`, its
/// peer gone when a ping isn't answered within `timeout`, and as many calls and streams at once
/// as its peer makes.
pub fn http2(keepalive: Duration, timeout: Duration) -> Builder<TokioExecutor> {
    let mut builder = Builder::new(TokioExecutor::new());
    builder
        .timer(TokioTimer::new())
        .keep_alive_interval(keepalive)
        .keep_alive_timeout(timeout)
        .max_concurrent_streams(None);
    builder
}
