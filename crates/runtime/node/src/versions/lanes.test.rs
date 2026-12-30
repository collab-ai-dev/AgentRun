use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_identity::NodeTag;

use super::*;
use crate::versions::Failure;
use crate::versions::testing::{Far, version_id};

fn store(tenant: u64, disk: u128) -> SandboxId {
    let tenant = TenantId::from_value(tenant).unwrap();
    SandboxId::new(tenant, disk, NodeTag::from_value(7).unwrap())
}

fn next(lanes: &Lanes, now: u64) -> Option<SandboxId> {
    // The turn stays taken: only `done` gives it back.
    lanes.next_due(now).map(|work| work.sandbox)
}

#[test]
fn a_free_place_goes_to_the_tenant_with_the_fewest_turns() {
    let lanes = Lanes::default();
    // Eight disks of one tenant: it has every place while nobody else waits.
    for disk in 1..=8 {
        lanes.push(store(1, disk), disk as u64);
    }
    let turns: Vec<Work> = (0..LANES).map(|_| lanes.next_due(10).unwrap()).collect();
    let order: Vec<SandboxId> = turns.iter().map(|work| work.sandbox).collect();
    // Of its disks the one that is due the longest is first.
    assert_eq!(order, [1, 2, 3, 4].map(|disk| store(1, disk)));

    // Another tenant's one disk falls due: the next place is its own, though the others of the
    // first tenant waited longer.
    lanes.push(store(2, 1), 10);
    let mut turns = turns.into_iter();
    lanes.done(turns.next().unwrap(), None, 11);
    assert_eq!(next(&lanes, 11), Some(store(2, 1)));
    lanes.done(turns.next().unwrap(), Some(11), 11);
    // The disk that had its turn is behind those that waited.
    assert_eq!(next(&lanes, 11), Some(store(1, 5)));
    for disk in 6..=8 {
        assert_eq!(next(&lanes, 11), Some(store(1, disk)));
    }
    assert_eq!(next(&lanes, 11), Some(store(1, 2)));
    assert_eq!(next(&lanes, 11), None);
}

#[test]
fn one_store_has_one_turn_and_an_event_meanwhile_is_not_lost() {
    let lanes = Lanes::default();
    let one = store(1, 1);
    lanes.push(one, 5);
    lanes.push(one, 6);
    let work = lanes.next_due(6).unwrap();
    assert_eq!(next(&lanes, 6), None);
    // A version begins to wait after the turn has read which ones do.
    lanes.push(one, 7);
    lanes.done(work, None, 8);
    let work = lanes.next_due(8).unwrap();
    // Nothing waits: the store is gone from here, with all that was known of it.
    lanes.done(work, None, 9);
    assert!(lanes.sandboxes().is_empty());
}

#[test]
fn an_event_moves_no_wait_that_a_failure_set() {
    let lanes = Lanes::default();
    let one = store(1, 1);
    lanes.push(one, 0);
    let mut work = lanes.next_due(0).unwrap();
    let due = work
        .state
        .fail_for_test(version_id(1), Failure::Operator, 0);
    lanes.push(one, 1);
    lanes.done(work, Some(due), 2);
    lanes.push(one, 3);
    assert_eq!(next(&lanes, due - 1), None);
    assert_eq!(next(&lanes, due), Some(one));

    // The clock went back by a day: the wait was set by one that is wrong.
    let lanes = Lanes::default();
    let day = 86_400_000;
    lanes.push(one, day);
    assert_eq!(next(&lanes, 0), Some(one));
}

#[test]
fn a_delete_stops_the_turn_of_its_version_alone_and_the_send_that_runs() {
    let far = Far::default();
    let lanes = Lanes::default();
    let sandbox = version_id(1).sandbox();
    lanes.push(sandbox, 0);
    let work = lanes.next_due(0).unwrap();
    lanes.stop_version(version_id(1), &far);
    assert!(!work.stop().is_stopped());
    (work.began())(version_id(1));
    lanes.stop_version(version_id(2), &far);
    assert!(!work.stop().is_stopped());

    // The origin does not answer the send: only the end of the upload ends it.
    struct Hangs<'a>(&'a Lanes, &'a Far, AtomicUsize);
    impl VersionOrigin for Hangs<'_> {
        fn send(&self, _: &str, _: &Path, _: u64, _: &str, _: Duration) -> Result<(), SendRefused> {
            self.2.fetch_add(1, Ordering::SeqCst);
            self.0.stop_version(version_id(1), self.1);
            Ok(())
        }
        fn let_go(&self, _: &[String]) {}
    }
    let hangs = Hangs(&lanes, &far, AtomicUsize::new(0));
    let origin = work.origin(&hangs);
    let bound = Duration::from_secs(1);
    origin
        .send("objects/a.1", Path::new("/none"), 1, "", bound)
        .unwrap();
    assert!(work.stop().is_stopped());
    assert_eq!(*far.let_go.lock(), ["objects/a.1"]);
    // Nothing more is sent by a turn that is told to stop.
    origin
        .send("objects/b.1", Path::new("/none"), 1, "", bound)
        .unwrap_err();
    assert_eq!(hangs.2.load(Ordering::SeqCst), 1);
}

#[test]
fn eight_disks_have_four_turns_at_once_and_one_that_hangs_holds_one_place() {
    let far = Far::default();
    let lanes = Lanes::default();
    lanes.open();
    for disk in 1..=8 {
        lanes.push(store(1, disk), 0);
    }
    let (running, most, turned) = (
        AtomicUsize::new(0),
        AtomicUsize::new(0),
        AtomicUsize::new(0),
    );
    std::thread::scope(|scope| {
        for _ in 0..LANES {
            scope.spawn(|| {
                while let Some(work) = lanes.next(|| 0) {
                    let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                    most.fetch_max(now, Ordering::SeqCst);
                    if work.sandbox == store(1, 1) {
                        // It hangs until the process ends.
                        while !work.stop().is_stopped() {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    } else {
                        std::thread::sleep(Duration::from_millis(5));
                        turned.fetch_add(1, Ordering::SeqCst);
                    }
                    running.fetch_sub(1, Ordering::SeqCst);
                    lanes.done(work, None, 0);
                }
            });
        }
        while turned.load(Ordering::SeqCst) < 7 {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(lanes.sandboxes(), [store(1, 1)]);
        lanes.close(&far);
    });
    assert!(most.load(Ordering::SeqCst) <= LANES);
    assert!(lanes.next(|| 0).is_none());
}
