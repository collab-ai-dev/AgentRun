use std::sync::Arc;

use rcgen::{CertificateParams, KeyPair};
use rustls::ServerConfig;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::server::{ClientHello, ResolvesServerCert};
use rustls::sign::CertifiedKey;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};
use tokio_rustls::TlsAcceptor;

use super::*;

struct Identity {
    der: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
}

fn identity() -> Identity {
    let key = KeyPair::generate().unwrap();
    let cert = CertificateParams::new(vec!["guest".to_string()])
        .unwrap()
        .self_signed(&key)
        .unwrap();
    Identity {
        der: cert.der().clone(),
        key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
    }
}

fn server(
    identity: &Identity,
    versions: &[&'static rustls::SupportedProtocolVersion],
) -> TlsAcceptor {
    let config =
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![identity.der.clone()], identity.key.clone_key())
            .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

/// Presents one certificate and signs with another's key: a guest that cannot prove the pinned
/// certificate is its own.
#[derive(Debug)]
struct Impostor(Arc<CertifiedKey>);

impl ResolvesServerCert for Impostor {
    fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        Some(Arc::clone(&self.0))
    }
}

async fn handshake(acceptor: TlsAcceptor, pin: CertificatePin) -> Result<Vec<Vec<u8>>, Refusal> {
    let (client, server) = duplex(64 << 10);
    let serve = tokio::spawn(async move {
        if let Ok(mut tls) = acceptor.accept(server).await {
            let mut byte = [0u8; 1];
            if tls.read_exact(&mut byte).await.is_ok() {
                let _ = tls.write_all(&byte).await;
                let _ = tls.flush().await;
            }
        }
    });
    let tls = PinnedRdpTls::new(pin)?;
    let mut stream = tls.connect(client).await?;
    let chain = stream
        .get_ref()
        .1
        .peer_certificates()
        .unwrap()
        .iter()
        .map(|cert| cert.as_ref().to_vec())
        .collect();
    stream.write_all(b"x").await.unwrap();
    stream.flush().await.unwrap();
    let mut echo = [0u8; 1];
    stream.read_exact(&mut echo).await.unwrap();
    assert_eq!(&echo, b"x");
    serve.await.unwrap();
    Ok(chain)
}

#[tokio::test]
async fn the_pinned_certificate_is_accepted_over_tls_13_and_12() {
    let guest = identity();
    let pin = CertificatePin::of_certificate(guest.der.as_ref());
    for versions in [
        &[&rustls::version::TLS13][..],
        &[&rustls::version::TLS12][..],
    ] {
        let chain = handshake(server(&guest, versions), pin).await.unwrap();
        assert_eq!(chain, vec![guest.der.as_ref().to_vec()]);
    }
}

#[tokio::test]
async fn another_certificate_is_refused_as_a_pin_mismatch() {
    let guest = identity();
    let revoked = identity();
    let pin = CertificatePin::of_certificate(revoked.der.as_ref());
    let refusal = handshake(server(&guest, &[&rustls::version::TLS13]), pin)
        .await
        .unwrap_err();
    assert_eq!(refusal, Refusal::CertificatePin);
}

#[tokio::test]
async fn a_handshake_signed_with_another_key_is_refused() {
    let pinned = identity();
    let other = identity();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let key = provider
        .key_provider
        .load_private_key(other.key.clone_key())
        .unwrap();
    let certified = Arc::new(CertifiedKey::new(vec![pinned.der.clone()], key));
    for versions in [
        &[&rustls::version::TLS13][..],
        &[&rustls::version::TLS12][..],
    ] {
        let config = ServerConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(versions)
            .unwrap()
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(Impostor(Arc::clone(&certified))));
        let pin = CertificatePin::of_certificate(pinned.der.as_ref());
        let refusal = handshake(TlsAcceptor::from(Arc::new(config)), pin)
            .await
            .unwrap_err();
        assert_eq!(refusal, Refusal::TlsSignature, "{versions:?}");
    }
}

#[tokio::test]
async fn a_peer_that_speaks_no_tls_is_a_guest_failure() {
    let (client, mut server) = duplex(1024);
    let tls = PinnedRdpTls::new(CertificatePin::of_certificate(b"x")).unwrap();
    let peer = tokio::spawn(async move {
        let mut hello = [0u8; 5];
        server.read_exact(&mut hello).await.unwrap();
        drop(server);
    });
    let refusal = tls.connect(client).await.unwrap_err();
    assert_eq!(refusal, Refusal::Guest);
    peer.await.unwrap();

    let (client, mut server) = duplex(1024);
    let peer = tokio::spawn(async move {
        let mut hello = [0u8; 5];
        server.read_exact(&mut hello).await.unwrap();
        server
            .write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n")
            .await
            .unwrap();
    });
    let refusal = tls.connect(client).await.unwrap_err();
    assert_eq!(refusal, Refusal::Tls);
    peer.await.unwrap();
}

#[tokio::test]
async fn the_budget_bounds_reads_until_it_is_lifted() {
    let (mut writer, reader) = duplex(1024);
    writer.write_all(&[7u8; 100]).await.unwrap();
    let mut budget = HandshakeBudget::new(reader, 10);
    let mut buf = [0u8; 64];
    let read = budget.read(&mut buf).await.unwrap();
    assert_eq!(read, 10);
    let error = budget.read(&mut buf).await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    budget.lift();
    let read = budget.read(&mut buf).await.unwrap();
    assert_eq!(read, 64);
    budget.write_all(b"ok").await.unwrap();
    budget.flush().await.unwrap();
    budget.shutdown().await.unwrap();
}

#[tokio::test]
async fn a_buffer_below_the_bound_does_not_widen_it() {
    let (mut writer, reader) = duplex(64 << 10);
    writer.write_all(&[7u8; 17 << 10]).await.unwrap();
    let port = tokio::io::BufReader::with_capacity(32 << 10, reader);
    let mut budget = HandshakeBudget::new(port, 16 << 10);
    let mut all = vec![0u8; 17 << 10];
    let error = budget.read_exact(&mut all).await.unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}
