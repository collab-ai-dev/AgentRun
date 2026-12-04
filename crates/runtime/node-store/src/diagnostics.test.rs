use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::backend::diagnostics_sql::DIAGNOSTICS_SCHEMA;

fn sample(sandbox: &str, guest_ms: i64, seq: i64, event: bool, stored_ms: i64) -> SampleRecord {
    SampleRecord {
        sandbox_id: sandbox.to_owned(),
        execution_id: "0190f0e87c1a70008000000000000001".to_owned(),
        tenant_id: "t0a1b2c3".to_owned(),
        guest_ms,
        seq,
        event,
        stored_ms,
        instance: json!({"vcpus": 1, "mem_mib": 512, "disk_mib": 1024, "class": "standard", "template_ref": "base"}),
        body: json!({"seq": seq, "at_unix_ms": guest_ms}),
    }
}

fn batch(samples: Vec<SampleRecord>) -> DiagnosticsBatch {
    DiagnosticsBatch {
        samples,
        sentries: Vec::new(),
        confirm: None,
    }
}

fn store(dir: &Path, limits: DiagnosticsLimits) -> DiagnosticsStore {
    DiagnosticsStore::open(&dir.join(DIAGNOSTICS_FILE), limits).unwrap()
}

#[test]
fn a_batch_is_written_confirmed_and_read_back_in_guest_time_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), DiagnosticsLimits::default());
    let confirmed = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&confirmed);
    assert!(store.offer(DiagnosticsBatch {
        samples: vec![
            sample("a", 2_000, 2, false, 10),
            sample("a", 1_000, 1, false, 10)
        ],
        sentries: vec![SentryRecord {
            sandbox_id: "a".to_owned(),
            tenant_id: "t0a1b2c3".to_owned(),
            stored_ms: 1_500,
            body: json!({"launcher": "agent", "log": "x"}),
        }],
        confirm: Some(Box::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        })),
    }));
    store.flush();
    assert_eq!(confirmed.load(Ordering::SeqCst), 1);
    let range = store.read("a", 0, i64::MAX, 2_000).unwrap();
    assert!(!range.truncated);
    let seqs: Vec<_> = range
        .samples
        .iter()
        .map(|s| s.body["seq"].clone())
        .collect();
    assert_eq!(seqs, vec![json!(1), json!(2)]);
    assert_eq!(range.samples[0].instance["template_ref"], "base");
    assert_eq!(range.sentries.len(), 1);
    assert!(store.holds("a").unwrap());
    assert!(!store.holds("b").unwrap());
    // The guest time bounds the samples; the time stored bounds the sentry reports.
    let narrow = store.read("a", 1_500, 2_500, 10).unwrap();
    assert_eq!(narrow.samples.len(), 1);
    assert_eq!(narrow.sentries.len(), 1);
}

#[test]
fn a_duplicate_sample_is_ignored_and_a_limit_truncates() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path(), DiagnosticsLimits::default());
    store.offer(batch(vec![sample("a", 1_000, 1, false, 1)]));
    store.offer(batch(vec![
        sample("a", 1_000, 1, false, 2),
        sample("a", 2_000, 2, false, 2),
        sample("a", 3_000, 3, false, 2),
    ]));
    store.flush();
    let all = store.read("a", 0, i64::MAX, 100).unwrap();
    assert_eq!(all.samples.len(), 3);
    assert_eq!(all.samples[0].stored_ms, 1, "the first copy stays");
    let cut = store.read("a", 0, i64::MAX, 2).unwrap();
    assert_eq!(cut.samples.len(), 2);
    assert!(cut.truncated);
}

#[test]
fn each_sandbox_keeps_its_latest_samples_and_events() {
    let dir = tempfile::tempdir().unwrap();
    let limits = DiagnosticsLimits {
        keep_samples: 3,
        keep_events: 1,
        ..DiagnosticsLimits::default()
    };
    let store = store(dir.path(), limits);
    let mut samples: Vec<_> = (0..6).map(|i| sample("a", i * 10, i, false, 1)).collect();
    samples.push(sample("a", 1, 100, true, 1));
    samples.push(sample("a", 2, 101, true, 1));
    samples.push(sample("b", 5, 1, false, 1));
    store.offer(batch(samples));
    store.flush();
    let a = store.read("a", 0, i64::MAX, 100).unwrap();
    let seqs: Vec<_> = a.samples.iter().map(|s| s.body["seq"].clone()).collect();
    assert_eq!(seqs, vec![json!(101), json!(3), json!(4), json!(5)]);
    assert_eq!(store.read("b", 0, i64::MAX, 100).unwrap().samples.len(), 1);
}

#[test]
fn the_retention_drops_what_is_older_than_it() {
    let dir = tempfile::tempdir().unwrap();
    let limits = DiagnosticsLimits {
        retention: Duration::from_secs(60),
        ..DiagnosticsLimits::default()
    };
    let store = store(dir.path(), limits);
    store.offer(batch(vec![
        sample("a", 1, 1, false, 1_000),
        sample("a", 2, 2, false, 100_000),
    ]));
    store.retain(100_000);
    store.flush();
    let left = store.read("a", 0, i64::MAX, 100).unwrap();
    assert_eq!(left.samples.len(), 1);
    assert_eq!(left.samples[0].stored_ms, 100_000);
}

#[test]
fn the_bound_sheds_the_oldest() {
    let dir = tempfile::tempdir().unwrap();
    let limits = DiagnosticsLimits {
        keep_samples: 10_000,
        max_bytes: 0,
        ..DiagnosticsLimits::default()
    };
    let store = store(dir.path(), limits);
    store.offer(batch(
        (0..100).map(|i| sample("a", i, i, false, i)).collect(),
    ));
    store.retain(1_000);
    store.flush();
    assert!(
        store
            .read("a", 0, i64::MAX, 1_000)
            .unwrap()
            .samples
            .is_empty()
    );
}

#[test]
fn another_layout_or_an_unreadable_file_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(DIAGNOSTICS_FILE);
    {
        let store = DiagnosticsStore::open(&path, DiagnosticsLimits::default()).unwrap();
        store.offer(batch(vec![sample("a", 1, 1, false, 1)]));
        store.flush();
    }
    {
        let (conn, layout) = sql::open(&path).unwrap();
        assert_eq!(layout, DIAGNOSTICS_LAYOUT);
        conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    }
    let store = DiagnosticsStore::open(&path, DiagnosticsLimits::default()).unwrap();
    assert!(!store.holds("a").unwrap(), "another layout starts empty");
    drop(store);
    std::fs::write(&path, b"not a database at all, not at all, not at all").unwrap();
    let store = DiagnosticsStore::open(&path, DiagnosticsLimits::default()).unwrap();
    store.offer(batch(vec![sample("b", 1, 1, false, 1)]));
    store.flush();
    assert!(store.holds("b").unwrap());
}

#[test]
fn the_schema_is_held_to_the_layout_number() {
    // A change of a table or an index must move the layout number: update both together.
    use sha2::Digest as _;
    let digest = hex::encode(sha2::Sha256::digest(DIAGNOSTICS_SCHEMA.as_bytes()));
    assert_eq!(DIAGNOSTICS_LAYOUT, 1);
    let expected = "8f2d1a104e10e740";
    assert_eq!(
        &digest[..16],
        expected,
        "the schema changed: move DIAGNOSTICS_LAYOUT and this digest"
    );
}
