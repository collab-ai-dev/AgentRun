use std::sync::Arc;

use super::*;
use crate::backend::MemoryBackend;

fn entry(tenancy: u64, expiry: i64) -> DeadlineEntry {
    DeadlineEntry {
        tenancy,
        execution: format!("exec-{tenancy}"),
        state: "running".to_owned(),
        expiry_bucket_ms: expiry,
    }
}

fn mirror() -> (Arc<MemoryBackend>, DeadlineMirror<MemoryBackend>) {
    let backend = Arc::new(MemoryBackend::new(0));
    (
        backend.clone(),
        DeadlineMirror::new(backend, DerivedConfig::admin_worker("cp")),
    )
}

fn map(items: &[(&str, DeadlineEntry)]) -> AHashMap<String, DeadlineEntry> {
    items
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

#[test]
fn an_expiry_rounds_up_to_its_bucket() {
    assert_eq!(bucket(30_000, 30_000), 30_000);
    assert_eq!(bucket(30_001, 30_000), 60_000);
    assert_eq!(bucket(1, 30_000), 30_000);
    assert_eq!(bucket(-1, 30_000), 0);
    assert_eq!(bucket(17, 0), 17);
}

#[tokio::test]
async fn a_sync_writes_only_the_difference() {
    let (backend, m) = mirror();
    let first = m
        .sync(
            "n",
            "i",
            1,
            &map(&[("s1", entry(0, 30_000)), ("s2", entry(0, 60_000))]),
        )
        .await
        .unwrap();
    assert_eq!(
        first,
        Synced {
            applied: true,
            set: 2,
            removed: 0
        }
    );
    let same = m
        .sync(
            "n",
            "i",
            1,
            &map(&[("s1", entry(0, 30_000)), ("s2", entry(0, 60_000))]),
        )
        .await
        .unwrap();
    assert_eq!(
        same,
        Synced {
            applied: true,
            set: 0,
            removed: 0
        },
        "nothing changed: nothing written"
    );
    backend.fail_next(1);
    let changed = map(&[("s1", entry(0, 90_000)), ("s3", entry(1, 30_000))]);
    assert!(m.sync("n", "i", 1, &changed).await.is_err());
    let retried = m.sync("n", "i", 1, &changed).await.unwrap();
    assert_eq!(
        retried,
        Synced {
            applied: true,
            set: 2,
            removed: 1
        },
        "a failed write is written again"
    );
    match m.read("n", "i").await {
        DeadlineView::Known { fence, entries } => {
            assert_eq!(fence, 1);
            assert_eq!(entries, changed);
        }
        DeadlineView::Unknown => panic!("the hash was written"),
    }
}

#[tokio::test]
async fn an_older_fence_cannot_lower_a_deadline() {
    let (backend, _) = mirror();
    let new_owner = DeadlineMirror::new(backend.clone(), DerivedConfig::admin_worker("cp"));
    let old_owner = DeadlineMirror::new(backend.clone(), DerivedConfig::admin_worker("cp"));
    new_owner
        .reset("n", "i", 5, &map(&[("s1", entry(0, 90_000))]))
        .await
        .unwrap();
    let stale = old_owner
        .sync("n", "i", 4, &map(&[("s1", entry(0, 30_000))]))
        .await
        .unwrap();
    assert!(!stale.applied);
    match new_owner.read("n", "i").await {
        DeadlineView::Known { fence, entries } => {
            assert_eq!(fence, 5);
            assert_eq!(entries["s1"].expiry_bucket_ms, 90_000);
        }
        DeadlineView::Unknown => panic!(),
    }
}

#[tokio::test]
async fn a_reset_replaces_the_whole_hash() {
    let (_, m) = mirror();
    m.sync(
        "n",
        "i",
        1,
        &map(&[("s1", entry(0, 1)), ("s2", entry(0, 2))]),
    )
    .await
    .unwrap();
    m.reset("n", "i", 2, &map(&[("s3", entry(0, 3))]))
        .await
        .unwrap();
    match m.read("n", "i").await {
        DeadlineView::Known { fence, entries } => {
            assert_eq!(fence, 2);
            assert_eq!(entries.keys().cloned().collect::<Vec<_>>(), ["s3"]);
        }
        DeadlineView::Unknown => panic!(),
    }
    m.forget();
    let whole = m
        .sync("n", "i", 2, &map(&[("s4", entry(0, 4))]))
        .await
        .unwrap();
    assert_eq!(
        whole,
        Synced {
            applied: true,
            set: 1,
            removed: 0
        }
    );
}

#[tokio::test]
async fn a_read_fails_closed() {
    let (backend, m) = mirror();
    assert_eq!(
        m.read("n", "i").await,
        DeadlineView::Unknown,
        "an absent hash is no authority"
    );
    m.reset("n", "i", 1, &AHashMap::new()).await.unwrap();
    assert_eq!(
        m.read("n", "i").await,
        DeadlineView::Unknown,
        "an empty hash is no authority"
    );
    m.sync("n", "i", 1, &map(&[("s1", entry(0, 1))]))
        .await
        .unwrap();
    backend.fail_next(1);
    assert_eq!(
        m.read("n", "i").await,
        DeadlineView::Unknown,
        "a failed read is no authority"
    );
    backend
        .write_deadlines(
            "cp:ttl:n:i",
            &DeadlineWrite {
                fence: 1,
                replace: false,
                set: vec![("s2".to_owned(), "garbage".to_owned())],
                remove: vec![],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        m.read("n", "i").await,
        DeadlineView::Unknown,
        "an entry that does not decode is no authority"
    );
}

#[test]
fn an_entry_round_trips_and_refuses_the_separator() {
    let e = entry(7, 123);
    assert_eq!(DeadlineEntry::decode(&e.encode().unwrap()).unwrap(), e);
    let bad = DeadlineEntry {
        state: "a|b".to_owned(),
        ..entry(1, 1)
    };
    assert!(bad.encode().is_err());
    assert!(DeadlineEntry::decode("1|x|y").is_err());
    assert!(DeadlineEntry::decode("x|x|y|1").is_err());
}
