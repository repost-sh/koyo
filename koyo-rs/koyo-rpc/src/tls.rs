//! TLS between the devices of a pool, by their keys: how a gateway's front door takes a
//! connection and a device dials one. A device is its Ed25519 key, and proves it with a
//! certificate that key signs itself, made in memory as it starts and never kept
//! ([`Identity`]). Neither end trusts a name, a date or a chain; each pins the other's key: the
//! caller the key of the host it meant, or any key while it joins and has none to pin yet
//! ([`PinnedHost`], [`Expect`]), the host any key its pool hasn't removed ([`PoolPeers`]), its
//! pool deciding once the handshake is done what that key may call. TLS 1.3 alone, by ring, with
//! HTTP/2 the one protocol either end speaks over it (ALPN `h2`), and no session resumed, so every
//! connection's key is judged anew.
//!
//! What both ends get of a connection is the same [`Peer`]: the key the other end proved, and a
//! secret this session alone has, its exporter, which binds a join's exchange to it. A caller gets
//! a channel over the connection besides ([`dial`]); a server serves the connection with the peer
//! on each of its requests ([`accept`], [`crate::serve::Accepted::hand_inbound`]). This module
//! knows keys as their 32 bytes: what a device is, and which of them the pool holds, is the pool's.

mod dial;
mod inbound;
mod verify;

use std::io;
use std::sync::Arc;
use std::time::Duration;

use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_ED25519};
use rustls::client::Resumption;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use rustls::server::NoServerSessionStorage;
use rustls::sign::{CertifiedKey, SingleCertAndKey};
use rustls::{ClientConfig, ConnectionCommon, ServerConfig};

pub use dial::{DialError, Dialed, dial};
pub use inbound::{Inbound, accept};
pub use verify::{Expect, PinnedHost, PoolPeers, WrongKey};

/// The one protocol either end speaks over TLS, by its ALPN name: HTTP/2.
pub const ALPN: &[u8] = b"h2";

/// The label a session's exporter is drawn under (RFC 8446 7.5), for a join to bind its
/// exchange to the session.
pub const EXPORTER_LABEL: &[u8] = b"EXPORTER-koyo-join";

/// How long a TCP connection to a host may take.
pub const CONNECT_WITHIN: Duration = Duration::from_secs(5);

/// How long the handshake may take, either end, once the TCP connection is made.
pub const HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);

/// The other end of a connection whose handshake is done, as both ends know it: the key it
/// proved, and the session's exporter, which only the two ends of this session can draw. A
/// server hands it to every request on the connection, among the request's extensions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Peer {
    /// The other end's Ed25519 public key.
    pub key: [u8; 32],
    /// 32 bytes of the session's exporter, drawn under [`EXPORTER_LABEL`] with no context.
    pub exporter: [u8; 32],
}

/// A device's identity in a handshake: a certificate of its key, which the key signs itself,
/// and the key that signs for it.
#[derive(Debug, Clone)]
pub struct Identity {
    certified: Arc<CertifiedKey>,
    key: [u8; 32],
}

impl Identity {
    /// The identity of the Ed25519 key a PKCS#8 document holds (v1, RFC 8410, or v2): a
    /// certificate made now, whose subject is the key in hex, valid from a day before now, so a
    /// peer whose clock is behind takes it, for a hundred years.
    pub fn from_pkcs8(pkcs8: &[u8]) -> io::Result<Identity> {
        let document = PrivatePkcs8KeyDer::from(pkcs8.to_vec());
        let pair = KeyPair::from_pkcs8_der_and_sign_algo(&document, &PKCS_ED25519)
            .map_err(|error| invalid(format!("the device's key doesn't read: {error}")))?;
        let key = <[u8; 32]>::try_from(pair.public_key_raw())
            .map_err(|error| invalid(format!("the device's key isn't Ed25519's: {error}")))?;
        let mut params = CertificateParams::default();
        params.distinguished_name = DistinguishedName::new();
        params
            .distinguished_name
            .push(DnType::CommonName, hex(&key));
        let now = time::OffsetDateTime::now_utc();
        let dated = |shifted: Option<time::OffsetDateTime>| {
            shifted.ok_or_else(|| invalid("the clock is past what a certificate can say".into()))
        };
        params.not_before = dated(now.checked_sub(time::Duration::days(1)))?;
        params.not_after = dated(now.checked_add(time::Duration::days(100 * 365 + 25)))?;
        let certificate = params
            .self_signed(&pair)
            .map_err(|error| invalid(format!("the device's certificate wasn't made: {error}")))?;
        let signer = rustls::crypto::ring::sign::any_eddsa_type(&document)
            .map_err(|error| invalid(format!("the device's key won't sign: {error}")))?;
        Ok(Identity {
            certified: Arc::new(CertifiedKey::new(vec![certificate.der().clone()], signer)),
            key,
        })
    }

    /// The device's key, which its certificate holds.
    pub fn key(&self) -> [u8; 32] {
        self.key
    }

    /// Its certificate, DER: what a tool that speaks TLS (`buf curl --cert`) presents for it.
    pub fn certificate(&self) -> &CertificateDer<'static> {
        &self.certified.cert[0]
    }
}

/// How a device dials a host as `identity`, the host's key as `expect` says.
pub fn client_config(identity: &Identity, expect: Expect) -> io::Result<ClientConfig> {
    let mut config = ClientConfig::builder_with_provider(Arc::new(provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedHost::new(expect)))
        .with_client_cert_resolver(Arc::new(SingleCertAndKey::from(Arc::clone(
            &identity.certified,
        ))));
    config.alpn_protocols = vec![ALPN.to_vec()];
    config.resumption = Resumption::disabled();
    Ok(config)
}

/// How a gateway's front door takes connections as `identity`, refusing the keys `peers` says
/// are removed.
pub fn server_config(identity: &Identity, peers: PoolPeers) -> io::Result<ServerConfig> {
    let mut config = ServerConfig::builder_with_provider(Arc::new(provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_client_cert_verifier(Arc::new(peers))
        .with_cert_resolver(Arc::new(SingleCertAndKey::from(Arc::clone(
            &identity.certified,
        ))));
    config.alpn_protocols = vec![ALPN.to_vec()];
    config.session_storage = Arc::new(NoServerSessionStorage {});
    config.send_tls13_tickets = 0;
    Ok(config)
}

/// The cryptography both ends use: ring's.
fn provider() -> CryptoProvider {
    rustls::crypto::ring::default_provider()
}

/// The session's exporter, once its handshake is done.
fn exporter<Data>(connection: &ConnectionCommon<Data>) -> io::Result<[u8; 32]> {
    connection
        .export_keying_material([0; 32], EXPORTER_LABEL, None)
        .map_err(io::Error::other)
}

/// Whether the session speaks HTTP/2: rustls lets a session whose client offered no protocol
/// go on without one, which neither end here takes.
fn speaks_h2<Data>(connection: &ConnectionCommon<Data>) -> bool {
    connection.alpn_protocol() == Some(ALPN)
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// `bytes` in lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}
