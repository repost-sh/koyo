//! A device dialing a host's gateway: TCP, then the handshake, both ends' keys proven, then a
//! channel over the connection, which every client of that host is made on.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::ServerName;
use rustls::{AlertDescription, CertificateError};
use tokio::io::AsyncReadExt as _;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tonic::transport::Channel;

use super::verify::{WrongKey, device_key};
use super::{
    CONNECT_WITHIN, Expect, HANDSHAKE_WITHIN, Identity, client_config, exporter, speaks_h2,
};
use crate::channel::{Ended, PipeIo, over};

/// The most of the host's first words read before the channel takes the connection over: an
/// HTTP/2 server's SETTINGS frame, which it sends first, is far less.
const FIRST_WORDS: usize = 16 * 1024;

/// A connection to a host, its handshake done: a channel over it, which says when it ended, and
/// the session as this end knows it.
#[derive(Debug)]
pub struct Dialed {
    pub channel: Channel,
    pub ended: Ended,
    /// The key the host proved: the one expected, or under [`Expect::Any`] whichever it has.
    pub peer: [u8; 32],
    /// The session's exporter, as the host draws it too ([`super::Peer::exporter`]).
    pub exporter: [u8; 32],
}

/// Why a host wasn't reached.
#[derive(Debug)]
pub enum DialError {
    /// No TCP connection to its address within [`CONNECT_WITHIN`]: it's off, or out of reach.
    Unreachable(io::Error),
    /// It proved another key than the one expected.
    WrongKey { found: [u8; 32] },
    /// It refused this device's key, as one its pool removed: the alert `certificate_revoked`.
    Revoked,
    /// The handshake failed otherwise, or didn't end within [`HANDSHAKE_WITHIN`].
    Handshake(io::Error),
}

impl fmt::Display for DialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DialError::Unreachable(error) => write!(f, "can't reach the host: {error}"),
            DialError::WrongKey { found } => write!(f, "{}", WrongKey { found: *found }),
            DialError::Revoked => f.write_str("the host's pool removed this device"),
            DialError::Handshake(error) => write!(f, "the handshake failed: {error}"),
        }
    }
}

impl std::error::Error for DialError {}

impl DialError {
    /// What a failed handshake, `error`, says: the host's key not the one expected, this device
    /// removed, or another failure.
    fn of_handshake(error: io::Error) -> DialError {
        let said = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<rustls::Error>());
        match said {
            Some(rustls::Error::InvalidCertificate(CertificateError::Other(other))) => {
                match other.0.downcast_ref::<WrongKey>() {
                    Some(WrongKey { found }) => DialError::WrongKey { found: *found },
                    None => DialError::Handshake(error),
                }
            }
            Some(rustls::Error::AlertReceived(AlertDescription::CertificateRevoked)) => {
                DialError::Revoked
            }
            _ => DialError::Handshake(error),
        }
    }
}

/// Dials the host at `address` as `identity`, its key as `expect` says: TCP within
/// [`CONNECT_WITHIN`], with no delay on what it sends, so a keystroke's small frame goes at once
/// rather than wait on Nagle's algorithm and the host's delayed acknowledgement, then the
/// handshake within [`HANDSHAKE_WITHIN`]. The handshake is done
/// once the host's first words came: in TLS 1.3 the host judges a caller's certificate after the
/// caller's part is over, so a refusal, `certificate_revoked` among them, is the host's first
/// word, and an HTTP/2 server's first word is otherwise its SETTINGS, which it sends at once
/// and the channel then reads first.
pub async fn dial(
    address: SocketAddr,
    identity: &Identity,
    expect: Expect,
) -> Result<Dialed, DialError> {
    dialing(address, identity, expect, None).await
}

/// Dials a host as [`dial`] does, over a connection asked for a sign of life each `beat`, which ends
/// once it was silent for [`BEATS`](crate::channel::silence::BEATS) of them: one a person watches,
/// who's to hear soon that the network carries nothing.
pub async fn dial_beating(
    address: SocketAddr,
    identity: &Identity,
    expect: Expect,
    beat: Duration,
) -> Result<Dialed, DialError> {
    dialing(address, identity, expect, Some(beat)).await
}

async fn dialing(
    address: SocketAddr,
    identity: &Identity,
    expect: Expect,
    beat: Option<Duration>,
) -> Result<Dialed, DialError> {
    let config = Arc::new(client_config(identity, expect).map_err(DialError::Handshake)?);
    let tcp = timeout(CONNECT_WITHIN, TcpStream::connect(address))
        .await
        .map_err(|late| DialError::Unreachable(io::Error::new(io::ErrorKind::TimedOut, late)))?
        .map_err(DialError::Unreachable)?;
    tcp.set_nodelay(true).map_err(DialError::Unreachable)?;
    let Shaken {
        stream,
        first,
        peer,
        exporter,
    } = timeout(HANDSHAKE_WITHIN, shake(tcp, config, address))
        .await
        .map_err(|late| DialError::Handshake(io::Error::new(io::ErrorKind::TimedOut, late)))??;
    let pipe = move || Ok(PipeIo::tls(stream, first));
    let connected = over(beat, pipe).await;
    let (channel, ended) = connected.map_err(|error| DialError::Handshake(io::Error::other(error)))?;
    Ok(Dialed {
        channel,
        ended,
        peer,
        exporter,
    })
}

/// A connection whose handshake is done, before the channel takes it over.
struct Shaken {
    stream: tokio_rustls::client::TlsStream<TcpStream>,
    /// The host's first words, which the channel reads first.
    first: Vec<u8>,
    peer: [u8; 32],
    exporter: [u8; 32],
}

/// The handshake on `tcp`, to the host at `address`, through the host's first words.
async fn shake(
    tcp: TcpStream,
    config: Arc<rustls::ClientConfig>,
    address: SocketAddr,
) -> Result<Shaken, DialError> {
    let name = ServerName::IpAddress(address.ip().into());
    let mut stream = TlsConnector::from(config)
        .connect(name, tcp)
        .await
        .map_err(DialError::of_handshake)?;
    let (_, connection) = stream.get_ref();
    if !speaks_h2(connection) {
        return Err(DialError::Handshake(io::Error::new(
            io::ErrorKind::InvalidData,
            "the host speaks no HTTP/2",
        )));
    }
    let peer = match connection.peer_certificates() {
        Some([certificate]) => device_key(certificate, &[]),
        _ => Err(rustls::Error::NoCertificatesPresented),
    }
    .map_err(|error| DialError::Handshake(io::Error::new(io::ErrorKind::InvalidData, error)))?;
    let exporter = exporter(connection).map_err(DialError::Handshake)?;
    let mut first = vec![0; FIRST_WORDS];
    let read = stream
        .read(&mut first)
        .await
        .map_err(DialError::of_handshake)?;
    if read == 0 {
        return Err(DialError::Handshake(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the host closed the connection",
        )));
    }
    first.truncate(read);
    Ok(Shaken {
        stream,
        first,
        peer,
        exporter,
    })
}
