//! A front door taking a connection: the handshake, then who's at the other end, for the server
//! to serve the connection as ([`crate::serve::Accepted::hand_inbound`]).

use std::io;
use std::sync::Arc;

use rustls::ServerConfig;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

use super::verify::device_key;
use super::{HANDSHAKE_WITHIN, Peer, exporter, speaks_h2};

/// A connection the front door took, its handshake done, and the peer at its other end.
#[derive(Debug)]
pub struct Inbound {
    stream: TlsStream<TcpStream>,
    peer: Peer,
}

impl Inbound {
    /// Who's at the other end: the key it proved, and the session's exporter.
    pub fn peer(&self) -> Peer {
        self.peer
    }

    /// The connection, and who's at its other end: for a front door that serves it itself.
    pub fn into_parts(self) -> (TlsStream<TcpStream>, Peer) {
        (self.stream, self.peer)
    }
}

/// The handshake on `tcp`, as `config` takes callers ([`super::server_config`]), within
/// [`HANDSHAKE_WITHIN`]: a caller that proves a key the pool hasn't removed, and speaks HTTP/2.
/// What the door sends on it goes with no delay, as what a caller sends does ([`super::dial`]).
pub async fn accept(tcp: TcpStream, config: &Arc<ServerConfig>) -> io::Result<Inbound> {
    let shaking = async {
        tcp.set_nodelay(true)?;
        let stream = TlsAcceptor::from(Arc::clone(config)).accept(tcp).await?;
        let (_, connection) = stream.get_ref();
        if !speaks_h2(connection) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "the caller speaks no HTTP/2",
            ));
        }
        let key = match connection.peer_certificates() {
            Some([certificate]) => device_key(certificate, &[]),
            _ => Err(rustls::Error::NoCertificatesPresented),
        }
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let exporter = exporter(connection)?;
        Ok(Inbound {
            stream,
            peer: Peer { key, exporter },
        })
    };
    timeout(HANDSHAKE_WITHIN, shaking)
        .await
        .map_err(|late| io::Error::new(io::ErrorKind::TimedOut, late))?
}
