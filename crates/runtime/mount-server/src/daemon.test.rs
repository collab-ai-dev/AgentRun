use std::sync::atomic::Ordering;

use super::*;
use crate::client::{Client, probe};
use crate::fake_s3::FakeS3;
use crate::protocol::StoreSpec;
use crate::test_nfs::Nfs;

struct Running {
    runtime: tokio::runtime::Runtime,
    shutdown: CancellationToken,
    client: Client,
}

fn run_daemon(dir: &Path) -> Running {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let daemon = Arc::new(Daemon::open(dir).unwrap());
    let shutdown = CancellationToken::new();
    runtime.spawn(Arc::clone(&daemon).serve(shutdown.clone()));
    // No binary: a daemon that does not answer is an error, never a spawn of something else.
    let client = Client::new(dir, "/nonexistent/agentrund");
    for _ in 0..200 {
        if client.hello().is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Running {
        runtime,
        shutdown,
        client,
    }
}

fn start_of(s3: &FakeS3, session: &str) -> StartSession {
    StartSession {
        session: SessionName::parse(session).unwrap(),
        store: StoreSpec {
            endpoint: s3.endpoint(),
            region: None,
            product: None,
            bucket: "vol".into(),
            prefix: "p/".into(),
        },
        read_only: false,
        cache_max_bytes: Some(1 << 20),
        credential: Some(Secret::new(s3.credential())),
    }
}

fn session(name: &str) -> SessionName {
    SessionName::parse(name).unwrap()
}

#[test]
fn a_start_is_idempotent_and_its_manifest_names_no_credential() {
    let s3 = FakeS3::start("vol", "AKDAEMON1");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let client = &daemon.client;
    let (port, adopted) = client
        .start(start_of(&s3, "prov-a"), Duration::from_secs(10))
        .unwrap();
    assert!(!adopted);
    assert!(probe(port, Duration::from_secs(2)));
    assert_eq!(
        client.status(&session("prov-a")).unwrap(),
        SessionState::Running { port }
    );
    // Again: the same server.
    let (again, _) = client
        .start(start_of(&s3, "prov-a"), Duration::from_secs(10))
        .unwrap();
    assert_eq!(again, port);
    // Another store under the same session is a conflict.
    let mut other = start_of(&s3, "prov-a");
    other.store.prefix = "q/".into();
    assert!(client.start(other, Duration::from_secs(10)).is_err());
    let manifest = std::fs::read_to_string(dir.path().join("sessions/prov-a.json")).unwrap();
    assert!(manifest.contains(&format!("\"port\": {port}")));
    assert!(!manifest.contains("AKDAEMON1") && !manifest.contains("fake-secret"));
    assert_eq!(
        client.status(&session("prov-zz")).unwrap(),
        SessionState::Absent
    );
    assert!(s3.refused.load(Ordering::SeqCst) == 0);
    daemon.shutdown.cancel();
}

#[test]
fn a_refused_credential_is_never_echoed() {
    let s3 = FakeS3::start("vol", "AKDAEMON2");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let mut start = start_of(&s3, "prov-b");
    start.credential = Some(Secret::new(
        "access_key_id=AKWRONGWRONG\nsecret_access_key=very-secret-value\n",
    ));
    let error = daemon
        .client
        .start(start, Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(error.fault(), Fault::Request, "{error}");
    let error = error.to_string();
    assert!(
        !error.contains("AKWRONGWRONG") && !error.contains("very-secret-value"),
        "{error}"
    );
    assert!(
        s3.refused.load(Ordering::SeqCst) > 0,
        "the store saw the wrong key"
    );
    assert_eq!(
        daemon.client.status(&session("prov-b")).unwrap(),
        SessionState::Absent
    );
    let mut none = start_of(&s3, "prov-b");
    none.credential = None;
    assert!(daemon.client.start(none, Duration::from_secs(10)).is_err());
    daemon.shutdown.cancel();
}

#[test]
fn a_stop_sends_every_write_then_forgets_the_session() {
    let s3 = FakeS3::start("vol", "AKDAEMON3");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let (port, _) = daemon
        .client
        .start(start_of(&s3, "prov-c"), Duration::from_secs(10))
        .unwrap();
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, "note.txt").unwrap();
    nfs.write(&file, 0, b"to the store at the stop").unwrap();
    assert_eq!(s3.get("p/note.txt"), None, "a write waits its quiet spell");
    let uploaded = daemon.client.stop(&session("prov-c")).unwrap();
    assert_eq!(uploaded, 1);
    assert_eq!(s3.get("p/note.txt").unwrap(), b"to the store at the stop");
    assert!(!dir.path().join("sessions/prov-c.json").exists());
    assert!(!dir.path().join("cache/prov-c").exists());
    assert_eq!(
        daemon.client.status(&session("prov-c")).unwrap(),
        SessionState::Absent
    );
    assert!(!probe(port, Duration::from_millis(500)));
    // A stop again finds nothing to do.
    assert_eq!(daemon.client.stop(&session("prov-c")).unwrap(), 0);
    daemon.shutdown.cancel();
}

#[test]
fn a_stop_that_cannot_upload_holds_the_session_for_the_next_stop() {
    let s3 = FakeS3::start("vol", "AKDAEMON4");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let (port, _) = daemon
        .client
        .start(start_of(&s3, "prov-d"), Duration::from_secs(10))
        .unwrap();
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, "late.txt").unwrap();
    nfs.write(&file, 0, b"late").unwrap();
    s3.down.store(true, Ordering::SeqCst);
    assert!(daemon.client.stop(&session("prov-d")).is_err());
    assert_eq!(
        daemon.client.status(&session("prov-d")).unwrap(),
        SessionState::Stopped { pending: 1 }
    );
    s3.down.store(false, Ordering::SeqCst);
    assert_eq!(daemon.client.stop(&session("prov-d")).unwrap(), 1);
    assert_eq!(s3.get("p/late.txt").unwrap(), b"late");
    daemon.shutdown.cancel();
}

#[test]
fn a_daemon_that_died_leaves_its_sessions_for_the_next_one_to_adopt() {
    let s3 = FakeS3::start("vol", "AKDAEMON5");
    let dir = tempfile::tempdir().unwrap();
    let first = run_daemon(dir.path());
    let (port, _) = first
        .client
        .start(start_of(&s3, "prov-e"), Duration::from_secs(10))
        .unwrap();
    {
        let mut nfs = Nfs::connect(port);
        let root = nfs.mount_root();
        let file = nfs.create(&root, "survivor.txt").unwrap();
        nfs.write(&file, 0, b"held when the daemon died").unwrap();
    }
    // The daemon dies: no shutdown, no upload.
    drop(first.runtime);
    assert_eq!(s3.get("p/survivor.txt"), None);

    let second = run_daemon(dir.path());
    assert_eq!(
        second.client.status(&session("prov-e")).unwrap(),
        SessionState::Stopped { pending: 1 }
    );
    // A stop cannot send what it owes without the credential.
    assert!(second.client.stop(&session("prov-e")).is_err());
    // The node's next acquire starts it again: the cache is adopted, on the same port.
    let (again, adopted) = second
        .client
        .start(start_of(&s3, "prov-e"), Duration::from_secs(10))
        .unwrap();
    assert!(adopted);
    assert_eq!(again, port);
    let mut nfs = Nfs::connect(again);
    let root = nfs.mount_root();
    let file = nfs.lookup(&root, "survivor.txt").unwrap();
    assert_eq!(
        nfs.read(&file, 0, 100).unwrap(),
        b"held when the daemon died"
    );
    assert_eq!(second.client.stop(&session("prov-e")).unwrap(), 1);
    assert_eq!(
        s3.get("p/survivor.txt").unwrap(),
        b"held when the daemon died"
    );
    second.shutdown.cancel();
}

#[test]
fn a_second_daemon_of_a_directory_refuses_to_start() {
    let dir = tempfile::tempdir().unwrap();
    let first = Daemon::open(dir.path()).unwrap();
    assert!(Daemon::open(dir.path()).is_err());
    drop(first);
    // Another test's spawn may hold a copy of the lock's descriptor between its fork and exec.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while Daemon::open(dir.path()).is_err() {
        assert!(
            std::time::Instant::now() < deadline,
            "the lock was never given back"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_client_with_no_daemon_and_no_binary_fails_and_reports_nothing_running() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::new(dir.path().join("ms"), "/nonexistent/agentrund");
    assert!(client.hello().is_err());
    assert!(client.ensure().is_err());
    assert_eq!(
        client.status(&session("prov-x")).unwrap(),
        SessionState::Absent
    );
}
