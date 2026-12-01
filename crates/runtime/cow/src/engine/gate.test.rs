use std::sync::Arc;

use super::*;

#[test]
fn an_update_applies_when_every_attached_engine_joined() {
    let gate = Gate::new();
    gate.attach().unwrap();
    gate.attach().unwrap();
    assert_eq!(gate.attached(), 3);
    assert_eq!(gate.join().unwrap(), Joined::Waiting);
    assert_eq!(gate.join().unwrap(), Joined::Waiting);
    assert_eq!(gate.join().unwrap(), Joined::Last);
    // Nothing joins while it applies.
    assert!(gate.join().is_err());
    gate.applied(true);
    for _ in 0..3 {
        gate.leave(true);
    }
    assert_eq!(gate.join().unwrap(), Joined::Waiting);
}

#[test]
fn mutated_clears_only_with_a_seal() {
    let gate = Gate::new();
    gate.mark_mutated();
    assert!(gate.mutated());
    assert_eq!(gate.join().unwrap(), Joined::Last);
    gate.applied(false);
    gate.leave(true);
    assert!(gate.mutated());
    assert_eq!(gate.join().unwrap(), Joined::Last);
    gate.applied(true);
    gate.leave(true);
    assert!(!gate.mutated());
}

#[test]
fn leaving_before_the_update_applied_supersedes_it() {
    let gate = Gate::new();
    gate.attach().unwrap();
    gate.attach().unwrap();
    assert_eq!(gate.join().unwrap(), Joined::Waiting);
    assert_eq!(gate.join().unwrap(), Joined::Waiting);
    gate.leave(false);
    // A late joiner of the superseded update is refused, so it never applies half joined.
    assert!(gate.join().is_err());
    gate.leave(false);
    // Every joined engine left: a new update may begin.
    assert_eq!(gate.join().unwrap(), Joined::Waiting);
}

#[test]
fn attach_is_bounded_and_refused_while_joined() {
    let gate = Gate::new();
    for _ in 1..MAX_ENGINES {
        gate.attach().unwrap();
    }
    assert!(gate.attach().is_err());
    gate.detach();
    assert_eq!(gate.join().unwrap(), Joined::Waiting);
    assert!(gate.attach().is_err());
    gate.leave(false);
    gate.attach().unwrap();
    assert!(gate.check_alone().is_err());
}

#[test]
fn exactly_one_of_many_concurrent_joiners_is_last() {
    for _ in 0..50 {
        let gate = Arc::new(Gate::new());
        for _ in 0..7 {
            gate.attach().unwrap();
        }
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let gate = gate.clone();
                std::thread::spawn(move || gate.join().unwrap())
            })
            .collect();
        let last = threads
            .into_iter()
            .map(|t| t.join().unwrap())
            .filter(|j| *j == Joined::Last)
            .count();
        assert_eq!(last, 1);
    }
}
