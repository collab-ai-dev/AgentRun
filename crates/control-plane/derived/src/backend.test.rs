use super::*;
use crate::directory::{HintState, Owner, Version};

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

/// What the store answers to one change of the key `k` that lives `ttl` seconds.
async fn put(b: &MemoryBackend, change: Change, ttl: u64) -> Answer {
    let answers = b.write_directory(&[("k".to_owned(), change)], ttl).await;
    answers.unwrap().remove(0).unwrap()
}

fn publish(v: Version) -> Change {
    Change::Publish(entry(v))
}

fn remove(v: Version) -> Change {
    Change::Remove {
        sandbox_id: SANDBOX.to_owned(),
        version: v,
    }
}

#[tokio::test]
async fn a_key_expires_its_ttl_after_the_publish_that_last_wrote_or_matched_it() {
    let b = MemoryBackend::new(0);
    assert_eq!(
        put(&b, publish(version(0, "a", 1)), 10).await,
        Answer::Written
    );
    b.advance(9_000);
    assert_eq!(
        put(&b, publish(version(0, "a", 1)), 10).await,
        Answer::Unchanged
    );
    b.advance(9_000);
    assert!(
        b.read("k", SANDBOX).await.unwrap().is_some(),
        "the match renewed it"
    );
    b.advance(500);
    assert_eq!(
        put(&b, publish(version(0, "a", 0)), 10).await,
        Answer::Unchanged
    );
    b.advance(1_000);
    assert!(
        b.read("k", SANDBOX).await.unwrap().is_none(),
        "an older publish renews nothing"
    );
    assert!(b.keys().is_empty());
    assert_eq!(
        put(&b, remove(version(0, "a", 9)), 60).await,
        Answer::Unchanged
    );
}

#[tokio::test]
async fn removals_and_conflicts_follow_the_rule() {
    let b = MemoryBackend::new(0);
    put(&b, publish(version(2, "a", 5)), 60).await;
    assert_eq!(
        put(&b, publish(version(2, "b", 9)), 60).await,
        Answer::Conflict
    );
    assert_eq!(
        put(&b, remove(version(2, "b", 9)), 60).await,
        Answer::Conflict
    );
    assert_eq!(
        put(&b, remove(version(2, "a", 4)), 60).await,
        Answer::Unchanged
    );
    assert_eq!(
        put(&b, remove(version(2, "a", 5)), 60).await,
        Answer::Written
    );
    assert!(b.read("k", SANDBOX).await.unwrap().is_none());
}

#[tokio::test]
async fn a_deadline_write_is_a_compare_and_set_on_the_fence_and_the_rows() {
    let b = MemoryBackend::new(0);
    let write = async |fence, over, set: &[(&str, &str)], remove: &[&str]| {
        let write = DeadlineWrite {
            fence,
            over,
            set: set
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            remove: remove.iter().map(|k| (*k).to_owned()).collect(),
        };
        b.write_deadlines("d", &write).await.unwrap()
    };
    let field = |k: &str, v: &str| (k.to_owned(), v.to_owned());
    let rows = async |key: &str| b.deadline_rows(&[key.to_owned()]).await.unwrap()[0];
    let written = DeadlineAnswer::Written;
    assert_eq!(write(2, None, &[("s1", "x")], &[]).await, written);
    let lower = write(1, None, &[("s1", "lower")], &[]).await;
    assert_eq!(lower, DeadlineAnswer::Fenced);
    assert_eq!(write(2, Some(1), &[("s2", "y")], &["s1"]).await, written);
    assert_eq!(
        b.read_deadlines("d").await.unwrap(),
        [field("__fence", "2"), field("s2", "y")]
    );
    // A difference against other rows than the hash holds changes nothing.
    let other = write(2, Some(2), &[("s4", "w")], &[]).await;
    assert_eq!((other, rows("d").await), (DeadlineAnswer::NotAsKnown, 1));
    assert_eq!(write(3, None, &[("s3", "z")], &[]).await, written);
    assert_eq!(
        b.read_deadlines("d").await.unwrap(),
        [field("__fence", "3"), field("s3", "z")]
    );
    assert!(b.read_deadlines("other").await.unwrap().is_empty());
    assert_eq!(rows("other").await, 0);
    assert!(!b.drop_deadlines("d", 2).await.unwrap(), "an older fence");
    assert!(b.drop_deadlines("d", 3).await.unwrap());
    assert!(b.read_deadlines("d").await.unwrap().is_empty());
}

#[tokio::test]
async fn planted_failures_answer_unavailable_then_clear() {
    let b = MemoryBackend::new(7);
    b.fail_next(2);
    assert!(b.now_ms().await.unwrap_err().retryable());
    assert!(b.read("k", SANDBOX).await.is_err());
    assert_eq!(b.now_ms().await.unwrap(), 7);
}

#[tokio::test]
async fn the_replicas_that_said_so_lately_live() {
    let b = MemoryBackend::new(100_000);
    assert_eq!(b.beat("r", "a", true, 1_000).await.unwrap(), 1);
    b.advance(600);
    assert_eq!(b.beat("r", "b", true, 1_000).await.unwrap(), 2);
    b.advance(600);
    assert_eq!(b.beat("r", "b", true, 1_000).await.unwrap(), 1);
    assert_eq!(b.beat("r", "b", false, 1_000).await.unwrap(), 0);
    assert!(NoBackend.beat("r", "a", true, 1_000).await.is_err());
}

#[tokio::test]
async fn an_announced_generation_only_rises_within_its_history() {
    let b = MemoryBackend::new(0);
    assert!(b.announce("g", "e", 5).await.unwrap());
    assert!(!b.announce("g", "e", 5).await.unwrap());
    assert!(!b.announce("g", "e", 4).await.unwrap());
    let marks = Mutex::new(Vec::new());
    let note = |mark: &str| marks.lock().push(mark.to_owned());
    let story = async {
        tokio::task::yield_now().await;
        assert!(b.announce("g", "e", 6).await.unwrap());
        tokio::task::yield_now().await;
        // The store was put back: its history is another one, and its generation lower.
        assert!(b.announce("g", "f", 2).await.unwrap());
        tokio::task::yield_now().await;
    };
    tokio::select! {
        biased;
        _ = b.hear("g", &note) => unreachable!("the memory of a test never ends a subscription"),
        () = story => {}
    }
    assert_eq!(*marks.lock(), ["e.5", "e.6", "f.2"]);
    assert!(NoBackend.announce("g", "e", 1).await.is_err());
    assert!(NoBackend.hear("g", &note).await.is_err());
}
