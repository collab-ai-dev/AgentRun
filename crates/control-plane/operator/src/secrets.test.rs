use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::api::{ApiError, HttpPublicApi, SandboxApi};

const FIRST: &str = "first-token-of-the-tenant";
const SECOND: &str = "second-token-of-the-tenant";

/// A certificate authority, and a certificate of it for `localhost`.
struct Authority {
    pem: String,
    config: Arc<rustls::ServerConfig>,
}

impl Authority {
    fn new() -> Self {
        let mut params = rcgen::CertificateParams::new(Vec::new()).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let key = rcgen::KeyPair::generate().unwrap();
        let root = params.self_signed(&key).unwrap();
        let issuer = rcgen::Issuer::new(params, key);
        let leaf_key = rcgen::KeyPair::generate().unwrap();
        let leaf = rcgen::CertificateParams::new(vec!["localhost".to_owned()])
            .unwrap()
            .signed_by(&leaf_key, &issuer)
            .unwrap();
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                rustls::pki_types::PrivateKeyDer::try_from(leaf_key.serialize_der()).unwrap(),
            )
            .unwrap();
        Authority {
            pem: root.pem(),
            config: Arc::new(config),
        }
    }

    /// Serves `answer` to every request, and hands on the requests' heads.
    async fn serve(&self, answer: String) -> (String, tokio::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::clone(&self.config));
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let Ok(mut stream) = acceptor.accept(stream).await else {
                    continue;
                };
                let mut head = Vec::new();
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    let mut part = [0; 1_024];
                    let n = stream.read(&mut part).await.unwrap();
                    head.extend_from_slice(&part[..n]);
                }
                let _ = tx.send(String::from_utf8(head).unwrap()).await;
                stream.write_all(answer.as_bytes()).await.unwrap();
                let _ = stream.shutdown().await;
            }
        });
        (format!("https://localhost:{port}"), rx)
    }
}

fn write(path: &Path, text: &str) {
    // A new file each time, as a mounted Secret has: a mark compares more than the time.
    let _ = std::fs::remove_file(path);
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

/// The API's answer to a token it does not know.
fn refused() -> String {
    let body = r#"{"code":"unauthenticated","message":"no","retryable":false,"request_id":"0190e1f0-0000-7000-8000-000000000000"}"#;
    format!(
        "HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn a_new_token_and_a_new_authority_are_taken_while_the_operator_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (token, ca) = (dir.path().join("token"), dir.path().join("ca.crt"));
    let (old, new) = (Authority::new(), Authority::new());
    write(&token, FIRST);
    write(&ca, &old.pem);
    let mut secrets = Secrets::read(token.clone(), Some(ca.clone())).unwrap();
    let metrics = OperatorMetrics::new();

    let (url, mut heads) = old.serve(refused()).await;
    let api = |url: &str, secrets: &Secrets| {
        let (token, dialer) = (secrets.token.clone(), secrets.dialer.clone());
        HttpPublicApi::new(url, token, dialer, Duration::from_secs(5))
    };
    let first = api(&url, &secrets);
    let refusals = first.refusals();
    let error = first.get("sbx-1").await.unwrap_err();
    assert!(error.unauthorized(), "{error}");
    // The refusal is what makes the operator look at its token's file at once.
    refusals.notified().await;
    let head = heads.recv().await.unwrap().to_ascii_lowercase();
    assert!(head.starts_with("get /v1/sandboxes/sbx-1 "), "{head}");
    assert!(
        head.contains(&format!("authorization: bearer {FIRST}")),
        "{head}"
    );
    assert!(head.contains("x-agentrun-request-id: "), "{head}");

    write(&token, SECOND);
    secrets.look(false, &metrics);
    assert_eq!(metrics.secrets_current.value(), 1);
    let _ = first.get("sbx-1").await;
    let head = heads.recv().await.unwrap();
    assert!(head.contains(SECOND), "the client in use has the new token");

    // The cell's authority changes: a server of the new one is refused until the file is new.
    let (url, mut heads) = new.serve(refused()).await;
    let second = api(&url, &secrets);
    match second.get("sbx-1").await.unwrap_err() {
        ApiError::Transport(reason) => assert!(reason.contains("certificate"), "{reason}"),
        other => panic!("{other}"),
    }
    write(&ca, &new.pem);
    secrets.look(false, &metrics);
    assert!(second.get("sbx-1").await.unwrap_err().unauthorized());
    assert!(heads.recv().await.is_some());
}

#[test]
fn files_that_are_refused_leave_those_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let (token, ca) = (dir.path().join("token"), dir.path().join("ca.crt"));
    write(&token, FIRST);
    write(&ca, &Authority::new().pem);
    let mut secrets = Secrets::read(token.clone(), Some(ca.clone())).unwrap();
    let metrics = OperatorMetrics::new();
    metrics.secrets_current.set(1);
    write(&token, SECOND);
    write(&ca, "no certificate at all");
    secrets.look(false, &metrics);
    assert!(secrets.token.is(FIRST), "both or neither");
    assert_eq!(metrics.secrets_current.value(), 0);
    write(&ca, &Authority::new().pem);
    secrets.look(false, &metrics);
    assert!(secrets.token.is(SECOND));
    assert_eq!(metrics.secrets_current.value(), 1);

    for bad in ["", "short"] {
        write(&token, bad);
        assert!(Secrets::read(token.clone(), None).is_err());
    }
    write(&token, FIRST);
    std::fs::set_permissions(&token, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(Secrets::read(token, None).is_err(), "others may read it");
}
