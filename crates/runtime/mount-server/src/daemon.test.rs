use std::sync::atomic::Ordering;

use super::*;
use crate::client::{Client, Stopped, probe};
use crate::fake_s3::FakeS3;
use crate::protocol::StoreSpec;
use crate::test_nfs::Nfs;

struct Running {
    runtime: tokio::runtime::Runtime,
    shutdown: CancellationToken,
    client: Client,
}

/// The operation of every start but a later one's.
const OPERATION: &str = "op-1";

/// A stop by the operation of [`start_of`]'s starts.
fn stop(client: &Client, name: &str) -> Result<Stopped> {
    client.stop(&session(name), OPERATION, within(10))
}

fn within(secs: u64) -> std::time::Instant {
    std::time::Instant::now() + Duration::from_secs(secs)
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
        operation: OPERATION.into(),
        store: StoreSpec {
            endpoint: s3.endpoint(),
            region: None,
            product: None,
            bucket: "vol".into(),
            prefix: "p/".into(),
        },
        read_only: false,
        exclusive: false,
        cache_max_bytes: Some(1 << 20),
        file_mode: None,
        keep_attributes: None,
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

/// A caller that gave up a start asks what became of it. While the daemon is still at it the
/// answer is neither "nothing" nor a port, and a stop then ends what it made.
#[test]
fn a_start_whose_caller_gave_up_is_told_apart_and_ended_by_a_stop() {
    let s3 = FakeS3::start("vol", "AKDAEMONSLOW");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    s3.first_byte_ms.store(1_500, Ordering::SeqCst);
    let start = start_of(&s3, "prov-slow");
    assert!(
        daemon
            .client
            .start(start, Duration::from_millis(300))
            .is_err()
    );
    let name = session("prov-slow");
    assert_eq!(daemon.client.status(&name).unwrap(), SessionState::Changing);
    assert_eq!(stop(&daemon.client, "prov-slow").unwrap(), Stopped::Sent(0));
    assert_eq!(daemon.client.status(&name).unwrap(), SessionState::Absent);
    assert!(!dir.path().join("sessions/prov-slow.json").exists());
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
    assert_eq!(stop(&daemon.client, "prov-c").unwrap(), Stopped::Sent(1));
    assert_eq!(s3.get("p/note.txt").unwrap(), b"to the store at the stop");
    assert!(!dir.path().join("sessions/prov-c.json").exists());
    assert!(!dir.path().join("cache/prov-c").exists());
    assert_eq!(
        daemon.client.status(&session("prov-c")).unwrap(),
        SessionState::Absent
    );
    assert!(!probe(port, Duration::from_millis(500)));
    // A stop again finds nothing to do.
    assert_eq!(stop(&daemon.client, "prov-c").unwrap(), Stopped::Sent(0));
    daemon.shutdown.cancel();
}

/// One process serves the volumes of every tenant of the node: the end of one is its own.
#[test]
fn a_stop_ends_its_own_session_and_the_others_serve_on() {
    let s3 = FakeS3::start("vol", "AKNEIGHBOR");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let mut other = start_of(&s3, "prov-two");
    other.store.prefix = "q/".into();
    let start = |of| daemon.client.start(of, Duration::from_secs(10)).unwrap().0;
    let (one, two) = (start(start_of(&s3, "prov-one")), start(other));
    let mut writers = [one, two].map(Nfs::connect);
    let files: Vec<_> = writers
        .iter_mut()
        .map(|nfs| {
            let root = nfs.mount_root();
            let file = nfs.create(&root, "a.txt").unwrap();
            nfs.write(&file, 0, b"first").unwrap();
            file
        })
        .collect();
    assert_eq!(stop(&daemon.client, "prov-one").unwrap(), Stopped::Sent(1));
    assert_eq!(s3.get("p/a.txt").unwrap(), b"first");
    assert_eq!(s3.get("q/a.txt"), None, "the other's write waits its time");
    // The connection of the other lives, and so does what it was not asked to send yet.
    writers[1].write(&files[1], 5, b" and second").unwrap();
    assert!(!probe(one, Duration::from_millis(500)));
    assert!(probe(two, Duration::from_millis(500)));
    assert_eq!(stop(&daemon.client, "prov-two").unwrap(), Stopped::Sent(1));
    assert_eq!(s3.get("q/a.txt").unwrap(), b"first and second");
    daemon.shutdown.cancel();
}

#[test]
fn a_flush_sends_every_write_and_the_server_serves_on() {
    let s3 = FakeS3::start("vol", "AKFLUSH");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let flush = || daemon.client.flush(&session("prov-f"), within(10)).unwrap();
    assert_eq!(flush(), 0, "a session nobody knows owes nothing");
    let (port, _) = daemon
        .client
        .start(start_of(&s3, "prov-f"), Duration::from_secs(10))
        .unwrap();
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, "a.txt").unwrap();
    nfs.write(&file, 0, b"one").unwrap();
    assert_eq!(flush(), 0);
    assert_eq!(s3.get("p/a.txt").unwrap(), b"one");
    // The same connection writes on; what the store does not take stays owed.
    nfs.write(&file, 3, b" two").unwrap();
    s3.down.store(true, Ordering::SeqCst);
    assert_eq!(flush(), 1);
    let owing = daemon.client.owing().unwrap();
    assert_eq!((owing.changes, owing.bytes), (1, 7));
    s3.down.store(false, Ordering::SeqCst);
    assert_eq!(flush(), 0);
    assert_eq!(daemon.client.owing(), Some(Owing::default()));
    assert_eq!(s3.get("p/a.txt").unwrap(), b"one two");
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
    let error = stop(&daemon.client, "prov-d").unwrap_err();
    assert_eq!(error.fault(), Fault::Host, "{error}");
    assert_eq!(
        daemon.client.status(&session("prov-d")).unwrap(),
        SessionState::Stopped { pending: 1 }
    );
    s3.down.store(false, Ordering::SeqCst);
    assert_eq!(stop(&daemon.client, "prov-d").unwrap(), Stopped::Sent(1));
    assert_eq!(s3.get("p/late.txt").unwrap(), b"late");
    daemon.shutdown.cancel();
}

#[test]
fn a_stop_of_an_earlier_start_ends_nothing() {
    let s3 = FakeS3::start("vol", "AKDAEMON6");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let client = &daemon.client;
    client
        .start(start_of(&s3, "prov-f"), Duration::from_secs(10))
        .unwrap();
    assert_eq!(stop(client, "prov-f").unwrap(), Stopped::Sent(0));
    // The same volume, mounted again by the same sandbox: the session has the same name.
    let mut later = start_of(&s3, "prov-f");
    later.operation = "op-2".into();
    let (port, _) = client.start(later, Duration::from_secs(10)).unwrap();
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, "later.txt").unwrap();
    nfs.write(&file, 0, b"of the later mount").unwrap();
    let error = stop(client, "prov-f").unwrap_err();
    assert!(error.to_string().contains("a later start"), "{error}");
    assert_eq!(
        nfs.read(&file, 0, 100).unwrap(),
        b"of the later mount",
        "the later mount still serves what it holds"
    );
    // A start whose answer was lost, sent again under another operation, is ended by either.
    let mut again = start_of(&s3, "prov-f");
    again.operation = "op-3".into();
    assert_eq!(
        client.start(again, Duration::from_secs(10)).unwrap().0,
        port
    );
    assert_eq!(
        client.stop(&session("prov-f"), "op-2", within(10)).unwrap(),
        Stopped::Sent(1)
    );
    assert_eq!(s3.get("p/later.txt").unwrap(), b"of the later mount");
    daemon.shutdown.cancel();
}

#[test]
fn a_stop_ends_by_its_deadline_and_the_daemon_goes_on_with_it() {
    let s3 = FakeS3::start("vol", "AKDAEMON7");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let client = &daemon.client;
    let (port, _) = client
        .start(start_of(&s3, "prov-g"), Duration::from_secs(10))
        .unwrap();
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, "slow.txt").unwrap();
    nfs.write(&file, 0, b"slow").unwrap();
    s3.first_byte_ms.store(1_500, Ordering::SeqCst);
    let asked = std::time::Instant::now();
    let bound = asked + Duration::from_millis(300);
    assert!(client.stop(&session("prov-g"), OPERATION, bound).is_err());
    assert!(
        asked.elapsed() < Duration::from_millis(1_200),
        "the call ended {:?} after it began",
        asked.elapsed()
    );
    // The next stop waits for the first one and finds nothing left.
    assert_eq!(stop(client, "prov-g").unwrap(), Stopped::Sent(0));
    assert_eq!(s3.get("p/slow.txt").unwrap(), b"slow");
    daemon.shutdown.cancel();
}

#[test]
fn a_stop_whose_changes_the_store_refuses_says_whose_the_fault_is() {
    let s3 = FakeS3::start("vol", "AKDAEMON8");
    let dir = tempfile::tempdir().unwrap();
    let daemon = run_daemon(dir.path());
    let client = &daemon.client;
    let (port, _) = client
        .start(start_of(&s3, "prov-h"), Duration::from_secs(10))
        .unwrap();
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, "kept.txt").unwrap();
    nfs.write(&file, 0, b"kept").unwrap();
    s3.revoked.store(true, Ordering::SeqCst);
    let error = stop(client, "prov-h").unwrap_err();
    assert_eq!(error.fault(), Fault::Request, "{error}");
    assert_eq!(
        client.status(&session("prov-h")).unwrap(),
        SessionState::Stopped { pending: 1 },
        "the change stays on the disk"
    );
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
    let file = {
        let mut nfs = Nfs::connect(port);
        let root = nfs.mount_root();
        let file = nfs.create(&root, "survivor.txt").unwrap();
        nfs.write(&file, 0, b"held when the daemon died").unwrap();
        file
    };
    // The daemon dies: no shutdown, no upload.
    drop(first.runtime);
    assert_eq!(s3.get("p/survivor.txt"), None);

    let second = run_daemon(dir.path());
    assert_eq!(
        second.client.status(&session("prov-e")).unwrap(),
        SessionState::Stopped { pending: 1 }
    );
    // A stop cannot send what it owes without the credential.
    assert_eq!(stop(&second.client, "prov-e").unwrap(), Stopped::Owes(1));
    // The node's next acquire starts it again: the cache is adopted, on the same port.
    let (again, adopted) = second
        .client
        .start(start_of(&s3, "prov-e"), Duration::from_secs(10))
        .unwrap();
    assert!(adopted);
    assert_eq!(again, port);
    let mut nfs = Nfs::connect(again);
    // A client that has the file open goes on with the handle it holds.
    assert_eq!(
        nfs.read(&file, 0, 100).unwrap(),
        b"held when the daemon died"
    );
    let root = nfs.mount_root();
    assert_eq!(nfs.lookup(&root, "survivor.txt").unwrap(), file);
    assert_eq!(stop(&second.client, "prov-e").unwrap(), Stopped::Sent(1));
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
fn a_daemon_is_idle_while_it_serves_no_session_whatever_its_node_asks_of_it() {
    let s3 = FakeS3::start("vol", "AKIDLE");
    let dir = tempfile::tempdir().unwrap();
    let daemon = Daemon::open(dir.path()).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let ask = |request| runtime.block_on(daemon.answer(request));
    let begun = daemon.calls.lock().1;
    ask(Request::Stats);
    assert_eq!(daemon.calls.lock().1, begun, "the figures are no use of it");
    assert!(daemon.is_idle(Duration::ZERO) && !daemon.is_idle(IDLE_END));
    ask(Request::Hello);
    assert!(daemon.calls.lock().1 > begun);
    let started = ask(Request::Start(start_of(&s3, "prov-i")));
    assert!(matches!(started, Response::Started { .. }), "{started:?}");
    assert!(!daemon.is_idle(Duration::ZERO));
    let stopped = ask(Request::Stop {
        session: session("prov-i"),
        operation: OPERATION.into(),
    });
    assert!(matches!(stopped, Response::Stopped { .. }), "{stopped:?}");
    assert!(daemon.is_idle(Duration::ZERO));
    let at_work = AtWork::begin(&daemon.calls);
    assert!(!daemon.is_idle(Duration::ZERO));
    drop(at_work);
    assert!(daemon.is_idle(Duration::ZERO));
}

#[test]
fn a_long_log_begins_again_and_who_writes_it_writes_on() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.log");
    begin_log_again(&path, 4).unwrap();
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .unwrap();
    log.write_all(b"four").unwrap();
    begin_log_again(&path, 4).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"four");
    log.write_all(b" and more").unwrap();
    begin_log_again(&path, 4).unwrap();
    log.write_all(b"next").unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"next");
    let before = std::fs::read(dir.path().join("daemon.log.1")).unwrap();
    assert_eq!(before, b"four and more");
}

#[test]
fn a_client_with_no_daemon_and_no_binary_fails_and_reports_nothing_running() {
    let dir = tempfile::tempdir().unwrap();
    let client = Client::new(dir.path().join("ms"), "/nonexistent/agentrund");
    assert!(client.hello().is_err() && client.owing().is_none());
    assert!(!client.is_away(), "nobody asked for a daemon yet");
    assert!(client.ensure().is_err());
    assert!(client.is_away());
    assert_eq!(
        client.status(&session("prov-x")).unwrap(),
        SessionState::Absent
    );
}
