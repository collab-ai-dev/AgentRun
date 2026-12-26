use std::sync::Arc;

use postgres::tls::{MakeTlsConnect, TlsConnect};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType, SignatureAlgorithm,
};
use rustls::ServerConfig;
use rustls::pki_types::PrivateKeyDer;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

use super::*;
use crate::backend::postgres::{PostgresDatabase, PostgresSettings, Transport};
use crate::error::StoreError;

struct Ca {
    pem: String,
    issuer: Issuer<'static, KeyPair>,
}

struct Leaf {
    der: Vec<u8>,
    key: Vec<u8>,
}

fn ca(name: &str) -> Ca {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(DnType::CommonName, name);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let key = KeyPair::generate().unwrap();
    let certificate = params.self_signed(&key).unwrap();
    Ca {
        pem: certificate.pem(),
        issuer: Issuer::new(params, key),
    }
}

fn leaf(ca: &Ca, algorithm: &'static SignatureAlgorithm) -> Leaf {
    let mut params = CertificateParams::new(vec!["db.internal".to_owned()]).unwrap();
    params
        .subject_alt_names
        .push(SanType::IpAddress("10.0.0.7".parse().unwrap()));
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    // The certificate's signature is the issuer's: a leaf of another algorithm is self-signed.
    let key = KeyPair::generate_for(algorithm).unwrap();
    let certificate = if ca.issuer.key().algorithm() == algorithm {
        params.signed_by(&key, &ca.issuer).unwrap()
    } else {
        params.self_signed(&key).unwrap()
    };
    Leaf {
        der: certificate.der().to_vec(),
        key: key.serialize_der(),
    }
}

fn server(leaf: &Leaf) -> tokio_rustls::TlsAcceptor {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![CertificateDer::from(leaf.der.clone())],
            PrivateKeyDer::try_from(leaf.key.clone()).unwrap(),
        )
        .unwrap();
    config.alpn_protocols = vec![ALPN.to_vec()];
    tokio_rustls::TlsAcceptor::from(Arc::new(config))
}

/// A handshake of the connector, for `name`, with a server presenting `leaf`; on success one
/// round trip of bytes crosses the session.
async fn handshake(
    trusted: &str,
    leaf: &Leaf,
    name: &str,
) -> io::Result<PostgresTlsStream<DuplexStream>> {
    let (client, server_side) = tokio::io::duplex(64 * 1024);
    let acceptor = server(leaf);
    let served = tokio::spawn(async move {
        let mut stream = acceptor.accept(server_side).await?;
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).await?;
        stream.write_all(&byte).await?;
        stream.flush().await?;
        io::Result::Ok(())
    });
    let mut tls = PostgresTls::from_ca_pem(trusted.as_bytes(), "test").unwrap();
    let connect = MakeTlsConnect::<DuplexStream>::make_tls_connect(&mut tls, name)?;
    let mut stream = TlsConnect::<DuplexStream>::connect(connect, client).await?;
    stream.write_all(b"x").await?;
    stream.flush().await?;
    let mut echoed = [0u8; 1];
    stream.read_exact(&mut echoed).await?;
    assert_eq!(&echoed, b"x");
    served.await.unwrap()?;
    Ok(stream)
}

#[tokio::test]
async fn a_server_the_ca_signed_is_reached_and_bound_to_its_certificate() {
    let ca = ca("store ca");
    let leaf = leaf(&ca, &rcgen::PKCS_ECDSA_P256_SHA256);
    let stream = handshake(&ca.pem, &leaf, "db.internal").await.unwrap();
    assert_eq!(stream.stream.get_ref().1.alpn_protocol(), Some(ALPN));
    assert_eq!(
        stream.end_point.as_deref(),
        Some(Sha256::digest(&leaf.der).as_slice())
    );
}

#[tokio::test]
async fn an_address_host_is_checked_against_the_address_names() {
    let ca = ca("store ca");
    let leaf = leaf(&ca, &rcgen::PKCS_ECDSA_P256_SHA256);
    handshake(&ca.pem, &leaf, "10.0.0.7").await.unwrap();
    let wrong = handshake(&ca.pem, &leaf, "10.0.0.8").await.unwrap_err();
    assert!(wrong.to_string().contains("certificate"), "{wrong}");
}

#[tokio::test]
async fn a_server_of_another_ca_is_refused() {
    let trusted = ca("store ca");
    let other = ca("another ca");
    let leaf = leaf(&other, &rcgen::PKCS_ECDSA_P256_SHA256);
    let refused = handshake(&trusted.pem, &leaf, "db.internal")
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("certificate"), "{refused}");
}

#[tokio::test]
async fn a_host_the_certificate_does_not_name_is_refused() {
    let ca = ca("store ca");
    let leaf = leaf(&ca, &rcgen::PKCS_ECDSA_P256_SHA256);
    let refused = handshake(&ca.pem, &leaf, "other.internal")
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("certificate"), "{refused}");
}

#[test]
fn a_connection_with_no_host_name_is_refused_before_the_handshake() {
    let ca = ca("store ca");
    let mut tls = PostgresTls::from_ca_pem(ca.pem.as_bytes(), "test").unwrap();
    let refused = MakeTlsConnect::<DuplexStream>::make_tls_connect(&mut tls, "").unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn the_ca_file_must_hold_certificates() {
    let empty = PostgresTls::from_ca_pem(b"", "empty.pem").unwrap_err();
    assert!(
        empty.to_string().contains("holds no certificate"),
        "{empty}"
    );
    let text = PostgresTls::from_ca_pem(b"not a certificate\n", "text.pem").unwrap_err();
    assert!(text.to_string().contains("holds no certificate"), "{text}");
    let broken = PostgresTls::from_ca_pem(
        b"-----BEGIN CERTIFICATE-----\n!!!!\n-----END CERTIFICATE-----\n",
        "broken.pem",
    )
    .unwrap_err();
    assert!(broken.to_string().contains("not PEM"), "{broken}");
    let missing =
        PostgresTls::from_ca_file(Path::new("/nonexistent/agentrun-store-ca.pem")).unwrap_err();
    assert!(missing.to_string().contains("cannot be read"), "{missing}");
}

#[test]
fn a_ca_file_of_several_certificates_trusts_each() {
    let first = ca("first");
    let second = ca("second");
    let both = format!("{}{}", first.pem, second.pem);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ca.pem");
    std::fs::write(&path, both).unwrap();
    PostgresTls::from_ca_file(&path).unwrap();
}

#[test]
fn the_binding_hash_follows_the_signature_algorithm() {
    let p256 = ca("p256");
    let cases: [(&'static SignatureAlgorithm, Option<EndPointHash>); 3] = [
        (&rcgen::PKCS_ECDSA_P256_SHA256, Some(EndPointHash::Sha256)),
        (&rcgen::PKCS_ECDSA_P384_SHA384, Some(EndPointHash::Sha384)),
        (&rcgen::PKCS_ED25519, None),
    ];
    for (algorithm, hash) in cases {
        let leaf = leaf(&p256, algorithm);
        assert_eq!(signature_hash(&leaf.der), hash, "{algorithm:?}");
        let end_point = server_end_point(&leaf.der);
        match hash {
            Some(EndPointHash::Sha384) => {
                assert_eq!(end_point, Some(Sha384::digest(&leaf.der).to_vec()));
            }
            Some(_) => assert_eq!(end_point, Some(Sha256::digest(&leaf.der).to_vec())),
            None => assert_eq!(end_point, None),
        }
    }
}

#[test]
fn a_certificate_that_does_not_parse_has_no_binding() {
    let ca = ca("store ca");
    let leaf = leaf(&ca, &rcgen::PKCS_ECDSA_P256_SHA256);
    assert_eq!(signature_hash(&[]), None);
    assert_eq!(signature_hash(&[0x31, 0x00]), None);
    for cut in [1, 4, leaf.der.len() / 2, leaf.der.len() - 1] {
        assert_eq!(signature_hash(&leaf.der[..cut]), None, "cut at {cut}");
    }
    // A length of more bytes than a length may have.
    assert_eq!(signature_hash(&[0x30, 0x85, 0, 0, 0, 0, 1]), None);
}

fn settings(url: &str, ca_file: &Path) -> PostgresSettings {
    PostgresSettings {
        url: url.to_owned(),
        transport: Transport::Tls {
            ca_file: ca_file.to_path_buf(),
        },
        schema: "agentrun".to_owned(),
        call_threads: 1,
        replicas: 1,
        reserve_connections: 0,
    }
}

fn refusal(url: &str, ca_file: &Path) -> String {
    match PostgresDatabase::open(settings(url, ca_file)) {
        Err(error @ StoreError::Config { .. }) => error.to_string(),
        Err(other) => panic!("not a configuration refusal: {other}"),
        Ok(_) => panic!("opened"),
    }
}

#[test]
fn the_tls_transport_refuses_what_it_cannot_check_before_connecting() {
    let dir = tempfile::tempdir().unwrap();
    let ca_file = dir.path().join("ca.pem");
    std::fs::write(&ca_file, ca("store ca").pem).unwrap();
    let unix = refusal("host=/var/run/postgresql user=agentrun", &ca_file);
    assert!(unix.contains("Unix socket"), "{unix}");
    let disabled = refusal(
        "postgresql://agentrun@127.0.0.1:1/postgres?sslmode=disable",
        &ca_file,
    );
    assert!(disabled.contains("sslmode=disable"), "{disabled}");
    let missing = refusal(
        "postgresql://agentrun@127.0.0.1:1/postgres",
        &dir.path().join("absent.pem"),
    );
    assert!(missing.contains("cannot be read"), "{missing}");
}
