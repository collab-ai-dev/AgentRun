use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

/// A public root certificate (GlobalSign Root CA - R3), as a PEM bundle.
const ROOT_PEM: &str = "\
-----BEGIN CERTIFICATE-----\n\
MIIDXzCCAkegAwIBAgILBAAAAAABIVhTCKIwDQYJKoZIhvcNAQELBQAwTDEgMB4G\n\
A1UECxMXR2xvYmFsU2lnbiBSb290IENBIC0gUjMxEzARBgNVBAoTCkdsb2JhbFNp\n\
Z24xEzARBgNVBAMTCkdsb2JhbFNpZ24wHhcNMDkwMzE4MTAwMDAwWhcNMjkwMzE4\n\
MTAwMDAwWjBMMSAwHgYDVQQLExdHbG9iYWxTaWduIFJvb3QgQ0EgLSBSMzETMBEG\n\
A1UEChMKR2xvYmFsU2lnbjETMBEGA1UEAxMKR2xvYmFsU2lnbjCCASIwDQYJKoZI\n\
hvcNAQEBBQADggEPADCCAQoCggEBAMwldpB5BngiFvXAg7aEyiie/QV2EcWtiHL8\n\
RgJDx7KKnQRfJMsuS+FggkbhUqsMgUdwbN1k0ev1LKMPgj0MK66X17YUhhB5uzsT\n\
gHeMCOFJ0mpiLx9e+pZo34knlTifBtc+ycsmWQ1z3rDI6SYOgxXG71uL0gRgykmm\n\
KPZpO/bLyCiR5Z2KYVc3rHQU3HTgOu5yLy6c+9C7v/U9AOEGM+iCK65TpjoWc4zd\n\
QQ4gOsC0p6Hpsk+QLjJg6VfLuQSSaGjlOCZgdbKfd/+RFO+uIEn8rUAVSNECMWEZ\n\
XriX7613t2Saer9fwRPvm2L7DWzgVGkWqQPabumDk3F2xmmFghcCAwEAAaNCMEAw\n\
DgYDVR0PAQH/BAQDAgEGMA8GA1UdEwEB/wQFMAMBAf8wHQYDVR0OBBYEFI/wS3+o\n\
LkUkrk1Q+mOai97i3Ru8MA0GCSqGSIb3DQEBCwUAA4IBAQBLQNvAUKr+yAzv95ZU\n\
RUm7lgAJQayzE4aGKAczymvmdLm6AC2upArT9fHxD4q/c2dKg8dEe3jgr25sbwMp\n\
jjM5RcOO5LlXbKr8EpbsU8Yt5CRsuZRj+9xTaGdWPoO4zzUhw8lo/s7awlOqzJCK\n\
6fBdRoyV3XpYKBovHd7NADdBj+1EbddTKJd+82cEHhXXipa0095MJ6RMG3NzdvQX\n\
mcIfeg7jLQitChws/zyrVQ4PkX4268NXSb7hLi18YIvDQVETI53O9zJrlAGomecs\n\
Mx86OyXShkDOOyyGeMlhLxS67ttVb9+E7gUJTb0o2HLO02JQZR7rkpeDMdmztcpH\n\
WD9f\n\
-----END CERTIFICATE-----\n\
";

#[test]
fn a_pem_bundle_yields_its_certificates() {
    let certs = parse_pem(ROOT_PEM.as_bytes()).unwrap();
    assert_eq!(certs.len(), 1);
    let twice = format!("{ROOT_PEM}{ROOT_PEM}");
    assert_eq!(parse_pem(twice.as_bytes()).unwrap().len(), 2);
}

#[test]
fn a_bundle_without_a_certificate_is_refused() {
    let error = parse_pem(b"not a certificate").unwrap_err();
    assert!(
        error.to_string().contains("holds no certificate"),
        "{error}"
    );
    let broken = ROOT_PEM.replace("MIID", "!!!!");
    assert!(parse_pem(broken.as_bytes()).is_err());
}

#[tokio::test]
async fn a_transport_builds_with_native_or_given_roots() {
    let native = Transport::new(&Roots::Native, None, Duration::from_secs(1)).unwrap();
    assert_eq!(format!("{native:?}"), "Transport");
    let certs = parse_pem(ROOT_PEM.as_bytes()).unwrap();
    let roots = Roots::Only(certs);
    assert_eq!(format!("{roots:?}"), "Only(1 certificates)");
    Transport::new(&roots, None, Duration::from_secs(1)).unwrap();
}

#[tokio::test]
async fn a_dial_to_a_closed_port_fails_as_a_dial() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let transport = Transport::new(&Roots::Native, None, Duration::from_secs(1)).unwrap();
    let uri: Uri = format!("http://{address}/v1").parse().unwrap();
    let error = transport.dial(&uri).await.unwrap_err();
    assert!(
        matches!(error, crate::error::Error::Dial { .. }),
        "{error:?}"
    );
}

/// A certificate authority, and the PEM text of a certificate and key that it signs for `name`.
struct Authority {
    pem: String,
    issuer: rcgen::Issuer<'static, rcgen::KeyPair>,
}

impl Authority {
    fn new() -> Self {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let pem = params.self_signed(&key).unwrap().pem();
        Authority {
            pem,
            issuer: rcgen::Issuer::new(params, key),
        }
    }

    fn sign(&self, name: &str) -> (String, String) {
        let key = rcgen::KeyPair::generate().unwrap();
        let params = rcgen::CertificateParams::new(vec![name.to_string()]).unwrap();
        let cert = params.signed_by(&key, &self.issuer).unwrap();
        (cert.pem(), key.serialize_pem())
    }
}

/// A TLS server that only a client with a certificate of `authority` finishes a handshake with.
async fn asking_server(authority: &Authority) -> std::net::SocketAddr {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = RootCertStore::empty();
    for cert in parse_pem(authority.pem.as_bytes()).unwrap() {
        roots.add(cert).unwrap();
    }
    let verifier = rustls::server::WebPkiClientVerifier::builder_with_provider(
        Arc::new(roots),
        Arc::clone(&provider),
    )
    .build()
    .unwrap();
    let (cert, key) = authority.sign("localhost");
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(verifier)
        .with_single_cert(
            parse_pem(cert.as_bytes()).unwrap(),
            PrivateKeyDer::from_pem_slice(key.as_bytes()).unwrap(),
        )
        .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let Ok(mut stream) = acceptor.accept(stream).await else {
                continue;
            };
            let mut head = [0u8; 4096];
            let _ = stream.read(&mut head).await;
            let answer = b"HTTP/1.1 200 OK\r\ncontent-length: 4\r\nconnection: close\r\n\r\nup 1";
            let _ = stream.write_all(answer).await;
            let _ = stream.shutdown().await;
        }
    });
    address
}

#[tokio::test]
async fn a_server_that_asks_for_a_certificate_is_shown_the_client_s() {
    let authority = Authority::new();
    let address = asking_server(&authority).await;
    let client = |identity: Option<(String, String)>| {
        let mut builder = crate::Client::builder(format!("https://localhost:{}", address.port()))
            .retry_policy(crate::RetryPolicy {
                max_attempts: 1,
                ..crate::RetryPolicy::default()
            })
            .root_certificates_pem(authority.pem.as_bytes())
            .unwrap();
        if let Some((cert, key)) = identity {
            builder = builder
                .client_certificate_pem(cert.as_bytes(), key.as_bytes())
                .unwrap();
        }
        builder.build().unwrap()
    };
    let shown = client(Some(authority.sign("scraper")));
    assert_eq!(shown.metrics("/metrics").await.unwrap(), "up 1");
    assert!(!format!("{shown:?}").contains("PRIVATE"));
    assert!(client(None).metrics("/metrics").await.is_err());
    let foreign = Authority::new().sign("scraper");
    assert!(client(Some(foreign)).metrics("/metrics").await.is_err());
}

#[test]
fn a_certificate_without_its_own_key_is_refused() {
    let authority = Authority::new();
    let (cert, key) = authority.sign("one");
    let (_, other) = authority.sign("two");
    let error = ClientIdentity::parse(cert.as_bytes(), cert.as_bytes()).unwrap_err();
    assert!(error.to_string().contains("private key"), "{error}");
    assert!(ClientIdentity::parse(b"nothing", key.as_bytes()).is_err());
    let crossed = ClientIdentity::parse(cert.as_bytes(), other.as_bytes()).unwrap();
    assert_eq!(format!("{crossed:?}"), "ClientIdentity(1 certificates)");
    let built = Transport::new(&Roots::Native, Some(&crossed), Duration::from_secs(1));
    assert!(built.is_err());
}
