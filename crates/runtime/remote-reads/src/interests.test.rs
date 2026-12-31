use std::time::Duration;

use agentrun_identity::{ObjectDigest, TenantId};
use tokio::time::Instant;

use super::*;

fn digest(n: u32) -> ObjectDigest {
    ObjectDigest::of_bytes(&n.to_be_bytes())
}

fn interest(n: u32) -> Interest {
    Interest {
        digest: digest(n),
        kind: InterestKind::Manifest,
        blob: "memory".to_owned(),
        tenant: Some(TenantId::parse("t0a1b2c3").unwrap()),
        artifact: None,
    }
}

fn digests(post: &[Interest]) -> std::collections::BTreeSet<ObjectDigest> {
    post.iter().map(|interest| interest.digest).collect()
}

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn a_new_digest_is_posted_while_two_hundred_wait_that_no_node_holds() {
    let t0 = Instant::now();
    let mut pool = Interests::default();
    for n in 0..200 {
        pool.note(interest(n), t0);
    }
    let first = pool.post(t0);
    assert_eq!(first.len(), MAX_INTERESTS);
    // The post stands until the control process had the time to send it.
    assert_eq!(pool.post(t0 + Duration::from_millis(200)), first);

    let at = t0 + Duration::from_millis(300);
    pool.note(interest(1_000), at);
    assert!(digests(&pool.post(at)).contains(&digest(1_000)));

    // The others get their turn: each is posted, though none is ever answered.
    let mut posted = digests(&first);
    for n in 1..=8 {
        posted.extend(digests(&pool.post(at + POST_EVERY * n)));
    }
    assert_eq!(posted.len(), 201);
}

#[test]
fn a_digest_with_a_holder_is_asked_about_again_before_its_hints_end() {
    let t0 = Instant::now();
    let mut pool = Interests::default();
    pool.note(interest(1), t0);
    assert_eq!(pool.post(t0).len(), 1);
    let until = t0 + Duration::from_secs(120);
    let later = t0 + Duration::from_millis(300);
    assert_eq!(
        pool.answered(&digest(1), until, later),
        Some(Duration::from_millis(300)),
        "its first holder"
    );
    assert_eq!(pool.answered(&digest(1), until, later), None);
    assert_eq!(pool.answered(&digest(99), until, later), None);
    assert!(
        pool.post(t0).is_empty(),
        "an answered digest leaves at once"
    );
    let read_until = |pool: &mut Interests, until: u64| {
        for second in 0..until {
            pool.read_again(&digest(1), t0 + SECOND * u32::try_from(second).unwrap());
        }
    };
    read_until(&mut pool, 74);
    assert!(pool.post(t0 + SECOND * 74).is_empty());
    assert_eq!(pool.post(t0 + SECOND * 75).len(), 1);

    // One nobody reads is forgotten.
    let idle = t0 + SECOND * 73 + IDLE;
    assert!(pool.post(idle).is_empty());
    assert_eq!(pool.counts().tracked, 0);
}

#[test]
fn a_full_pool_lets_the_digest_go_that_was_read_longest_ago() {
    let t0 = Instant::now();
    let mut pool = Interests::default();
    let tracked = u32::try_from(TRACKED).unwrap();
    for n in 0..tracked {
        pool.note(interest(n), t0);
    }
    // The first one is read again, so the second is the oldest.
    pool.note(interest(0), t0 + SECOND * 2);
    pool.note(interest(tracked), t0 + SECOND * 2);
    assert_eq!(
        pool.counts(),
        InterestCounts {
            tracked: TRACKED,
            crowded_out: 1,
            without_tenant: 0
        }
    );
    assert!(pool.noted.contains_key(&digest(0)));
    assert!(!pool.noted.contains_key(&digest(1)));
    assert_eq!(pool.noted.len(), pool.by_read.len());
}

#[test]
fn a_manifest_read_for_no_tenant_is_counted_and_a_document_needs_none() {
    let now = Instant::now();
    let mut pool = Interests::default();
    pool.note(
        Interest {
            tenant: None,
            ..interest(1)
        },
        now,
    );
    assert!(pool.post(now).is_empty());
    assert_eq!(pool.counts().without_tenant, 1);
    let document = Interest {
        tenant: None,
        kind: InterestKind::Document,
        ..interest(2)
    };
    pool.note(document.clone(), now);
    assert_eq!(pool.post(now), vec![document]);
}

#[tokio::test(start_paused = true)]
async fn a_digest_that_enters_wakes_the_writer_of_the_record_and_a_known_one_does_not() {
    let mut pool = Interests::default();
    let noticed = pool.noticed();
    let within = Duration::from_millis(1);
    pool.note(interest(1), Instant::now());
    assert!(
        tokio::time::timeout(within, noticed.notified())
            .await
            .is_ok()
    );
    pool.note(interest(1), Instant::now() + SECOND);
    assert!(
        tokio::time::timeout(within, noticed.notified())
            .await
            .is_err()
    );
}
