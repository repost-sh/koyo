//! How each end judges the other's certificate: by the key it holds, and the handshake's proof
//! that the other end has that key, never by a name, a date or a chain. A device presents one
//! certificate, its own, of its Ed25519 key.

use std::fmt;
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::server::ParsedCertificate;
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{
    CertificateError, DigitallySignedStruct, DistinguishedName, Error, OtherError, SignatureScheme,
};

use super::{hex, provider};

/// What an Ed25519 key's `SubjectPublicKeyInfo` is, DER, before the key's 32 bytes (RFC 8410 4):
/// the algorithm `id-Ed25519`, no parameters, and a bit string of the key.
const ED25519_SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Which key a caller takes the host it dials to have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expect {
    /// The key of the member it means to reach: any other fails the handshake, [`WrongKey`].
    Key([u8; 32]),
    /// Any: a join's, which has no key to pin yet, and pins the one the host proved only once
    /// the host has proven the code too.
    Any,
}

/// The host proved another key than the caller expected: set up again under a new key, or
/// another machine at the member's address. It names the key it found.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WrongKey {
    pub found: [u8; 32],
}

impl fmt::Display for WrongKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the host proved another key, {}", hex(&self.found))
    }
}

impl fmt::Debug for WrongKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "WrongKey({})", hex(&self.found))
    }
}

impl std::error::Error for WrongKey {}

/// A certificate isn't a device's: it's more than one, or its key isn't Ed25519.
#[derive(Debug)]
struct NotADevice;

impl fmt::Display for NotADevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a device presents one certificate, of its Ed25519 key")
    }
}

impl std::error::Error for NotADevice {}

/// The key of the device that presented `end_entity` and `intermediates`, which is one
/// certificate of an Ed25519 key.
pub(super) fn device_key(
    end_entity: &CertificateDer<'_>,
    intermediates: &[CertificateDer<'_>],
) -> Result<[u8; 32], Error> {
    let not_a_device =
        || Error::InvalidCertificate(CertificateError::Other(OtherError(Arc::new(NotADevice))));
    if !intermediates.is_empty() {
        return Err(not_a_device());
    }
    let spki = ParsedCertificate::try_from(end_entity)?.subject_public_key_info();
    spki.as_ref()
        .strip_prefix(ED25519_SPKI.as_slice())
        .and_then(|key| <[u8; 32]>::try_from(key).ok())
        .ok_or_else(not_a_device)
}

/// A caller's judge of the host it dials: the key [`Expect`] says, proven in the handshake.
#[derive(Debug)]
pub struct PinnedHost {
    expect: Expect,
    algorithms: WebPkiSupportedAlgorithms,
}

impl PinnedHost {
    pub fn new(expect: Expect) -> PinnedHost {
        PinnedHost {
            expect,
            algorithms: provider().signature_verification_algorithms,
        }
    }
}

impl ServerCertVerifier for PinnedHost {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let found = device_key(end_entity, intermediates)?;
        match self.expect {
            Expect::Key(key) if key != found => Err(Error::InvalidCertificate(
                CertificateError::Other(OtherError(Arc::new(WrongKey { found }))),
            )),
            Expect::Key(_) | Expect::Any => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

/// Whether a key is one the pool removed.
type Removed = dyn Fn(&[u8; 32]) -> bool + Send + Sync;

/// A front door's judge of whoever connects: any device that proves its key, but for a key its
/// pool removed, refused with the alert `certificate_revoked`. Whether the key is a member, and
/// what it may call, the pool decides once the handshake is done.
pub struct PoolPeers {
    removed: Box<Removed>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl PoolPeers {
    /// The judge of a pool for which `removed` says whether a key was removed from it, as it
    /// says at each handshake.
    pub fn new(removed: impl Fn(&[u8; 32]) -> bool + Send + Sync + 'static) -> PoolPeers {
        PoolPeers {
            removed: Box::new(removed),
            algorithms: provider().signature_verification_algorithms,
        }
    }
}

impl fmt::Debug for PoolPeers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PoolPeers")
    }
}

impl ClientCertVerifier for PoolPeers {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, Error> {
        let key = device_key(end_entity, intermediates)?;
        if (self.removed)(&key) {
            return Err(Error::InvalidCertificate(CertificateError::Revoked));
        }
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}
