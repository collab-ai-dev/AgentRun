use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_metrics::{Counter, Descriptor};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::oneshot;

use super::*;

static SCRAPES: Counter = Counter::new(Descriptor::new(
    "agentrun_test_scrapes_total",
    "Scrapes the test made.",
));
static REGISTRY: Registry = Registry::new();

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(mut stream: S, path: &str) -> String {
    let request = format!("GET {path} HTTP/1.1\r\nHost: metrics\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    tokio::time::timeout(Duration::from_secs(20), stream.read_to_string(&mut answer))
        .await
        .unwrap()
        .unwrap();
    answer
}

#[tokio::test]
async fn a_listener_bound_before_the_process_serves_the_registry() {
    REGISTRY.register(&SCRAPES);
    let kept = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = kept.local_addr().unwrap();
    // A connection made before the process serves waits in the kept listener's backlog.
    let early = tokio::net::TcpStream::connect(address).await.unwrap();
    let listener = MetricsListener::from_tcp(kept, &MetricsAccess::default(), &REGISTRY).unwrap();
    assert_eq!(listener.local_address(), &MetricsAddress::Tcp(address));
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(listener.serve(async {
        let _ = stopped.await;
    }));
    let answer = exchange(early, "/metrics").await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(answer.contains("agentrun_test_scrapes_total "), "{answer}");
    stop.send(()).unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn a_tcp_listener_serves_the_registry() {
    REGISTRY.register(&SCRAPES);
    SCRAPES.add(3);
    let listener = MetricsListener::bind(
        MetricsAddress::Tcp("127.0.0.1:0".parse().unwrap()),
        &MetricsAccess::default(),
        &REGISTRY,
    )
    .await
    .unwrap();
    let MetricsAddress::Tcp(address) = listener.local_address().clone() else {
        panic!("bound a TCP address");
    };
    assert_ne!(address.port(), 0);
    assert!(
        listener
            .local_address()
            .to_string()
            .starts_with("127.0.0.1:")
    );
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(listener.serve(async {
        let _ = stopped.await;
    }));

    let answer = exchange(
        tokio::net::TcpStream::connect(address).await.unwrap(),
        "/metrics",
    )
    .await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        answer.contains("content-type: text/plain; version=0.0.4; charset=utf-8"),
        "{answer}"
    );
    assert!(
        answer.contains("agentrun_test_scrapes_total 3\n"),
        "{answer}"
    );
    assert!(
        answer.contains("agentrun_metrics_name_conflicts_total 0\n"),
        "{answer}"
    );

    let missing = exchange(
        tokio::net::TcpStream::connect(address).await.unwrap(),
        "/other",
    )
    .await;
    assert!(missing.starts_with("HTTP/1.1 404"), "{missing}");

    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(20), server)
        .await
        .unwrap()
        .unwrap();
}

/// The health of a process answers beside its metrics, and a slow scraper holds no stop.
#[tokio::test]
async fn a_process_adds_its_health_routes() {
    static READY: AtomicBool = AtomicBool::new(false);
    let ready = || match READY.load(Ordering::SeqCst) {
        true => Ok(()),
        false => Err("the store did not answer"),
    };
    static HANGS: AtomicBool = AtomicBool::new(false);
    let live = || match HANGS.load(Ordering::SeqCst) {
        true => Err("a loop hangs"),
        false => Ok(()),
    };
    let any = MetricsAddress::Tcp("127.0.0.1:0".parse().unwrap());
    let listener = MetricsListener::bind(any, &MetricsAccess::default(), &REGISTRY)
        .await
        .unwrap()
        .with_routes(health_router(live, ready));
    let MetricsAddress::Tcp(address) = listener.local_address().clone() else {
        panic!("bound a TCP address");
    };
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(listener.serve(async {
        let _ = stopped.await;
    }));
    let connect = || async { tokio::net::TcpStream::connect(address).await.unwrap() };
    assert!(exchange(connect().await, "/livez").await.ends_with("live"));
    HANGS.store(true, Ordering::SeqCst);
    let dead = exchange(connect().await, "/livez").await;
    assert!(dead.starts_with("HTTP/1.1 503"), "{dead}");
    assert!(dead.ends_with("a loop hangs"), "{dead}");
    let unready = exchange(connect().await, "/readyz").await;
    assert!(unready.starts_with("HTTP/1.1 503"), "{unready}");
    assert!(unready.ends_with("the store did not answer"), "{unready}");
    READY.store(true, Ordering::SeqCst);
    let ready = exchange(connect().await, "/readyz").await;
    assert!(ready.starts_with("HTTP/1.1 200"), "{ready}");
    let metrics = exchange(connect().await, "/metrics").await;
    assert!(metrics.starts_with("HTTP/1.1 200"), "{metrics}");
    let mut half = connect().await;
    half.write_all(b"GET /me").await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    stop.send(()).unwrap();
    let stopping = tokio::time::timeout(Duration::from_secs(9), server);
    stopping.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_port_in_use_is_refused() {
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let error = MetricsListener::bind(
        MetricsAddress::Tcp(taken.local_addr().unwrap()),
        &MetricsAccess::default(),
        &REGISTRY,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, Error::Bind { .. }), "{error:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn a_unix_listener_is_private_and_replaces_a_stale_socket() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metrics.sock");
    // A stale socket from an earlier run.
    drop(std::os::unix::net::UnixListener::bind(&path).unwrap());
    let listener = MetricsListener::bind(
        MetricsAddress::Unix(path.clone()),
        &MetricsAccess::default(),
        &REGISTRY,
    )
    .await
    .unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
    assert!(format!("{listener:?}").contains("metrics.sock"));
    let (stop, stopped) = oneshot::channel::<()>();
    let server = tokio::spawn(listener.serve(async {
        let _ = stopped.await;
    }));
    let answer = exchange(
        tokio::net::UnixStream::connect(&path).await.unwrap(),
        "/metrics",
    )
    .await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        answer.contains("agentrun_metrics_name_conflicts_total"),
        "{answer}"
    );
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(20), server)
        .await
        .unwrap()
        .unwrap();

    // Another kind of file at the path is never replaced.
    let file = dir.path().join("not-a-socket");
    std::fs::write(&file, b"keep me").unwrap();
    let error = MetricsListener::bind(
        MetricsAddress::Unix(file.clone()),
        &MetricsAccess::default(),
        &REGISTRY,
    )
    .await
    .unwrap_err();
    assert!(matches!(error, Error::NotASocket { .. }), "{error:?}");
    assert_eq!(std::fs::read(&file).unwrap(), b"keep me");
}

#[tokio::test]
async fn the_router_merges_into_a_process_listener() {
    let response = render_metrics(&REGISTRY).await;
    assert_eq!(response.status(), StatusCode::OK);
    let _router: Router = metrics_router(&REGISTRY).merge(Router::new());
}
