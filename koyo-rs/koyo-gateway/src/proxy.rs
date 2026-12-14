//! The app's calls passed on (`Service::App`): a device's connection, its hello done, is served
//! as HTTP/2, and each call on it goes on to the app's forwarded socket on an HTTP/2 connection
//! of its own, naming the device in `koyo-caller`, written over whatever the call came with, so
//! the app takes the call for the device the hello proved and no other. The answers come back
//! as they are, streams and trailers with them. A connection to the app is the device's alone,
//! and is held as a forward is, so the device's removal or silence closes both ends; when either
//! end goes, the other is closed.

use std::io;
use std::net::TcpStream;
use std::os::unix::net::UnixStream;
use std::sync::Arc;

use hyper::body::Incoming;
use hyper::header::HeaderValue;
use hyper::service::service_fn;
use hyper::{Request, client, server};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use koyo_gateway_control::DeviceId;
use koyo_rpc::serve::{KEEPALIVE, KEEPALIVE_TIMEOUT};
use koyo_rpc::{CALLER_HEADER, Caller};

use crate::forward::Ends;
use crate::gateway::Gateway;

/// Passes on the calls `wire`, whose far side is `device`, carries to the app over `local`,
/// until either ends; then both are closed.
pub fn serve(gateway: &Arc<Gateway>, device: DeviceId, wire: &TcpStream, local: &UnixStream) {
    let ends = match Ends::of(wire, local) {
        Ok(ends) => Arc::new(ends),
        Err(error) => {
            log::warn!("couldn't pass on the app's calls for {device}: {error}");
            return;
        }
    };
    let Some(id) = gateway.enlist_forward(device, Arc::clone(&ends)) else {
        return;
    };
    if let Err(error) = pass(device, wire, local) {
        log::debug!("the app's calls for {device} ended: {error}");
    }
    ends.close();
    gateway.forwards.forget(&device, id);
}

/// Serves `wire` as HTTP/2, each call passed on to the app over `local` naming `device`, until
/// either connection ends.
fn pass(device: DeviceId, wire: &TcpStream, local: &UnixStream) -> io::Result<()> {
    let header = Caller::Device(device.to_string()).header().unwrap_or_default();
    let caller = HeaderValue::from_str(&header).map_err(io::Error::other)?;
    let (wire, local) = (wire.try_clone()?, local.try_clone()?);
    wire.set_nonblocking(true)?;
    local.set_nonblocking(true)?;
    koyo_rpc::runtime()?.block_on(async move {
        let wire = tokio::net::TcpStream::from_std(wire)?;
        let local = tokio::net::UnixStream::from_std(local)?;
        let (app, to_app) = client::conn::http2::Builder::new(TokioExecutor::new())
            .timer(TokioTimer::new())
            .handshake::<_, Incoming>(TokioIo::new(local))
            .await
            .map_err(io::Error::other)?;
        let passing = service_fn(move |mut request: Request<Incoming>| {
            (request.headers_mut()).insert(CALLER_HEADER, caller.clone());
            let mut app = app.clone();
            async move { app.send_request(request).await }
        });
        let mut builder = server::conn::http2::Builder::new(TokioExecutor::new());
        builder
            .timer(TokioTimer::new())
            .keep_alive_interval(KEEPALIVE)
            .keep_alive_timeout(KEEPALIVE_TIMEOUT)
            .max_concurrent_streams(None);
        let from_device = builder.serve_connection(TokioIo::new(wire), passing);
        tokio::select! {
            ended = from_device => ended.map_err(io::Error::other),
            ended = to_app => ended.map_err(io::Error::other),
        }
    })
}
