use std::time::Duration;

use super::*;
use crate::service::tests::harness;
use crate::upgrade::Inherited;

#[tokio::test]
async fn a_failed_candidate_is_killed_and_the_process_serves_on() {
    let h = harness();
    let directory = tempfile::tempdir().unwrap();
    let mut inherited = Inherited::default();
    let listeners = Listeners::take_or_bind(
        &mut inherited,
        "127.0.0.1:0".parse().unwrap(),
        &directory.path().join("net.sock"),
    )
    .unwrap();
    let data = listeners.data.local_addr().unwrap();
    let mode = std::fs::metadata(directory.path().join("net.sock")).unwrap();
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(mode.permissions().mode() & 0o777, 0o600);

    let process = Arc::new(NetworkProcess::new(
        Arc::clone(&h.ingress),
        None,
        ListenerTransport::cleartext(),
        PathBuf::from("true"),
        Vec::new(),
    ));
    let (upgrades, receiver) = tokio::sync::mpsc::channel(1);
    let stop = CancellationToken::new();
    let running = tokio::spawn({
        let process = Arc::clone(&process);
        let stop = stop.clone();
        async move { process.run(listeners, inherited, receiver, stop).await }
    });
    upgrades.send(()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !running.is_finished(),
        "a candidate that never answers changes nothing"
    );
    assert!(tokio::net::TcpStream::connect(data).await.is_ok());
    assert!(
        process.guard.try_begin(),
        "the failed upgrade gave its right back"
    );
    process.guard.release();
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(15), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

async fn scrape(address: std::net::SocketAddr) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(b"GET /metrics HTTP/1.1\r\nHost: metrics\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut answer = String::new();
    tokio::time::timeout(Duration::from_secs(20), stream.read_to_string(&mut answer))
        .await
        .unwrap()
        .unwrap();
    answer
}

#[tokio::test]
async fn the_process_serves_its_metrics_on_the_listener_it_binds_or_inherits() {
    static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();
    crate::metrics::register(&REGISTRY);
    let h = harness();
    let directory = tempfile::tempdir().unwrap();
    let mut inherited = Inherited::default();
    let mut listeners = Listeners::take_or_bind(
        &mut inherited,
        "127.0.0.1:0".parse().unwrap(),
        &directory.path().join("net.sock"),
    )
    .unwrap();
    assert!(listeners.metrics.is_none(), "nothing was inherited");
    assert!(
        listeners
            .bind_metrics("127.0.0.1:0".parse().unwrap())
            .unwrap()
    );
    assert!(
        !listeners
            .bind_metrics("127.0.0.1:0".parse().unwrap())
            .unwrap(),
        "a listener held is kept"
    );
    let address = listeners.metrics.as_ref().unwrap().local_addr().unwrap();
    // What a restart's process inherits: the descriptors the unit kept, by name.
    let kept = listeners.duplicate().unwrap();

    let process = Arc::new(
        NetworkProcess::new(
            Arc::clone(&h.ingress),
            None,
            ListenerTransport::cleartext(),
            PathBuf::from("true"),
            Vec::new(),
        )
        .with_metrics(&REGISTRY, MetricsAccess::default()),
    );
    let (_upgrades, receiver) = tokio::sync::mpsc::channel(1);
    let stop = CancellationToken::new();
    let running = tokio::spawn({
        let process = Arc::clone(&process);
        let stop = stop.clone();
        async move { process.run(listeners, inherited, receiver, stop).await }
    });
    let answer = scrape(address).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        answer.contains("# TYPE agentrun_net_sessions_open gauge\n"),
        "{answer}"
    );
    for series in [
        "agentrun_net_session_refusals_total{reason=\"state\"} ",
        "agentrun_net_session_route_waits_total{outcome=\"moved\"} ",
        "agentrun_net_wakes_total{outcome=\"resumed\"} ",
        "agentrun_net_relay_bytes_total{direction=\"up\"} ",
        "agentrun_events_total{event=\"invalid_request_id\"} ",
        "# TYPE agentrun_http_requests_total counter\n",
        "# TYPE agentrun_http_request_duration_seconds histogram\n",
        "agentrun_log_events_dropped_total ",
    ] {
        assert!(answer.contains(series), "{series}: {answer}");
    }
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(15), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();

    // The next process takes the three listeners by name and serves the same address.
    let mut inherited = Inherited::of([
        (DATA_LISTENER, kept.data),
        (CHANNEL_LISTENER, kept.channel),
        (METRICS_LISTENER, kept.metrics.unwrap()),
    ]);
    let mut listeners = Listeners::take_or_bind(
        &mut inherited,
        "127.0.0.1:0".parse().unwrap(),
        &directory.path().join("other.sock"),
    )
    .unwrap();
    assert!(inherited.is_empty());
    assert!(
        !listeners
            .bind_metrics("127.0.0.1:0".parse().unwrap())
            .unwrap(),
        "the inherited listener is the one served"
    );
    assert_eq!(
        listeners.metrics.as_ref().unwrap().local_addr().unwrap(),
        address
    );
    let (_upgrades, receiver) = tokio::sync::mpsc::channel(1);
    let stop = CancellationToken::new();
    let running = tokio::spawn({
        let process = Arc::clone(&process);
        let stop = stop.clone();
        async move { process.run(listeners, inherited, receiver, stop).await }
    });
    let answer = scrape(address).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    stop.cancel();
    tokio::time::timeout(Duration::from_secs(15), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}
