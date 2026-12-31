use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::ExecAccepted;

use super::*;
use crate::refusal::invalid;

fn accepted(id: u64) -> Remembered {
    Remembered {
        answer: AgentResponse::ExecAccepted(ExecAccepted {
            started: true,
            execution_id: id,
            input_credit: None,
        }),
        started: Some(id),
    }
}

#[test]
fn a_key_runs_once_and_answers_its_retries() {
    let mut table = RememberedTable::default();
    assert!(matches!(table.claim("k", [1; 32]), Claim::Run));
    let Claim::Wait(waiter) = table.claim("k", [1; 32]) else {
        panic!("the retry does not wait");
    };
    assert!(matches!(table.claim("k", [2; 32]), Claim::Conflict));
    table.finish("k", Outcome::Answer(accepted(3)), 64);
    assert_eq!(waiter.recv().unwrap(), Outcome::Answer(accepted(3)));
    assert!(matches!(table.claim("k", [1; 32]), Claim::Answer(r) if r == accepted(3)));
    assert!(matches!(table.claim("k", [2; 32]), Claim::Conflict));
}

#[test]
fn a_failure_that_changed_nothing_is_forgotten() {
    let mut table = RememberedTable::default();
    assert!(matches!(table.claim("k", [1; 32]), Claim::Run));
    table.finish("k", Outcome::Unchanged(invalid("no")), 0);
    assert!(matches!(table.claim("k", [2; 32]), Claim::Run));
}

#[test]
fn an_unknown_outcome_stays_indeterminate() {
    let mut table = RememberedTable::default();
    assert!(matches!(table.claim("k", [1; 32]), Claim::Run));
    table.finish("k", Outcome::Indeterminate, 0);
    assert!(matches!(table.claim("k", [1; 32]), Claim::Indeterminate));
    let error = crate::refusal::indeterminate("x");
    assert_eq!(error.code, AgentErrorCode::Indeterminate);
}

#[test]
fn the_bounds_evict_the_oldest_answer() {
    let mut table = RememberedTable::new(2, 100, 60);
    for (key, id) in [("a", 1), ("b", 2), ("c", 3)] {
        assert!(matches!(table.claim(key, [id as u8; 32]), Claim::Run));
        table.finish(key, Outcome::Answer(accepted(id)), 40);
    }
    assert_eq!(table.len(), 2);
    assert!(matches!(table.claim("a", [1; 32]), Claim::Run));
    // An answer past the largest is not remembered.
    table.finish("a", Outcome::Answer(accepted(1)), 61);
    assert!(matches!(table.claim("a", [9; 32]), Claim::Run));
}

#[test]
fn running_and_indeterminate_keys_are_never_evicted() {
    let mut table = RememberedTable::new(1, 100, 60);
    assert!(matches!(table.claim("a", [1; 32]), Claim::Run));
    assert!(matches!(table.claim("b", [1; 32]), Claim::Exhausted));
    table.finish("a", Outcome::Indeterminate, 0);
    assert!(matches!(table.claim("b", [1; 32]), Claim::Exhausted));
}

#[test]
fn a_clear_frees_every_key_that_does_not_run() {
    let mut table = RememberedTable::default();
    assert!(table.is_empty());
    assert!(matches!(table.claim("a", [1; 32]), Claim::Run));
    table.finish("a", Outcome::Answer(accepted(1)), 10);
    assert!(matches!(table.claim("b", [1; 32]), Claim::Run));
    assert!(matches!(table.claim("c", [1; 32]), Claim::Run));
    table.finish("c", Outcome::Indeterminate, 0);
    table.clear();
    assert_eq!(table.len(), 1);
}
