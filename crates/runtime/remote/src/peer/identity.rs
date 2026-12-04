//! The node's range identity and the TLS of the peer transport: TLS 1.3 only, each end proving
//! an Ed25519 key as an RFC 7250 raw public key, ALPN `h2` only, no certificate and no CA. The
//! endpoint ID is the public key in lowercase hex.

use std::path::Path;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, SubjectPublicKeyInfoDer,
    UnixTime,
};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::sign::CertifiedKey;
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, DistinguishedName, ServerConfig,
    SignatureScheme,
};
use snafu::ResultExt;

use crate::error::{RemoteError, Result, TlsSnafu};

/// The ALPN both ends offer.
pub const ALPN: &[u8] = b"h2";

/// The DER prefix of an Ed25519 SubjectPublicKeyInfo; the 32-byte key follows.
const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// The DER prefix of a PKCS#8 v1 Ed25519 private key; the 32-byte seed follows.
const PKCS8_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// An Ed25519 public key as a SubjectPublicKeyInfo.
pub fn spki_der(public: &[u8; 32]) -> Vec<u8> {
    let mut der = Vec::with_capacity(SPKI_PREFIX.len() + 32);
    der.extend_from_slice(&SPKI_PREFIX);
    der.extend_from_slice(public);
    der
}

/// The Ed25519 public key a SubjectPublicKeyInfo holds, if it holds one.
pub fn key_of_spki(der: &[u8]) -> Option<[u8; 32]> {
    let key = der.strip_prefix(&SPKI_PREFIX)?;
    key.try_into().ok()
}

/// A public key's endpoint ID.
pub fn endpoint_id(public: &[u8; 32]) -> String {
    hex::encode(public)
}

/// The public key an endpoint ID names.
pub fn parse_endpoint_id(id: &str) -> Option<[u8; 32]> {
    if id.len() != 64 || !id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut key = [0u8; 32];
    hex::decode_to_slice(id, &mut key).ok()?;
    Some(key)
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

fn algorithms() -> WebPkiSupportedAlgorithms {
    rustls::crypto::ring::default_provider().signature_verification_algorithms
}

/// The node's range identity: its Ed25519 key.
#[derive(Clone)]
pub struct RangeIdentity {
    public: [u8; 32],
    certified: Arc<CertifiedKey>,
}

impl std::fmt::Debug for RangeIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RangeIdentity")
            .field("endpoint", &self.endpoint_id())
            .finish_non_exhaustive()
    }
}

impl RangeIdentity {
    /// Reads the identity's secret file: exactly 32 raw bytes, the Ed25519 secret key, a
    /// regular file with no group or other permission, opened without following a link.
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = agentrun_tls::read_secret_file(path).map_err(|error| {
            RemoteError::refused(
                format!("the range identity {} is refused: {error}", path.display()),
                false,
            )
        })?;
        let secret: [u8; 32] = bytes.as_slice().try_into().map_err(|_| {
            RemoteError::refused(
                format!(
                    "the range identity {} holds {} bytes, not 32",
                    path.display(),
                    bytes.len()
                ),
                false,
            )
        })?;
        RangeIdentity::from_secret(&secret)
    }

    /// The identity of `secret`.
    pub fn from_secret(secret: &[u8; 32]) -> Result<Self> {
        let public = SigningKey::from_bytes(secret).verifying_key().to_bytes();
        let mut pkcs8 = Vec::with_capacity(PKCS8_PREFIX.len() + 32);
        pkcs8.extend_from_slice(&PKCS8_PREFIX);
        pkcs8.extend_from_slice(secret);
        let key = provider()
            .key_provider
            .load_private_key(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8)))
            .context(TlsSnafu)?;
        let certified = CertifiedKey::new(vec![CertificateDer::from(spki_der(&public))], key);
        Ok(RangeIdentity {
            public,
            certified: Arc::new(certified),
        })
    }

    /// The public key.
    pub fn public_key(&self) -> [u8; 32] {
        self.public
    }

    /// The endpoint ID: the public key in lowercase hex.
    pub fn endpoint_id(&self) -> String {
        endpoint_id(&self.public)
    }

    /// The provider's TLS: any caller proving an Ed25519 key completes the handshake; the
    /// caller is authorized by that key afterwards.
    pub fn server_config(&self) -> Result<Arc<ServerConfig>> {
        let mut config = ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .context(TlsSnafu)?
            .with_client_cert_verifier(Arc::new(RawKeyClients {
                algorithms: algorithms(),
            }))
            .with_cert_resolver(Arc::new(
                rustls::server::AlwaysResolvesServerRawPublicKeys::new(Arc::clone(&self.certified)),
            ));
        config.alpn_protocols = vec![ALPN.to_vec()];
        Ok(Arc::new(config))
    }

    /// The consumer's TLS toward the provider whose key is `expected`: a handshake that
    /// proves another key fails.
    pub fn client_config(&self, expected: [u8; 32]) -> Result<Arc<ClientConfig>> {
        let mut config = ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .context(TlsSnafu)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(RawKeyServer {
                expected,
                algorithms: algorithms(),
            }))
            .with_client_cert_resolver(Arc::new(
                rustls::client::AlwaysResolvesClientRawPublicKeys::new(Arc::clone(&self.certified)),
            ));
        config.alpn_protocols = vec![ALPN.to_vec()];
        Ok(Arc::new(config))
    }
}

/// The name a consumer gives a provider's handshake: unused by the raw-key check.
pub fn server_name() -> ServerName<'static> {
    ServerName::try_from("peer.agentrun.invalid")
        .unwrap_or_else(|_| ServerName::IpAddress(std::net::IpAddr::from([127, 0, 0, 1]).into()))
}

/// The key a connection's peer proved.
pub fn peer_key(state: &rustls::CommonState) -> Option<[u8; 32]> {
    let certificates = state.peer_certificates()?;
    key_of_spki(certificates.first()?.as_ref())
}

fn bad_key() -> rustls::Error {
    rustls::Error::InvalidCertificate(CertificateError::BadEncoding)
}

#[derive(Debug)]
struct RawKeyServer {
    expected: [u8; 32],
    algorithms: WebPkiSupportedAlgorithms,
}

impl ServerCertVerifier for RawKeyServer {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let key = key_of_spki(end_entity.as_ref()).ok_or_else(bad_key)?;
        if key != self.expected {
            return Err(rustls::Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not spoken".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            dss,
            &self.algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

#[derive(Debug)]
struct RawKeyClients {
    algorithms: WebPkiSupportedAlgorithms,
}

impl ClientCertVerifier for RawKeyClients {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> std::result::Result<ClientCertVerified, rustls::Error> {
        key_of_spki(end_entity.as_ref()).ok_or_else(bad_key)?;
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("TLS 1.2 is not spoken".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature_with_raw_key(
            message,
            &SubjectPublicKeyInfoDer::from(cert.as_ref()),
            dss,
            &self.algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }

    fn requires_raw_public_keys(&self) -> bool {
        true
    }
}

#[cfg(test)]
#[path = "identity.test.rs"]
mod tests;
