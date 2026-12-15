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
