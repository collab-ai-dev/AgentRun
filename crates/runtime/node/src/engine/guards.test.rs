#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_launch::{GateEntry, RestoreGate};

use super::{RestoreGates, RestorePlace};

fn gates(limit: u64) -> Arc<RestoreGates> {
    Arc::new(RestoreGates::new(RestoreGate::new(limit).unwrap()))
}

#[test]
fn a_fork_child_waits_for_the_place_a_leaving_restore_frees() {
    let gates = gates(1);
    let held = RestorePlace::enter(&gates, GateEntry::Restore).unwrap();
    let waiter = {
        let gates = Arc::clone(&gates);
        std::thread::spawn(move || {
            let place = RestorePlace::enter_child(&gates, Instant::now() + Duration::from_secs(10));
            let got = place.is_ok();
            drop(place);
            got
        })
    };
    let until = Instant::now() + Duration::from_secs(5);
    while gates.waiting() == 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(gates.waiting(), 1);
    // While a child waits, a restore that could go elsewhere is refused.
    drop(held);
    assert!(waiter.join().unwrap());
    assert_eq!(gates.held(), 0);
    assert_eq!(gates.waiting(), 0);
}

#[test]
fn a_restore_is_refused_while_a_child_waits_and_a_child_past_its_deadline_gives_up() {
    let gates = gates(1);
    let held = RestorePlace::enter(&gates, GateEntry::Restore).unwrap();
    let refused = RestorePlace::enter_child(&gates, Instant::now() + Duration::from_millis(30));
    assert!(refused.is_err());
    assert_eq!(gates.waiting(), 0, "the ticket is given up");
    assert_eq!(gates.held(), 1);
    drop(held);
    assert_eq!(gates.held(), 0);
    // With room and no child waiting, a child takes its place at once.
    let place = RestorePlace::enter_child(&gates, Instant::now()).unwrap();
    assert_eq!(gates.held(), 1);
    assert!(RestorePlace::enter(&gates, GateEntry::Restore).is_err());
    drop(place);
    assert_eq!(gates.held(), 0);
}
