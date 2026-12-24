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
            removed: 0
        },
        "a write without an answer may have arrived: the next one is whole"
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
                over: Some(1),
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
    // A paused sandbox has no run.
    let paused = DeadlineEntry {
        execution: String::new(),
        state: "paused_local_ready".to_owned(),
        ..entry(7, 123)
    };
    assert_eq!(
        DeadlineEntry::decode(&paused.encode().unwrap()).unwrap(),
        paused
    );
    for bad in ["", "1|x|y", "1|x|y|1|2", "x|x|y|1", "1|x|y|soon"] {
        assert!(DeadlineEntry::decode(bad).is_err(), "{bad:?}");
    }
}

/// The sandboxes a read finds.
async fn held(m: &DeadlineMirror<MemoryBackend>, node: &str) -> Vec<String> {
    match m.read(node, "i").await {
        DeadlineView::Known { entries, .. } => {
            let mut ids: Vec<String> = entries.into_keys().collect();
            ids.sort();
            ids
        }
        DeadlineView::Unknown => Vec::new(),
    }
}

#[tokio::test]
async fn a_store_that_lost_its_data_is_filled_again() {
    let (backend, m) = mirror();
    let rows = map(&[("s1", entry(0, 1)), ("s2", entry(0, 2))]);
    for node in ["n1", "n2", "n3"] {
        m.sync(node, "i", 1, &rows).await.unwrap();
    }
    assert_eq!(m.check().await.unwrap(), 0);
    backend.flush();
    // A changed row alone would leave a hash of one row that reads as the whole truth.
    let changed = map(&[("s1", entry(0, 9)), ("s2", entry(0, 2))]);
    m.sync("n1", "i", 1, &changed).await.unwrap();
    assert_eq!(held(&m, "n1").await, ["s1", "s2"]);
    // Nothing changed on the others: the check finds them.
    m.sync("n2", "i", 1, &rows).await.unwrap();
    assert!(held(&m, "n2").await.is_empty());
    assert_eq!(m.check().await.unwrap(), 2);
    for node in ["n2", "n3"] {
        m.sync(node, "i", 1, &rows).await.unwrap();
        assert_eq!(held(&m, node).await, ["s1", "s2"]);
    }
}

#[tokio::test]
async fn a_write_nobody_confirmed_is_followed_by_a_whole_one() {
    let (backend, m) = mirror();
    let rows = map(&[("s1", entry(0, 1)), ("s2", entry(0, 2))]);
    m.sync("n", "i", 1, &rows).await.unwrap();
    // The write of s3 arrived although its answer did not.
    backend.fail_next(1);
    let three = map(&[
        ("s1", entry(0, 1)),
        ("s2", entry(0, 2)),
        ("s3", entry(0, 3)),
    ]);
    assert!(m.sync("n", "i", 1, &three).await.is_err());
    let write = DeadlineWrite {
        fence: 1,
        over: Some(2),
        set: vec![("s3".to_owned(), entry(0, 3).encode().unwrap())],
        remove: Vec::new(),
    };
    backend.write_deadlines("cp:ttl:n:i", &write).await.unwrap();
    m.sync("n", "i", 1, &rows).await.unwrap();
    assert_eq!(held(&m, "n").await, ["s1", "s2"], "s3 ended: no row stays");
}

#[tokio::test]
async fn a_retired_incarnation_leaves_no_hash() {
    let (backend, m) = mirror();
    let rows = map(&[("s1", entry(0, 1))]);
    m.sync("n1", "i", 3, &rows).await.unwrap();
    m.sync("n2", "i", 3, &rows).await.unwrap();
    let keep = || [("n2", "i".to_owned())];
    backend.fail_next(1);
    assert!(m.retire(3, keep()).await.is_err());
    assert_eq!(m.retire(3, keep()).await.unwrap(), 1, "tried again");
    assert!(held(&m, "n1").await.is_empty());
    assert_eq!(held(&m, "n2").await, ["s1"]);
    assert_eq!(m.retire(3, keep()).await.unwrap(), 0);
    // An older tenure deletes nothing of a newer one's.
    assert!(!backend.drop_deadlines("cp:ttl:n2:i", 2).await.unwrap());
}

#[tokio::test]
async fn the_rows_of_ended_sandboxes_leave_the_hash_and_the_next_sync_knows() {
    let (_, m) = mirror();
    let rows = map(&[
        ("s1", entry(0, 1)),
        ("s2", entry(0, 1)),
        ("s3", entry(0, 1)),
    ]);
    m.sync("n", "i", 2, &rows).await.unwrap();
    let ended = || vec!["s1".to_owned(), "s2".to_owned()];
    assert!(
        !m.remove("n", "i", 1, 3, ended()).await.unwrap(),
        "an older fence"
    );
    assert!(
        !m.remove("n", "i", 2, 9, ended()).await.unwrap(),
        "other rows by now"
    );
    assert!(m.remove("n", "i", 2, 3, ended()).await.unwrap());
    let DeadlineView::Known { entries, .. } = m.read("n", "i").await else {
        panic!("a row is left");
    };
    assert_eq!(entries.keys().collect::<Vec<_>>(), ["s3"]);
    // The node is back and still holds one of them: the difference is made against what is there.
    let back = map(&[("s2", entry(0, 1)), ("s3", entry(0, 1))]);
    let synced = m.sync("n", "i", 2, &back).await.unwrap();
    assert_eq!((synced.applied, synced.set, synced.removed), (true, 1, 0));
}
