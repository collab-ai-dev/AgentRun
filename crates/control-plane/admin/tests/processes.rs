//! Real admin workers beside each other over one store: processes that end, hang and are killed.
//! The store is the real one, served in this process; there is no node, no API server and no Redis.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_cp_store::backend::sqlite::SqliteDatabase;
use agentrun_cp_store::backend::{Access, Database, Lock, SystemClock, Value};
use agentrun_cp_store::http::{AppState, Tokens, router};
use agentrun_cp_store::schema::Table;
use agentrun_cp_store::{CallBounds, Store};
use agentrun_metrics::Registry;

const ADMIN: &str = "admin-worker-token-0123456789";

static REGISTRY: Registry = Registry::new();

/// A cell's store, and what its workers are started with.
struct Cell {
    dir: tempfile::TempDir,
    store: Store,
    url: String,
    lease_secs: u64,
}

impl Cell {
    async fn new(lease_secs: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        // The leases here are seconds, and a commit to a busy disk can wait as long as that.
        let db = SqliteDatabase::open_in_memory(Arc::new(SystemClock)).unwrap();
        let store = Store::new(Database::Sqlite(db), CallBounds::default());
        let other = |role: &str| format!("{role}-token-0123456789");
        let tokens = Tokens::new(
            other("api-server"),
            ADMIN.to_owned(),
            other("collector"),
            other("scraper"),
        );
        let app = router(AppState {
            store: store.clone(),
            tokens: Arc::new(tokens.unwrap()),
            registry: &REGISTRY,
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        put(dir.path(), "store.token", ADMIN);
        put(dir.path(), "nodes.tokens", "node-a=node-a-control-token\n");
        Cell {
            dir,
            store,
            url,
            lease_secs,
        }
    }

    fn worker(&self, id: &str) -> Worker {
        // The port is free again once the listener is dropped.
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let metrics = free.local_addr().unwrap();
        drop(free);
        let at = |name: &str| self.dir.path().join(name).display().to_string();
        let child = Command::new(env!("CARGO_BIN_EXE_agentrun-admin"))
            .args([
                format!("--worker-id={id}"),
                format!("--store-url={}", self.url),
                format!("--store-token-file={}", at("store.token")),
                format!("--node-control-token-file={}", at("nodes.tokens")),
                format!("--lease-ttl-secs={}", self.lease_secs),
                "--interval-secs=1".to_owned(),
                "--call-timeout-secs=2".to_owned(),
                format!("--metrics-listen={metrics}"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Worker { child, metrics }
    }

    /// Who holds the tenure, or held it last, and under which fence.
    fn tenure(&self) -> (String, i64) {
        let read = self.store.call_blocking(Access::Read, &|tx| {
            let row = tx.get(Table::Tenures, &[Value::text("default")], Lock::None)?;
            row.map(|row| Ok((row.text("holder")?.to_owned(), row.int("fence")?)))
                .transpose()
        });
        read.unwrap().unwrap_or_default()
    }

    /// Waits until `holder` has the tenure under `fence`; answers how long that took.
    async fn held_by(&self, holder: &str, fence: i64, within: Duration) -> Duration {
        let what = format!("{holder} holds the tenure under fence {fence}");
        until(&what, within, || {
            let (now, at) = self.tenure();
            now.starts_with(holder) && at == fence
        })
        .await
    }
}

fn put(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

async fn until(what: &str, within: Duration, mut holds: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    while !holds() {
        assert!(start.elapsed() < within, "not within {within:?}: {what}");
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    start.elapsed()
}

struct Worker {
    child: Child,
    metrics: SocketAddr,
}

impl Worker {
    fn signal(&self, name: &str) {
        let pid = self.child.id().to_string();
        let sent = Command::new("/bin/kill").args([name, &pid]).status();
        assert!(sent.unwrap().success(), "{name}");
    }

    /// The answer to a request at the metrics listener; none where nobody answers.
    fn get(&self, path: &str) -> Option<String> {
        let wait = Duration::from_secs(1);
        let mut stream = TcpStream::connect_timeout(&self.metrics, wait).ok()?;
        stream.set_read_timeout(Some(wait)).ok()?;
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: w\r\nConnection: close\r\n\r\n"
        )
        .ok()?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).ok()?;
        Some(answer)
    }

    /// Waits until the worker had an answer from the store.
    async fn ready(&self) {
        let is_ready = || {
            let answer = self.get("/readyz");
            answer.is_some_and(|answer| answer.starts_with("HTTP/1.1 200"))
        };
        until("the worker is ready", Duration::from_secs(20), is_ready).await;
    }

    fn says_it_holds(&self) -> Option<bool> {
        let answer = self.get("/metrics")?;
        let line = (answer.lines()).find(|l| l.starts_with("agentrun_admin_tenure_held "))?;
        Some(line.ends_with(" 1"))
    }

    async fn ends(&mut self, within: Duration) -> (ExitStatus, Duration) {
        let mut ended = None;
        let took = until("the worker ends", within, || {
            ended = self.child.try_wait().unwrap();
            ended.is_some()
        });
        let took = took.await;
        (ended.unwrap(), took)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// An update stops one worker after the other. The one that holds the tenure gives it back, so the
/// next one has it at its next claim, long before the lease would have ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_worker_that_is_told_to_stop_hands_the_tenure_over() {
    let cell = Cell::new(15).await;
    let mut first = cell.worker("w1");
    cell.held_by("w1", 1, Duration::from_secs(20)).await;
    let second = cell.worker("w2");
    second.ready().await;
    assert_eq!(second.says_it_holds(), Some(false));

    first.signal("-TERM");
    // A lease that nobody gave back would last 10 s at least from here. The second after the last
    // round, one period of the claims, and 2 s for a busy machine.
    let moved = cell.held_by("w2", 2, Duration::from_secs(8)).await;
    let (status, _) = first.ends(Duration::from_secs(10)).await;
    assert!(status.success(), "{status}");
    println!("the tenure moved in {moved:?}");
    let holds = || second.says_it_holds() == Some(true);
    until("the next holder says so", Duration::from_secs(5), holds).await;
}

/// A holder that hangs past its lease has lost the tenure, wherever it was in its rounds: it
/// finds that out when it goes on, and takes nothing back. One that is killed leaves the tenure
/// for as long as its lease runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_holder_that_hangs_or_dies_loses_the_tenure_with_its_lease() {
    let cell = Cell::new(6).await;
    let first = cell.worker("w1");
    cell.held_by("w1", 1, Duration::from_secs(20)).await;
    let second = cell.worker("w2");
    second.ready().await;

    first.signal("-STOP");
    cell.held_by("w2", 2, Duration::from_secs(15)).await;
    first.signal("-CONT");
    let knows = || first.says_it_holds() == Some(false);
    until("the old holder knows", Duration::from_secs(10), knows).await;
    // It claims every 2 s, and each claim is refused.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let (holder, fence) = cell.tenure();
    assert!(holder.starts_with("w2") && fence == 2, "{holder} {fence}");
    assert_eq!(second.says_it_holds(), Some(true));

    second.signal("-KILL");
    cell.held_by("w1", 3, Duration::from_secs(15)).await;
}
