#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The control store's logic again on PostgreSQL, each test in a schema of its own. The suite runs
//! only where `AGENTRUN_TEST_POSTGRES_URL` names a database (a connection string the test may use
//! over a loopback or trusted transport); elsewhere each test reports that it did not run.

mod support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_cp_store::backend::postgres::{
    PostgresDatabase, PostgresSettings, SCRATCH_PREFIX, Transport,
};
use agentrun_cp_store::backend::{Access, Database, Lock, Purpose, Row, Tx, Value};
use agentrun_cp_store::logic::{Limits, anchors, archives, nodes, operations};
use agentrun_cp_store::schema::{LAYOUT, Table};
use agentrun_cp_store::watch::{FeedLag, waiting};
use agentrun_cp_store::{CallBounds, Refusal, Store, StoreError};
use agentrun_internal_api::boundary;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    AnchorCommand, NodeInstanceKey, NodeRecord, OperationCreateRequest, SandboxAnchor,
    StoreArchiveCommit,
};
use parking_lot::Mutex;
use serde_json::json;
use support::*;

const URL_VARIABLE: &str = "AGENTRUN_TEST_POSTGRES_URL";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn scratch(url: &str, schema: String) -> PostgresSettings {
    PostgresSettings {
        url: url.to_owned(),
        transport: Transport::TrustedProxy,
        schema,
        call_threads: 2,
        replicas: 1,
        reserve_connections: 0,
    }
}

#[test]
fn only_a_test_runs_own_schema_is_dropped() {
    // Refused by its name, before the database is asked.
    for schema in ["agentrun", "public", "agentrun_t_1", "scratch"] {
        let settings = scratch("host=127.0.0.1 port=1 user=nobody", schema.to_owned());
        let refused = PostgresDatabase::drop_scratch(settings).unwrap_err();
        assert!(matches!(refused, StoreError::WrongDatabase { .. }));
    }
    let Ok(url) = std::env::var(URL_VARIABLE) else {
        eprintln!(
            "only_a_test_runs_own_schema_is_dropped: not run: {URL_VARIABLE} names no PostgreSQL database"
        );
        return;
    };
    let schema = format!("{SCRATCH_PREFIX}{}_{}", std::process::id(), now_ms());
    let settings = scratch(&url, schema);
    let open = PostgresDatabase::open(settings.clone()).unwrap();
    assert!(PostgresDatabase::open_for(settings.clone(), Purpose::Read).is_ok());
    // The store that used it may still hold its connections.
    PostgresDatabase::drop_scratch(settings.clone()).unwrap();
    drop(open);
    assert!(PostgresDatabase::open_for(settings.clone(), Purpose::Read).is_err());
    PostgresDatabase::drop_scratch(settings).unwrap();
}

/// A store on a schema of its own, or `None` where no database is named.
fn store(test: &str) -> Option<(Store, String)> {
    let Ok(url) = std::env::var(URL_VARIABLE) else {
        eprintln!("{test}: not run: {URL_VARIABLE} names no PostgreSQL database");
        return None;
    };
    Some(store_at(test, url))
}

/// A store on a schema of its own of the database at `url`.
fn store_at(test: &str, url: String) -> (Store, String) {
    let schema = format!("agentrun_{test}_{}", uuid::Uuid::new_v4().simple());
    let settings = PostgresSettings {
        url,
        transport: Transport::TrustedProxy,
        schema: schema.clone(),
        call_threads: 4,
        replicas: 1,
        reserve_connections: 0,
    };
    let db = PostgresDatabase::open(settings).unwrap();
    let bounds = CallBounds {
        call_threads: 4,
        call_queue: 64,
    };
    (Store::new(Database::Postgres(Box::new(db)), bounds), schema)
}

fn write<T>(
    store: &Store,
    body: impl Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T>,
) -> agentrun_cp_store::error::Result<T> {
    store.call_blocking(Access::Write, &body)
}

fn read<T>(
    store: &Store,
    body: impl Fn(&mut dyn Tx) -> agentrun_cp_store::error::Result<T>,
) -> agentrun_cp_store::error::Result<T> {
    store.call_blocking(Access::Read, &body)
}

fn register(store: &Store, n: &NodeInstanceKey, tag: &str) {
    let record: NodeRecord = boundary::from_value(node_record(n, tag)).unwrap();
    write(store, move |tx| nodes::register(tx, &record)).unwrap();
}

#[test]
fn the_layout_is_declared_once_and_held_on_reopen() {
    let Some((store, schema)) = store("layout") else {
        return;
    };
    let url = std::env::var(URL_VARIABLE).unwrap();
    let open = || {
        PostgresDatabase::open(PostgresSettings {
            url: url.clone(),
            transport: Transport::TrustedProxy,
            schema: schema.clone(),
            call_threads: 4,
            replicas: 1,
            reserve_connections: 0,
        })
    };
    open().expect("a replica beside the first");
    let mut client = postgres::Client::connect(&url, postgres::NoTls).unwrap();
    for of_another_build in [LAYOUT - 1, LAYOUT + 1] {
        let layout = format!("UPDATE {schema}.store_layout SET layout = $1");
        client.execute(&layout, &[&of_another_build]).unwrap();
        match open().map(drop).unwrap_err() {
            StoreError::LayoutMismatch {
                found, expected, ..
            } => {
                assert_eq!(found, of_another_build.to_string());
                assert_eq!(expected, LAYOUT);
            }
            other => panic!("{other:?}"),
        }
        client.execute(&layout, &[&LAYOUT]).unwrap();
        open().expect("the layout of this build");
    }
    drop(store);
}

/// PostgreSQL itself refuses a template name's settled form at a level that cannot hold it,
/// whatever wrote the row, and keeps nothing of the transaction: the same checks as on SQLite.
#[test]
fn a_row_that_breaks_a_check_is_refused_as_on_sqlite() {
    let Some((store, _)) = store("checks") else {
        return;
    };
    let name = |name: &str, level: Option<&str>, disk: i64, memory: i64| {
        Row::new(
            Table::TemplateNames,
            vec![
                Value::text("t0a1b2c3"),
                Value::text(name),
                Value::opt_text(level),
                Value::Int(disk),
                Value::Int(memory),
                Value::Int(1),
                Value::text("art1-t0a1b2c3-v1"),
                Value::Null,
                Value::Int(1),
            ],
        )
        .unwrap()
    };
    let kept = [
        (Some("disk"), 1, 0),
        (Some("full"), 1, 1),
        (Some("hot"), 0, 0),
        (None, 0, 0),
    ];
    for (i, (level, disk, memory)) in kept.into_iter().enumerate() {
        let row = name(&format!("kept-{i}"), level, disk, memory);
        write(&store, move |tx| tx.insert(&row)).unwrap();
    }
    let refused = [
        (Some("hot"), 1, 0),
        (Some("head"), 1, 0),
        (None, 1, 0),
        (Some("disk"), 0, 1),
        (None, 0, 1),
        (Some("full"), 2, 0),
    ];
    for (level, disk, memory) in refused {
        let first = name("first", Some("full"), 0, 0);
        let row = name("refused", level, disk, memory);
        let error = write(&store, move |tx| {
            tx.insert(&first)?;
            tx.insert(&row)
        })
        .unwrap_err();
        assert!(
            matches!(&error, StoreError::Backend { reason, .. } if reason.contains("check constraint")),
            "{level:?} {disk} {memory}: {error:?}"
        );
    }
    // An update that breaks the check is refused as well.
    let row = name("kept-2", Some("hot"), 1, 0);
    let error = write(&store, move |tx| tx.update(&row)).unwrap_err();
    assert!(
        matches!(&error, StoreError::Backend { reason, .. } if reason.contains("check constraint")),
        "{error:?}"
    );
    assert_eq!(
        read(&store, |tx| tx.count(Table::TemplateNames, &[])).unwrap(),
        kept.len() as i64
    );
}

#[test]
fn stamps_order_the_node_feed_below_the_horizon() {
    let Some((store, _)) = store("feeds") else {
        return;
    };
    let start = read(&store, nodes::snapshot).unwrap();
    let start = FeedMark::new(start.epoch, start.revision);
    register(&store, &node("node-a", 1), "tagaaaaa");
    register(&store, &node("node-a", 2), "tagaaaaa");
    let page = read(&store, move |tx| nodes::watch(tx, &start, 1)).unwrap();
    assert_eq!(page.events.len(), 2);
    assert_eq!(page.events[0].revision, page.events[1].revision);
    let horizon = read(&store, nodes::snapshot).unwrap().revision;
    assert!(page.current_revision <= horizon);
}

#[test]
fn an_archive_and_its_resume_run_as_on_sqlite() {
    let Some((store, _)) = store("anchors") else {
        return;
    };
    let a = node("node-a", 1);
    let b = node("node-b", 2);
    register(&store, &a, "tagaaaaa");
    register(&store, &b, "tagbbbbb");
    let sb = sandbox("tagaaaaa", 1);
    let mut commit = Commit::new(&sb, 0, 1);
    commit.commit_not_after = now_ms() + 600_000;
    let request: StoreArchiveCommit = boundary::from_value(commit.body(&a)).unwrap();
    let r = request.clone();
    let outcome = write(&store, move |tx| archives::commit(tx, &r)).unwrap();
    assert_eq!(serde_json::to_value(outcome).unwrap(), "committed");
    let r = request.clone();
    let outcome = write(&store, move |tx| archives::commit(tx, &r)).unwrap();
    assert_eq!(serde_json::to_value(outcome).unwrap(), "committed");
    let resume: AnchorCommand = boundary::from_value(json!({
        "command": "resume",
        "expect_artifact_id": commit.artifact_id(),
        "expect_tenancy": "0",
        "target": node_json(&b),
        "operation_id": op(1).to_string(),
        "lease_until": now_ms() + 900_000
    }))
    .unwrap();
    let id = sb.clone();
    let c = resume.clone();
    let written = write(&store, move |tx| anchors::put(tx, &id, &c)).unwrap();
    assert!(written.replaced.is_some());
    let id = sb.clone();
    let replay = write(&store, move |tx| anchors::put(tx, &id, &resume)).unwrap();
    assert!(replay.replaced.is_none());
    let id = sb.clone();
    let anchor = read(&store, move |tx| anchors::load(tx, &id, Lock::None))
        .unwrap()
        .unwrap();
    let SandboxAnchor::ActiveAnchor(active) = anchor else {
        panic!()
    };
    assert_eq!(active.tenancy, "1");
}

#[test]
fn concurrent_creates_of_one_operation_make_it_once() {
    let Some((store, _)) = store("operations") else {
        return;
    };
    let request: OperationCreateRequest =
        boundary::from_value(create_operation(op(1), TENANT, "k", "a")).unwrap();
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let store = store.clone();
            let request = request.clone();
            std::thread::spawn(move || {
                write(&store, move |tx| {
                    operations::create(tx, &request, &Limits::default())
                })
                .map(|c| c.created)
            })
        })
        .collect();
    let created: Vec<bool> = threads
        .into_iter()
        .map(|t| t.join().unwrap().unwrap())
        .collect();
    assert_eq!(created.iter().filter(|c| **c).count(), 1, "{created:?}");
    let mut other = request.clone();
    other.request_digest = digest("b");
    let error: StoreError = write(&store, move |tx| {
        operations::create(tx, &other, &Limits::default())
    })
    .unwrap_err();
    assert_eq!(error.refusal(), Some(Refusal::IdempotencyConflict));
}

/// What a client hears of a COMMIT the server ran.
#[derive(Clone, Copy, Debug)]
enum Heard {
    /// The connection ends.
    Nothing,
    /// The server ends the session with a code of its own, as one that stops does.
    Shutdown,
}

/// A relay to the PostgreSQL server at `server` that, once armed, forwards the next COMMIT, waits
/// for its answer and lets the client hear `Heard` instead of it.
fn relay(server: String, armed: Arc<Mutex<Option<Heard>>>) -> u16 {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let (mut client, armed) = (client.unwrap(), Arc::clone(&armed));
            let mut upstream = TcpStream::connect(&server).unwrap();
            let commit: Arc<Mutex<Option<Heard>>> = Arc::default();
            let (mut answers, mut back) =
                (upstream.try_clone().unwrap(), client.try_clone().unwrap());
            let decided = Arc::clone(&commit);
            std::thread::spawn(move || {
                let mut buffer = [0; 65_536];
                while let Ok(n @ 1..) = answers.read(&mut buffer) {
                    let heard = *decided.lock();
                    if let Some(heard) = heard {
                        if let Heard::Shutdown = heard {
                            let fields = b"SFATAL\0VFATAL\0C57P01\0Mterminating connection\0\0";
                            let mut message = vec![b'E'];
                            message.extend((fields.len() as u32 + 4).to_be_bytes());
                            message.extend(fields);
                            back.write_all(&message).unwrap();
                        }
                        break;
                    }
                    if back.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                }
                let _ = back.shutdown(Shutdown::Both);
                let _ = answers.shutdown(Shutdown::Both);
            });
            std::thread::spawn(move || {
                let mut buffer = [0; 65_536];
                while let Ok(n @ 1..) = client.read(&mut buffer) {
                    if buffer[..n].windows(7).any(|w| w == b"COMMIT\0") {
                        *commit.lock() = armed.lock().take();
                    }
                    if upstream.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                }
                let _ = upstream.shutdown(Shutdown::Both);
            });
        }
    });
    port
}

#[test]
fn a_commit_whose_answer_was_lost_is_unknown_and_its_body_runs_once() {
    let Ok(url) = std::env::var(URL_VARIABLE) else {
        eprintln!("lost commits: not run: {URL_VARIABLE} names no PostgreSQL database");
        return;
    };
    let (account, rest) = url.split_once('@').unwrap();
    let (server, database) = rest.split_once('/').unwrap();
    let armed: Arc<Mutex<Option<Heard>>> = Arc::default();
    let port = relay(server.to_owned(), Arc::clone(&armed));
    let through = format!("{account}@127.0.0.1:{port}/{database}");
    let (store, _) = store_at("lost", through);
    for (n, heard) in [(1, Heard::Nothing), (2, Heard::Shutdown)] {
        let request: OperationCreateRequest =
            boundary::from_value(create_operation(op(n), TENANT, &format!("k{n}"), "a")).unwrap();
        let runs = AtomicUsize::new(0);
        *armed.lock() = Some(heard);
        let lost = write(&store, |tx| {
            runs.fetch_add(1, Ordering::Relaxed);
            operations::create(tx, &request, &Limits::default())
        });
        let error = lost.map(|c| c.created).unwrap_err();
        assert!(
            matches!(error, StoreError::CommitUnknown { .. }),
            "{heard:?}: {error}"
        );
        assert_eq!(runs.load(Ordering::Relaxed), 1, "{heard:?}");
        // It was committed: the caller's own repeat finds it.
        let again = write(&store, |tx| {
            operations::create(tx, &request, &Limits::default())
        });
        assert!(!again.unwrap().created, "{heard:?}");
        // A read's lost end is asked again.
        *armed.lock() = Some(heard);
        let id = op(n);
        let found = read(&store, |tx| operations::get(tx, &id));
        assert!(found.is_ok(), "{heard:?}: {found:?}");
    }
}

/// A way to the PostgreSQL server at `server` that is there while `up`; answers its port and what
/// ends every connection over it.
fn gate(server: String, up: Arc<AtomicBool>) -> (u16, Arc<Mutex<Vec<std::net::TcpStream>>>) {
    use std::net::{TcpListener, TcpStream};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let open: Arc<Mutex<Vec<TcpStream>>> = Arc::default();
    let held = Arc::clone(&open);
    std::thread::spawn(move || {
        for client in listener.incoming() {
            let client = client.unwrap();
            if !up.load(Ordering::SeqCst) {
                continue;
            }
            let upstream = TcpStream::connect(&server).unwrap();
            for (from, to) in [(&client, &upstream), (&upstream, &client)] {
                held.lock().push(from.try_clone().unwrap());
                let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = to.shutdown(std::net::Shutdown::Both);
                });
            }
        }
    });
    (port, open)
}

/// A replica that lost its database leaves the service and comes back with it; it is alive all
/// the time.
#[test]
fn a_store_without_its_database_is_not_ready() {
    let Ok(url) = std::env::var(URL_VARIABLE) else {
        eprintln!("readiness: not run: {URL_VARIABLE} names no PostgreSQL database");
        return;
    };
    let (account, rest) = url.split_once('@').unwrap();
    let (server, database) = rest.split_once('/').unwrap();
    let up = Arc::new(AtomicBool::new(true));
    let (port, open) = gate(server.to_owned(), Arc::clone(&up));
    let through = format!("{account}@127.0.0.1:{port}/{database}");
    let (store, _) = store_at("ready", through);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    runtime.spawn(store.clone().watch_database());
    let becomes = |ready: bool, within: Duration| {
        let begun = Instant::now();
        while store.is_ready() != ready {
            assert!(
                begun.elapsed() < within,
                "ready is not {ready} in {within:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    becomes(true, Duration::from_secs(4));
    up.store(false, Ordering::SeqCst);
    for end in open.lock().drain(..) {
        let _ = end.shutdown(std::net::Shutdown::Both);
    }
    becomes(false, Duration::from_secs(7));
    up.store(true, Ordering::SeqCst);
    becomes(true, Duration::from_secs(4));
    runtime.shutdown_background();
}

/// A row wait past its bound names the statement that waited, and what the driver cannot read is
/// a defect: it is asked once, and the connections stay.
#[test]
fn an_error_names_its_statement_and_a_defect_is_not_run_again() {
    let Some((store, schema)) = store("classes") else {
        return;
    };
    let tenant = |id: &str| {
        let values = vec![
            Value::text(id),
            Value::text(id),
            Value::Int(1),
            Value::Int(0),
        ];
        Row::new(Table::Tenants, values).unwrap()
    };
    write(&store, |tx| tx.insert(&tenant("aaaaaaaa"))).unwrap();
    let held = std::sync::Barrier::new(2);
    let waited = std::thread::scope(|scope| {
        let holder = scope.spawn(|| {
            write(&store, |tx| {
                tx.get(Table::Tenants, &[Value::text("aaaaaaaa")], Lock::Update)?;
                held.wait();
                held.wait();
                Ok(())
            })
        });
        held.wait();
        let waited = write(&store, |tx| {
            tx.get(Table::Tenants, &[Value::text("aaaaaaaa")], Lock::Update)
        });
        held.wait();
        holder.join().unwrap().unwrap();
        waited
    });
    let error = waited.unwrap_err();
    assert!(matches!(error, StoreError::TimedOut { .. }), "{error:?}");
    assert!(error.to_string().contains("FROM tenants"), "{error}");

    let url = std::env::var(URL_VARIABLE).unwrap();
    let mut client = postgres::Client::connect(&url, postgres::NoTls).unwrap();
    client
        .batch_execute(&format!(
            "ALTER TABLE {schema}.tenants ALTER COLUMN created_at TYPE text"
        ))
        .unwrap();
    let runs = AtomicUsize::new(0);
    let error = read(&store, |tx| {
        runs.fetch_add(1, Ordering::Relaxed);
        tx.get(Table::Tenants, &[Value::text("aaaaaaaa")], Lock::None)
    })
    .unwrap_err();
    assert!(!error.retryable(), "{error:?}");
    assert_eq!(runs.load(Ordering::Relaxed), 1);
    // The connection that met it still serves.
    let names = read(&store, |tx| tx.count(Table::TemplateNames, &[]));
    assert_eq!(names.unwrap(), 0);
}

/// The server ends a transaction whose client sends nothing more, and nothing of it stays.
#[test]
fn a_transaction_past_its_bound_is_timed_out_and_holds_nothing() {
    let Some((store, _)) = store("bound") else {
        return;
    };
    let deadline = Instant::now() + Duration::from_millis(100);
    let ended = store
        .database()
        .transaction_by(Access::Write, Some(deadline), &mut |tx| {
            tx.stamp()?;
            std::thread::sleep(Duration::from_millis(150));
            tx.count(Table::Tenants, &[]).map(drop)
        });
    let error = ended.unwrap_err();
    assert!(matches!(error, StoreError::TimedOut { .. }), "{error:?}");
    // Its stamp no longer holds the feeds back, and its connection runs the next transaction.
    let stamp = write(&store, |tx| tx.stamp()).unwrap();
    assert!(read(&store, |tx| tx.horizon()).unwrap().stamp >= stamp);
}

/// A forgotten transaction of another application stops every feed: the lag shows it, and the
/// server says whose it is.
#[test]
fn the_feeds_lag_as_long_as_a_transaction_stays_open() {
    let Some((store, _)) = store("lag") else {
        return;
    };
    let url = std::env::var(URL_VARIABLE).unwrap();
    let mut config: postgres::Config = url.parse().unwrap();
    config.application_name("forgotten");
    let mut other = config.connect(postgres::NoTls).unwrap();
    other
        .batch_execute("BEGIN; SELECT pg_current_xact_id()")
        .unwrap();
    let mut lag = FeedLag::default();
    store.feed_lag(&mut lag).unwrap();
    std::thread::sleep(Duration::from_millis(120));
    assert!(store.feed_lag(&mut lag).unwrap() >= Duration::from_millis(100));
    let open = store.database().oldest_transactions().unwrap();
    assert!(
        open.iter().any(|t| t.contains("application forgotten")),
        "{open:?}"
    );
    other.batch_execute("ROLLBACK").unwrap();
    // The tests beside this one have transactions of their own, and theirs end.
    let until = Instant::now() + Duration::from_secs(20);
    while store.feed_lag(&mut lag).unwrap() >= Duration::from_millis(100) {
        assert!(Instant::now() < until, "the feeds go on");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What waits is counted from the tables as the logic leaves them.
#[test]
fn waiting_work_is_counted() {
    let Some((store, _)) = store("waiting") else {
        return;
    };
    let empty = read(&store, waiting).unwrap();
    assert!(empty.counts.iter().all(|(_, rows)| *rows == 0));
    assert_eq!(empty.oldest_notice_ms, 0);
}
