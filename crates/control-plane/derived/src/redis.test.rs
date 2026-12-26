//! The Redis backend against a server, only where `AGENTRUN_TEST_REDIS_URL` names one; each test
//! uses a prefix of its own. Elsewhere each test reports that it did not run.

use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::directory::{HintState, Owner, Version, Warm};
use crate::link::local_now_ms;
use crate::{DeadlineEntry, DeadlineMirror, DeadlineView, DirectoryWriter};

const URL_VARIABLE: &str = "AGENTRUN_TEST_REDIS_URL";
const SANDBOX: &str = "ar1-tenant01-0000000000000000000000001-tagaaaaa";

async fn backend(test: &str) -> Option<(Arc<RedisBackend>, DerivedConfig)> {
    let Ok(url) = std::env::var(URL_VARIABLE) else {
        eprintln!("{test}: not run: {URL_VARIABLE} names no Redis server");
        return None;
    };
    let prefix = format!("agentrun-test-{test}-{}", local_now_ms());
    let config = DerivedConfig::admin_worker(prefix);
    let backend = RedisBackend::connect_in_background(&url, &config).unwrap();
    for _ in 0..100 {
        if backend.connected() {
            return Some((backend, config));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{test}: Redis at {URL_VARIABLE} did not connect");
}

fn version(tenancy: u64, node: &str, seq: u64) -> Version {
    Version {
        tenancy,
        owner: Owner {
            node_id: node.to_owned(),
            instance: "i".to_owned(),
        },
        seq,
    }
}

fn entry(v: Version) -> Entry {
    Entry {
        sandbox_id: SANDBOX.to_owned(),
        data_plane_address: "https://n:1".to_owned(),
        state: HintState::Running,
        warm: None,
        version: v,
    }
}

#[tokio::test]
async fn the_scripts_order_copies_as_the_memory_backend_does() {
    let Some((redis, config)) = backend("order").await else {
        return;
    };
    let memory = crate::MemoryBackend::new(0);
    let key = config.sandbox_key(SANDBOX);
    let steps: Vec<(bool, Version)> = vec![
        (true, version(1, "a", 5)),
        (true, version(1, "a", 4)),
        (true, version(1, "a", 5)),
        (true, version(1, "b", 9)),
        (false, version(1, "a", 4)),
        (true, version(2, "b", 1)),
        (true, version(u64::MAX, "b", 1 << 60)),
        (false, version(u64::MAX, "b", 1 << 60)),
        (false, version(3, "b", 1)),
    ]
    .into_iter()
    // Beside the numbers that a double of the scripts' language cannot tell apart.
    .chain([1 << 53, u64::MAX - 1].into_iter().flat_map(|n: u64| {
        [
            (false, version(u64::MAX, "z", u64::MAX)),
            (true, version(5, "a", n)),
            (true, version(5, "a", n - 1)),
            (true, version(5, "a", n + 1)),
            (true, version(5, "a", n)),
            (false, version(5, "a", n)),
            (true, version(5, "b", n + 1)),
            (true, version(n, "a", 1)),
            (true, version(n - 1, "a", u64::MAX)),
            (false, version(n - 1, "a", u64::MAX)),
            (true, version(n + 1, "b", 0)),
            (false, version(n + 1, "b", 0)),
        ]
    }))
    .collect();
    for (publish, v) in steps {
        let change = if publish {
            Change::Publish(entry(v.clone()))
        } else {
            Change::Remove {
                sandbox_id: SANDBOX.to_owned(),
                version: v.clone(),
            }
        };
        let round = [(key.clone(), change)];
        let one = |mut answers: Vec<Result<Answer>>| answers.remove(0).unwrap();
        let r = one(redis.write_directory(&round, 60).await.unwrap());
        let m = one(memory.write_directory(&round, 60).await.unwrap());
        assert_eq!(r, m, "{publish} {v:?}");
        assert_eq!(
            redis.read(&key, SANDBOX).await.unwrap(),
            memory.read(&key, SANDBOX).await.unwrap()
        );
    }
}

#[tokio::test]
async fn idle_stock_is_a_route_once_it_is_taken() {
    let Some((redis, config)) = backend("stock").await else {
        return;
    };
    let memory = crate::MemoryBackend::new(0);
    let key = config.sandbox_key(SANDBOX);
    for (seq, warm, routable) in [
        (1, Some(Warm::Idle), false),
        (2, Some(Warm::Taken), true),
        (3, None, true),
    ] {
        let mut stock = entry(version(1, "a", seq));
        stock.warm = warm;
        let round = [(key.clone(), Change::Publish(stock.clone()))];
        redis.write_directory(&round, 60).await.unwrap();
        memory.write_directory(&round, 60).await.unwrap();
        for held in [
            redis.read(&key, SANDBOX).await.unwrap(),
            memory.read(&key, SANDBOX).await.unwrap(),
        ] {
            let held = held.unwrap();
            assert_eq!(held, stock);
            assert_eq!(held.routable(), routable, "{warm:?}");
        }
    }
}

/// An entry of a node that died leaves by itself, and a publish that changes nothing keeps it.
#[tokio::test]
async fn an_entry_leaves_after_its_lifetime_unless_it_is_published_again() {
    let Some((redis, config)) = backend("lifetime").await else {
        return;
    };
    let key = config.sandbox_key(SANDBOX);
    let round = [(key.clone(), Change::Publish(entry(version(1, "a", 1))))];
    let held = async || redis.read(&key, SANDBOX).await.unwrap().is_some();
    for _ in 0..2 {
        redis.write_directory(&round, 1).await.unwrap();
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert!(held().await);
    }
    tokio::time::sleep(Duration::from_millis(1_500)).await;
    assert!(!held().await);
}

/// A connection beside the backend's, to do to the server what an operator may.
async fn raw() -> redis::aio::MultiplexedConnection {
    let url = std::env::var(URL_VARIABLE).unwrap();
    let client = redis::Client::open(url).unwrap();
    client.get_multiplexed_async_connection().await.unwrap()
}

#[tokio::test]
async fn a_round_survives_a_key_of_another_type_and_a_lost_script_cache() {
    let Some((redis, config)) = backend("round").await else {
        return;
    };
    let mut raw = raw().await;
    let writer = DirectoryWriter::new(Arc::clone(&redis), config.clone());
    let id = |n: u32| format!("ar1-tenant01-{n:026}-tagaaaaa");
    let publish = |n| {
        Change::Publish(Entry {
            sandbox_id: id(n),
            ..entry(version(1, "a", 1))
        })
    };
    let _: () = redis::cmd("SET")
        .arg(config.sandbox_key(&id(7)))
        .arg(1)
        .query_async(&mut raw)
        .await
        .unwrap();
    for round in 0..2 {
        let _: () = redis::cmd("SCRIPT")
            .arg("FLUSH")
            .query_async(&mut raw)
            .await
            .unwrap();
        writer.enqueue_all((0..100).map(|n| publish(round * 100 + n)));
        assert_eq!(writer.flush_once().await.unwrap(), 100);
    }
    for n in 0..200 {
        let key = config.sandbox_key(&id(n));
        let read = redis.read(&key, &id(n)).await;
        assert_eq!(matches!(read, Ok(Some(_))), n != 7, "{n}: {read:?}");
    }
}

#[tokio::test]
async fn a_deadline_hash_is_fenced_on_redis() {
    let Some((redis, config)) = backend("deadlines").await else {
        return;
    };
    let mirror = DeadlineMirror::new(redis.clone(), config.clone());
    let older = DeadlineMirror::new(redis.clone(), config.clone());
    let mut entries = ahash::AHashMap::new();
    entries.insert(
        "s1".to_owned(),
        DeadlineEntry {
            tenancy: 0,
            execution: "e".to_owned(),
            state: "running".to_owned(),
            expiry_bucket_ms: 90_000,
        },
    );
    assert!(mirror.reset("n", "i", 7, &entries).await.unwrap().applied);
    let mut lower = entries.clone();
    if let Some(e) = lower.get_mut("s1") {
        e.expiry_bucket_ms = 30_000;
    }
    assert!(!older.reset("n", "i", 6, &lower).await.unwrap().applied);
    match mirror.read("n", "i").await {
        DeadlineView::Known {
            fence,
            entries: read,
        } => {
            assert_eq!(fence, 7);
            assert_eq!(read, entries);
        }
        DeadlineView::Unknown => panic!("the hash was written"),
    }
    // A difference against rows the server lost changes nothing and is followed by the whole hash.
    let key = config.deadline_key("n", "i");
    assert_eq!(
        redis
            .deadline_rows(std::slice::from_ref(&key))
            .await
            .unwrap(),
        [1]
    );
    let _: () = redis::cmd("DEL")
        .arg(&key)
        .query_async(&mut raw().await)
        .await
        .unwrap();
    assert_eq!(
        redis
            .deadline_rows(std::slice::from_ref(&key))
            .await
            .unwrap(),
        [0]
    );
    let mut two = entries.clone();
    two.insert("s2".to_owned(), entries["s1"].clone());
    mirror.sync("n", "i", 7, &two).await.unwrap();
    assert_eq!(
        redis
            .deadline_rows(std::slice::from_ref(&key))
            .await
            .unwrap(),
        [2]
    );
    assert!(!redis.drop_deadlines(&key, 6).await.unwrap());
    assert!(redis.drop_deadlines(&key, 7).await.unwrap());
    assert_eq!(redis.deadline_rows(&[key]).await.unwrap(), [0]);
    let now = redis.now_ms().await.unwrap();
    assert!((now - local_now_ms()).abs() < 2_000);
}

#[tokio::test]
async fn the_quota_scripts_count_as_the_memory_backend_does() {
    let Some((redis, config)) = backend("quota").await else {
        return;
    };
    let memory = Arc::new(crate::MemoryBackend::new(local_now_ms()));
    let over_redis = crate::QuotaCounter::new(Arc::clone(&redis), config.clone()).unwrap();
    let over_memory = crate::QuotaCounter::new(memory, config).unwrap();
    let lease_until = local_now_ms() + 30_000;
    let counts = |n: u64| -> std::collections::BTreeMap<String, u64> {
        [("t1".to_owned(), n)].into_iter().collect()
    };
    macro_rules! same {
        ($call:ident ( $($arg:expr),* )) => {{
            let a = over_redis.$call($($arg),*).await.unwrap();
            let b = over_memory.$call($($arg),*).await.unwrap();
            assert_eq!(a, b, stringify!($call));
            a
        }};
    }
    assert_eq!(
        same!(acquire("t1", 1, 1, 1, 0)),
        crate::Acquire::Granted { used: 1 }
    );
    assert_eq!(
        same!(acquire("t1", 1, 1, 1, 0)),
        crate::Acquire::Granted { used: 2 }
    );
    assert_eq!(same!(acquire("t1", 1, 1, 1, 0)), crate::Acquire::Full);
    assert_eq!(same!(give_back("t1", 1)), 1);
    assert_eq!(same!(give_back("t2", 1)), 0);
    assert!(same!(reconcile(&counts(7), 3, lease_until, 60_000)));
    assert!(!same!(reconcile(&counts(1), 2, lease_until, 60_000)));
    assert!(!same!(reconcile(
        &counts(1),
        4,
        local_now_ms() + 1_000,
        60_000
    )));
    assert_eq!(
        same!(acquire("t1", 9, 0, 1, 0)),
        crate::Acquire::Granted { used: 8 }
    );
    // All or none, and what is owed goes back first.
    assert_eq!(same!(acquire("t1", 9, 0, 2, 0)), crate::Acquire::Full);
    assert_eq!(
        same!(acquire("t1", 9, 0, 2, 1)),
        crate::Acquire::Granted { used: 9 }
    );
    assert_eq!(same!(give_back("t1", 4)), 5);
    // A count believed for no time is one nobody corrects.
    assert!(same!(reconcile(&counts(7), 5, lease_until, -1)));
    assert_eq!(same!(acquire("t1", 7, 0, 1, 0)), crate::Acquire::Uncounted);
    // Many tenants take one round trip each 256, whatever the server knows of the script.
    let many: std::collections::BTreeMap<String, u64> =
        (0..300).map(|n| (format!("m{n}"), n)).collect();
    assert!(same!(reconcile(&many, 5, lease_until, 60_000)));
    assert_eq!(same!(give_back("m299", 1)), 298);
}

#[tokio::test]
async fn redis_counts_the_replicas_that_said_so_lately() {
    let Some((redis, config)) = backend("beats").await else {
        return;
    };
    let key = config.replicas_key();
    let beat =
        async |replica, stays, alive_ms| redis.beat(&key, replica, stays, alive_ms).await.unwrap();
    assert_eq!(beat("a", true, 20_000).await, 1);
    assert_eq!(beat("a", true, 20_000).await, 1);
    assert_eq!(beat("b", true, 20_000).await, 2);
    assert_eq!(beat("b", false, 20_000).await, 1);
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    // The one that says nothing for the time asked is dropped.
    assert_eq!(beat("c", true, 20).await, 1);
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    let mut raw = raw().await;
    let there: bool = redis::cmd("EXISTS")
        .arg(&key)
        .query_async(&mut raw)
        .await
        .unwrap();
    assert!(!there, "a count nobody beats for leaves the store");
}

#[tokio::test]
async fn redis_tells_every_subscriber_of_a_higher_generation() {
    let Some((redis, config)) = backend("generation").await else {
        return;
    };
    let key = config.generation_key();
    assert!(redis.announce(&key, "e", 9).await.unwrap());
    assert!(!redis.announce(&key, "e", 9).await.unwrap());
    let marks = parking_lot::Mutex::new(Vec::new());
    let note = |mark: &str| marks.lock().push(mark.to_owned());
    let heard = async |count: usize| {
        while marks.lock().len() < count {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let story = async {
        heard(1).await;
        // By number, not by text: 10 is above 9.
        assert!(redis.announce(&key, "e", 10).await.unwrap());
        assert!(!redis.announce(&key, "e", 3).await.unwrap());
        heard(2).await;
        assert!(redis.announce(&key, "f", 2).await.unwrap());
        heard(3).await;
    };
    tokio::time::timeout(Duration::from_secs(10), async {
        tokio::select! {
            ended = redis.hear(&key, &note) => unreachable!("the subscription ended: {ended:?}"),
            () = story => {}
        }
    })
    .await
    .unwrap();
    let padded = |epoch: &str, revision: u64| format!("{epoch}.{revision:020}");
    assert_eq!(
        *marks.lock(),
        [padded("e", 9), padded("e", 10), padded("f", 2)]
    );
}
