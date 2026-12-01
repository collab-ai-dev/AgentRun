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
