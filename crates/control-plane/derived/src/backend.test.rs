use super::*;
use crate::directory::{HintState, Owner};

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

const SANDBOX: &str = "ar1-tenant01-0000000000000000000000001-tagaaaaa";

fn entry(v: Version) -> Entry {
    Entry {
        sandbox_id: SANDBOX.to_owned(),
        data_plane_address: "https://n:1".to_owned(),
        state: HintState::Paused,
        warm: None,
        version: v,
    }
}

#[tokio::test]
async fn a_key_expires_its_ttl_after_the_publish_that_last_wrote_or_matched_it() {
    let b = MemoryBackend::new(0);
    assert_eq!(
        b.publish("k", &entry(version(0, "a", 1)), 10)
            .await
            .unwrap(),
        Answer::Written
    );
    b.advance(9_000);
    assert_eq!(
        b.publish("k", &entry(version(0, "a", 1)), 10)
            .await
            .unwrap(),
        Answer::Unchanged
    );
    b.advance(9_000);
    assert!(
        b.read("k", SANDBOX).await.unwrap().is_some(),
        "the match renewed it"
    );
    b.advance(500);
    assert_eq!(
        b.publish("k", &entry(version(0, "a", 0)), 10)
            .await
            .unwrap(),
        Answer::Unchanged
    );
    b.advance(1_000);
    assert!(
        b.read("k", SANDBOX).await.unwrap().is_none(),
        "an older publish renews nothing"
    );
    assert!(b.keys().is_empty());
    assert_eq!(
        b.remove("k", &version(0, "a", 9)).await.unwrap(),
        Answer::Unchanged
    );
}

#[tokio::test]
async fn removals_and_conflicts_follow_the_rule() {
    let b = MemoryBackend::new(0);
    b.publish("k", &entry(version(2, "a", 5)), 60)
        .await
        .unwrap();
    assert_eq!(
        b.publish("k", &entry(version(2, "b", 9)), 60)
            .await
            .unwrap(),
        Answer::Conflict
    );
    assert_eq!(
        b.remove("k", &version(2, "b", 9)).await.unwrap(),
        Answer::Conflict
    );
    assert_eq!(
        b.remove("k", &version(2, "a", 4)).await.unwrap(),
        Answer::Unchanged
    );
    assert_eq!(
        b.remove("k", &version(2, "a", 5)).await.unwrap(),
        Answer::Written
    );
    assert!(b.read("k", SANDBOX).await.unwrap().is_none());
}

#[tokio::test]
async fn a_deadline_write_is_a_compare_and_set_on_the_fence() {
    let b = MemoryBackend::new(0);
    let write = |fence, replace, set: &[(&str, &str)], remove: &[&str]| DeadlineWrite {
        fence,
        replace,
        set: set
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        remove: remove.iter().map(|k| (*k).to_owned()).collect(),
    };
    assert!(
        b.write_deadlines("d", &write(2, false, &[("s1", "x")], &[]))
            .await
            .unwrap()
    );
    assert!(
        !b.write_deadlines("d", &write(1, false, &[("s1", "lower")], &[]))
            .await
            .unwrap()
    );
    assert!(
        b.write_deadlines("d", &write(2, false, &[("s2", "y")], &["s1"]))
            .await
            .unwrap()
    );
    let fields = b.read_deadlines("d").await.unwrap();
    assert_eq!(
        fields,
        vec![
            ("__fence".to_owned(), "2".to_owned()),
            ("s2".to_owned(), "y".to_owned())
        ]
    );
    assert!(
        b.write_deadlines("d", &write(3, true, &[("s3", "z")], &[]))
            .await
            .unwrap()
    );
    let fields = b.read_deadlines("d").await.unwrap();
    assert_eq!(
        fields,
        vec![
            ("__fence".to_owned(), "3".to_owned()),
            ("s3".to_owned(), "z".to_owned())
        ]
    );
    assert!(b.read_deadlines("other").await.unwrap().is_empty());
}

#[tokio::test]
async fn planted_failures_answer_unavailable_then_clear() {
    let b = MemoryBackend::new(7);
    b.fail_next(2);
    assert!(b.now_ms().await.unwrap_err().retryable());
    assert!(b.read("k", SANDBOX).await.is_err());
    assert_eq!(b.now_ms().await.unwrap(), 7);
}
