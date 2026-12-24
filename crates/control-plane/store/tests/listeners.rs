#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The store's listeners: who reaches the store API over which transport, and what a probe sees.

mod support;

use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use agentrun_cp_store::metrics::{Hop, METRICS};
use agentrun_cp_store::serve::ListenFlags;
use agentrun_tls::{ConnectorSettings, HopIdentity, IdentityFiles, ListenerMode, PooledConnector};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::serve::Listener;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair, SanType};
use support::*;

/// The metrics are the process's: a test that reads one runs beside no other.
static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A CA of its own.
struct Ca {
    pem: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Ca {
    fn new() -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let key = KeyPair::generate().unwrap();
        let pem = params.self_signed(&key).unwrap().pem();
        Ca {
            pem,
            issuer: Issuer::new(params, key),
        }
    }

    /// The files of a certificate for 127.0.0.1 under `dir`.
    fn issue(&self, dir: &Path) -> IdentityFiles {
        let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        let address = SanType::IpAddress("127.0.0.1".parse().unwrap());
        params.subject_alt_names.push(address);
        let key = KeyPair::generate().unwrap();
        let leaf = params.signed_by(&key, &self.issuer).unwrap();
        let write = |name: &str, text: &str| {
            use std::os::unix::fs::PermissionsExt;
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            path
        };
        IdentityFiles {
            certificate: write("tls.crt", &leaf.pem()),
            key: write("tls.key", &key.serialize_pem()),
            ca: write("ca.crt", &self.pem),
        }
    }
}

fn flags(transport: ListenerMode, files: Option<&IdentityFiles>) -> ListenFlags {
    ListenFlags {
        listen: "127.0.0.1:0".parse().unwrap(),
        transport,
        health_listen: None,
        lame_duck_secs: 5,
        max_connections: 2,
        tls_cert: files.map(|f| f.certificate.clone()),
        tls_key: files.map(|f| f.key.clone()),
        tls_ca: files.map(|f| f.ca.clone()),
    }
}

/// Serves the harness's store over `flags`.
async fn serve(h: &Harness, flags: &ListenFlags) -> (SocketAddr, Option<HopIdentity>) {
    let identity = flags.check().unwrap();
    let listener = flags.bind(identity.clone()).await.unwrap();
    let address = listener.local_addr().unwrap().address;
    let app = h.app.clone();
    let served = flags.clone();
    tokio::spawn(async move { served.serve(listener, app, std::future::pending()).await });
    (address, identity)
}

fn dialer(files: &IdentityFiles) -> PooledConnector<Body> {
    let settings = ConnectorSettings {
        connect_timeout: Duration::from_secs(5),
        ..ConnectorSettings::default()
    };
    PooledConnector::new(HopIdentity::load(files).unwrap(), settings)
}

async fn snapshot(
    over: &PooledConnector<Body>,
    address: SocketAddr,
    token: Option<&str>,
) -> Result<StatusCode, String> {
    let mut request =
        Request::builder().uri(format!("https://{address}/internal/v1/nodes/snapshot"));
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request.body(Body::empty()).unwrap();
    let answered = over.request(request).await.map_err(|e| e.to_string())?;
    Ok(answered.status())
}

#[tokio::test]
async fn a_caller_shows_a_certificate_of_the_cell_and_then_its_role() {
    let _alone = ALONE.lock().await;
    let (ca, other) = (Ca::new(), Ca::new());
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let own = ca.issue(dirs[0].path());
    let caller = ca.issue(dirs[1].path());
    let mut foreign = other.issue(dirs[2].path());
    // The stranger trusts the cell's CA and is not of it.
    foreign.ca = own.ca.clone();
    let h = Harness::new();
    let (address, _) = serve(&h, &flags(ListenerMode::Tls, Some(&own))).await;
    let over = dialer(&caller);
    assert_eq!(snapshot(&over, address, Some(API)).await.unwrap(), 200);
    assert_eq!(snapshot(&over, address, None).await.unwrap(), 401);
    assert!(
        snapshot(&dialer(&foreign), address, Some(API))
            .await
            .is_err()
    );
    // Cleartext, and so a caller without any certificate, gets no answer.
    assert!(cleartext(address).await.is_err());
}

#[tokio::test]
async fn a_permissive_port_serves_both_and_counts_the_callers_left_on_cleartext() {
    let _alone = ALONE.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let files = Ca::new().issue(dir.path());
    let h = Harness::new();
    let (address, _) = serve(&h, &flags(ListenerMode::Permissive, Some(&files))).await;
    let left = || METRICS.connections_total.get(Hop::Cleartext);
    let before = left();
    assert_eq!(
        snapshot(&dialer(&files), address, Some(API)).await.unwrap(),
        200
    );
    assert_eq!(left(), before);
    assert_eq!(
        cleartext(address).await.unwrap(),
        "HTTP/1.1 401 Unauthorized"
    );
    assert_eq!(left(), before + 1);
}

#[tokio::test]
async fn a_rotated_certificate_reaches_new_connections_and_ends_no_call() {
    let _alone = ALONE.lock().await;
    let (ca, dir) = (Ca::new(), tempfile::tempdir().unwrap());
    let files = ca.issue(dir.path());
    let h = Harness::new();
    let (address, identity) = serve(&h, &flags(ListenerMode::Tls, Some(&files))).await;
    let identity = identity.unwrap();
    let held = dialer(&files);
    assert_eq!(snapshot(&held, address, Some(API)).await.unwrap(), 200);
    let old = identity.certificate();
    ca.issue(dir.path());
    identity.reload().unwrap();
    assert_ne!(identity.certificate(), old);
    assert_eq!(snapshot(&held, address, Some(API)).await.unwrap(), 200);
    let fresh = snapshot(&dialer(&files), address, Some(API)).await;
    assert_eq!(fresh.unwrap(), 200);
    // Files that do not load leave what is served.
    std::fs::write(&files.certificate, "not a certificate").unwrap();
    assert!(identity.reload().is_err());
    assert_eq!(snapshot(&held, address, Some(API)).await.unwrap(), 200);
}

/// The status line one cleartext request is answered with.
async fn cleartext(address: SocketAddr) -> std::io::Result<String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(address).await?;
    let request =
        "GET /internal/v1/nodes/snapshot HTTP/1.1\r\nhost: s\r\nconnection: close\r\n\r\n";
    stream.write_all(request.as_bytes()).await?;
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await?;
    let text = String::from_utf8_lossy(&answer).into_owned();
    match text.lines().next() {
        Some(line) if line.starts_with("HTTP/") => Ok(line.to_owned()),
        _ => Err(std::io::ErrorKind::ConnectionAborted.into()),
    }
}

#[tokio::test]
async fn the_probe_port_answers_the_probes_and_nothing_of_the_store() {
    let _alone = ALONE.lock().await;
    use tower::ServiceExt;
    let h = Harness::new();
    for (path, status) in [
        ("/healthz", 200),
        ("/readyz", 503),
        ("/internal/v1/nodes/snapshot", 404),
    ] {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        let app = agentrun_cp_store::http::probes(&h.store);
        assert_eq!(
            app.oneshot(request).await.unwrap().status(),
            status,
            "{path}"
        );
    }
}

#[test]
fn the_store_is_not_started_in_cleartext_off_its_host() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_agentrun-store"));
    for role in ["api-server", "admin-worker", "collector", "scraper"] {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.path().join(role);
        std::fs::write(&path, format!("{role}-{}", "0".repeat(40))).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        command.arg(format!("--{role}-token-file")).arg(path);
    }
    let database = dir.path().join("store.db");
    command.args(["--check", "--backend", "sqlite", "--sqlite-path"]);
    command.arg(database);
    let local = command.output().unwrap();
    let said = |o: &std::process::Output| String::from_utf8_lossy(&o.stderr).into_owned();
    assert!(local.status.success(), "{}", said(&local));
    command.args(["--listen", "0.0.0.0:0"]);
    let refused = command.output().unwrap();
    assert!(!refused.status.success());
    let text = said(&refused);
    assert!(text.contains("--transport"), "{text}");
    command.args(["--transport", "trusted-proxy"]);
    assert!(command.output().unwrap().status.success());
    // A pod's init container copies its secrets with no other flag.
    let (from, into) = (dir.path().join("mounted"), dir.path().join("own"));
    std::fs::create_dir(&from).unwrap();
    std::fs::create_dir(&into).unwrap();
    std::fs::write(from.join("scraper.token"), "a token").unwrap();
    let mut install = Command::new(env!("CARGO_BIN_EXE_agentrun-store"));
    install.arg("--install-secrets").arg(&from);
    let done = install.arg("--into").arg(&into).output().unwrap();
    assert!(done.status.success(), "{}", said(&done));
    assert!(into.join("scraper.token").is_file());
}

/// Sends one byte of a head after another, a quarter of a second apart; how long until the store
/// closes.
async fn drip(address: SocketAddr) -> Duration {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let began = tokio::time::Instant::now();
    let stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let (mut reads, mut writes) = stream.into_split();
    let writing = tokio::spawn(async move {
        for byte in "GET /healthz HTTP/1.1\r\nx-slow: "
            .bytes()
            .chain(std::iter::repeat(b'a'))
        {
            if writes.write_all(&[byte]).await.is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });
    let mut answer = Vec::new();
    let _ = reads.read_to_end(&mut answer).await;
    assert_eq!(answer, b"");
    writing.abort();
    began.elapsed()
}

#[tokio::test]
async fn a_head_that_never_ends_holds_its_place_for_ten_seconds() {
    let _alone = ALONE.lock().await;
    let h = Harness::new();
    let flags = flags(ListenerMode::LoopbackCleartext, None);
    let (address, _) = serve(&h, &flags).await;
    let slow = tokio::spawn(drip(address));
    // A connection that says nothing at all is no better.
    let silent = tokio::net::TcpStream::connect(address).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    // Both places are taken: the next caller waits for one of them, and is served then.
    let waiting = tokio::spawn(async move { is_healthy(address).await });
    let took = slow.await.unwrap();
    let bounds = Duration::from_secs(9)..Duration::from_secs(14);
    assert!(bounds.contains(&took), "{took:?}");
    assert!(waiting.await.unwrap());
    drop(silent);
}

/// Whether `/healthz` answers 200 over a connection of its own.
async fn is_healthy(address: SocketAddr) -> bool {
    asked(address, "/healthz").await == Some(200)
}

/// The status of a probe's answer, over a connection of its own; none where nothing is accepted.
async fn asked(address: SocketAddr, path: &str) -> Option<u16> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(address).await.ok()?;
    let ask = format!("GET {path} HTTP/1.1\r\nhost: store\r\nconnection: close\r\n\r\n");
    stream.write_all(ask.as_bytes()).await.ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.ok()?;
    answer.strip_prefix("HTTP/1.1 ")?.get(..3)?.parse().ok()
}

/// The process itself, told to stop: it is not ready at once, serves on for its lame duck, and
/// accepts nothing afterwards.
#[tokio::test]
async fn a_stopping_store_serves_on_until_its_balancer_has_seen_it() {
    let dir = tempfile::tempdir().unwrap();
    let free = || {
        let bound = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        bound.local_addr().unwrap()
    };
    let (api, health) = (free(), free());
    let mut command = tokio::process::Command::new(env!("CARGO_BIN_EXE_agentrun-store"));
    for role in ["api-server", "admin-worker", "collector", "scraper"] {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.path().join(role);
        std::fs::write(&path, format!("{role}-{}", "0".repeat(40))).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        command.arg(format!("--{role}-token-file")).arg(path);
    }
    command.args(["--backend", "sqlite", "--sqlite-path"]);
    command.arg(dir.path().join("store.db"));
    command.arg(format!("--listen={api}"));
    command.arg(format!("--health-listen={health}"));
    command.arg("--lame-duck-secs=2").kill_on_drop(true);
    let mut store = command.spawn().unwrap();
    let pid = store.id().unwrap().to_string();
    let send = |signal: &str| {
        let sent = Command::new("kill").args([signal, &pid]).status().unwrap();
        assert!(sent.success());
    };
    let until = async |what: &str, status: Option<u16>| {
        for _ in 0..400 {
            if asked(health, "/readyz").await == status {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("{what}");
    };
    until("never ready", Some(200)).await;
    send("-HUP");
    assert!(is_healthy(health).await);

    send("-TERM");
    let told = std::time::Instant::now();
    until("ready while it stops", Some(503)).await;
    assert!(is_healthy(health).await);
    assert_eq!(asked(api, "/healthz").await, Some(200), "it serves on");
    let ended = tokio::time::timeout(Duration::from_secs(20), store.wait()).await;
    assert!(ended.unwrap().unwrap().success());
    let took = told.elapsed();
    assert!(took >= Duration::from_secs(2), "{took:?}");
    assert_eq!(asked(api, "/healthz").await, None);
}
