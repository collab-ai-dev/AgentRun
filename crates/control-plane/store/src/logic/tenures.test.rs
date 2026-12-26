use std::sync::Arc;

use super::*;
use crate::backend::sqlite::SqliteDatabase;
use crate::backend::{Access, Database, ManualClock};
use crate::{CallBounds, Store};

fn setup() -> (Store, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::new(100_000));
    let db = Database::Sqlite(SqliteDatabase::open_in_memory(clock.clone()).unwrap());
    (Store::new(db, CallBounds::default()), clock)
}

fn claim_as(db: &Store, holder: &str, ttl: u64) -> ReapLease {
    let request = ReapLeaseClaim {
        holder: holder.to_owned(),
        lease_ttl_secs: ttl,
        release: None,
    };
    db.call_blocking(Access::Write, &|tx| claim(tx, "cell", &request))
        .unwrap()
}

#[test]
fn the_first_claim_starts_tenure_one() {
    let (db, _) = setup();
    let lease = claim_as(&db, "w1", 15);
    assert_eq!(lease.fence, 1);
    assert_eq!(lease.holder, "w1");
    assert_eq!(lease.lease_until, 115_000);
    assert_eq!(lease.observer_resumed_at, 100_000);
    assert_eq!(lease.cell_id, "cell");
}

#[test]
fn the_incumbent_renews_and_only_its_lease_moves() {
    let (db, clock) = setup();
    claim_as(&db, "w1", 15);
    clock.advance(5_000);
    let lease = claim_as(&db, "w1", 15);
    assert_eq!(lease.fence, 1);
    assert_eq!(lease.lease_until, 120_000);
    assert_eq!(lease.observer_resumed_at, 100_000);
}

#[test]
fn another_holder_gets_no_lease_until_the_lease_passes() {
    let (db, clock) = setup();
    claim_as(&db, "w1", 15);
    clock.advance(10_000);
    let lease = claim_as(&db, "w2", 15);
    assert_eq!(lease.holder, "w1", "the answer names the incumbent");
    assert_eq!(lease.fence, 1);
    clock.advance(5_000);
    let lease = claim_as(&db, "w2", 15);
    assert_eq!(lease.holder, "w2");
    assert_eq!(lease.fence, 2);
    assert_eq!(lease.observer_resumed_at, 115_000);
    // The old holder returning after expiry starts yet another tenure.
    clock.advance(20_000);
    let lease = claim_as(&db, "w1", 15);
    assert_eq!(lease.fence, 3);
}

#[test]
fn a_fence_is_current_only_while_its_lease_lives() {
    let (db, clock) = setup();
    claim_as(&db, "w1", 15);
    db.call_blocking(Access::Write, &|tx| {
        check_fence(tx, "cell", 1, Some("w1")).map(drop)
    })
    .unwrap();
    let stale = db
        .call_blocking(Access::Write, &|tx| {
            check_fence(tx, "cell", 2, None).map(drop)
        })
        .unwrap_err();
    assert_eq!(stale.refusal(), Some(Refusal::LifecycleConflict));
    let other = db
        .call_blocking(Access::Write, &|tx| {
            check_fence(tx, "cell", 1, Some("w2")).map(drop)
        })
        .unwrap_err();
    assert_eq!(other.refusal(), Some(Refusal::LifecycleConflict));
    let none = db
        .call_blocking(Access::Write, &|tx| {
            check_fence(tx, "nothing", 1, None).map(drop)
        })
        .unwrap_err();
    assert_eq!(none.refusal(), Some(Refusal::LifecycleConflict));
    clock.advance(15_000);
    let expired = db
        .call_blocking(Access::Write, &|tx| {
            check_fence(tx, "cell", 1, None).map(drop)
        })
        .unwrap_err();
    assert_eq!(expired.refusal(), Some(Refusal::LifecycleConflict));
}

#[test]
fn an_empty_holder_is_refused() {
    let (db, _) = setup();
    let request = ReapLeaseClaim {
        holder: String::new(),
        lease_ttl_secs: 15,
        release: None,
    };
    let error = db
        .call_blocking(Access::Write, &|tx| claim(tx, "cell", &request))
        .unwrap_err();
    assert_eq!(error.refusal(), Some(Refusal::InvalidRequest));
}

/// A holder that stops ends its lease. Whoever claims next has a tenure at once, with a fence of
/// its own, and what the old holder still writes is refused.
#[test]
fn a_tenure_given_back_is_free_at_once_and_only_its_holder_gives_it_back() {
    let (db, clock) = setup();
    let give_back = |holder: &str| {
        let request = ReapLeaseClaim {
            holder: holder.to_owned(),
            lease_ttl_secs: 1,
            release: Some(true),
        };
        db.call_blocking(Access::Write, &|tx| claim(tx, "cell", &request))
    };
    let none = give_back("w1").unwrap_err();
    assert_eq!(none.refusal(), Some(Refusal::LifecycleConflict));

    claim_as(&db, "w1", 15);
    let other = give_back("w2").unwrap();
    assert!(!other.granted);
    assert_eq!((&*other.holder, other.lease_until), ("w1", 115_000));

    clock.advance(1_000);
    let given = give_back("w1").unwrap();
    assert!(!given.granted);
    assert_eq!((given.fence, given.lease_until), (1, 101_000));
    let write = |fence| {
        db.call_blocking(Access::Write, &|tx| {
            check_fence(tx, "cell", fence, None).map(drop)
        })
    };
    assert!(write(1).is_err());
    let next = claim_as(&db, "w2", 15);
    assert!(next.granted);
    assert_eq!((next.fence, next.observer_resumed_at), (2, 101_000));
    // Sent twice, or late, it takes nothing from the next holder.
    let late = give_back("w1").unwrap();
    assert_eq!((&*late.holder, late.lease_until), ("w2", 116_000));
    assert!(write(2).is_ok());
}
