//! The Redis backend against a server, only where `AGENTRUN_TEST_REDIS_URL` names one; each test
//! uses a prefix of its own. Elsewhere each test reports that it did not run.

use std::sync::Arc;
use std::time::Duration;

use super::*;
use crate::directory::{HintState, Owner};
use crate::{DeadlineEntry, DeadlineMirror, DeadlineView};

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
    ];
    for (publish, v) in steps {
        let (r, m) = if publish {
            (
                redis.publish(&key, &entry(v.clone()), 60).await.unwrap(),
                memory.publish(&key, &entry(v.clone()), 60).await.unwrap(),
            )
        } else {
            (
                redis.remove(&key, &v).await.unwrap(),
                memory.remove(&key, &v).await.unwrap(),
            )
        };
        assert_eq!(r, m, "{publish} {v:?}");
        assert_eq!(
            redis.read(&key, SANDBOX).await.unwrap(),
            memory.read(&key, SANDBOX).await.unwrap()
        );
    }
}

#[tokio::test]
async fn a_deadline_hash_is_fenced_on_redis() {
    let Some((redis, config)) = backend("deadlines").await else {
        return;
    };
    let mirror = DeadlineMirror::new(redis.clone(), config.clone());
    let older = DeadlineMirror::new(redis.clone(), config);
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
