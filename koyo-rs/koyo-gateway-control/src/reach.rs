//! Reaching the gateway in a folder, and through it another host of the pool: a client of its own
//! socket ([`connect`]), which doesn't start it, and a channel to a host's services ([`to_host`]),
//! on which each call names the host in its `:authority` and the gateway passes it on over its own
//! connection to that host. The same generated client runs on that channel as on a service's
//! socket here; the device's key never leaves the gateway. Each waits for its connection on gRPC's
//! runtime, so it's made where waiting is fine.

use std::io;

use koyo_pool_api::DeviceId;
use koyo_pool_api::local::Client;
use koyo_rpc::channel::Ended;
use tonic::transport::Channel;

use crate::paths::GatewayDir;

/// A client of the gateway in `dir`, connected now; it isn't started when none runs.
///
/// # Errors
/// Why its socket couldn't be reached.
pub fn connect(dir: &GatewayDir) -> io::Result<Client> {
    Client::on(koyo_daemon::connect(&dir.socket())?)
}

/// A channel to `host`'s services through the gateway in `dir`, connected now to the gateway's
/// hosts socket, and its connection's end. A call the gateway can't pass on fails with its
/// refusal, a `koyo.pool.v1.Failure` among the status's details: `host` isn't a member, has no
/// address, can't be reached, or proved another key; or its daemon didn't take the call.
///
/// # Errors
/// Why the gateway's hosts socket couldn't be reached.
pub fn to_host(dir: &GatewayDir, host: DeviceId) -> io::Result<(Channel, Ended)> {
    let pipe = koyo_daemon::connect(&dir.hosts())?;
    let channel = koyo_rpc::runtime()?.block_on(koyo_rpc::channel::to_host(pipe, host.as_bytes()));
    channel.map_err(io::Error::other)
}
