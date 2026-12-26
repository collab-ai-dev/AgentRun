use NodeRestoreFenceOutcome as Outcome;
use NodeRestoreState as State;
use SettleAction::{Confirm, Fence, PassOver, Revert, Wait};

use super::*;

const YOUNG: Attempt = Attempt {
    age_ms: 1_999,
    lease_over: false,
    of_migration: false,
    answered: false,
};
const OLD: Attempt = Attempt {
    age_ms: 2_000,
    ..YOUNG
};

const EVERY: [Evidence; 12] = [
    Evidence::Withdrawn,
    Evidence::Shown,
    Evidence::Silent,
    Evidence::Unclear,
    Evidence::Status(State::Running),
    Evidence::Status(State::Restoring),
    Evidence::Status(State::Failed),
    Evidence::Status(State::Unknown),
    Evidence::Fenced(Outcome::Running),
    Evidence::Fenced(Outcome::Restoring),
    Evidence::Fenced(Outcome::Failed),
    Evidence::Fenced(Outcome::Fenced),
];

fn every(attempt: Attempt) -> Vec<SettleAction> {
    EVERY
        .iter()
        .map(|evidence| settle(*evidence, attempt, 2_000))
        .collect()
}

#[test]
fn each_answer_has_its_action() {
    let young = [
        PassOver, Confirm, PassOver, Wait, Confirm, Wait, Revert, Wait, Confirm, Wait, Revert,
        Revert,
    ];
    assert_eq!(every(YOUNG), young);
    // The replica's clock is behind the store's: the attempt is young, and not of any great age.
    let to_come = Attempt {
        age_ms: -5_000,
        ..YOUNG
    };
    assert_eq!(every(to_come), young);
    // Only an attempt that its target does not know grows out of the wait.
    let mut old = young;
    old[7] = Fence;
    assert_eq!(every(OLD), old);
    let over = Attempt {
        lease_over: true,
        ..YOUNG
    };
    assert_eq!(every(over), old);
}

#[test]
fn a_run_that_was_handed_out_is_not_passed_over_for_its_node_s_silence() {
    let handed_out = Attempt {
        answered: true,
        ..OLD
    };
    assert_eq!(settle(Evidence::Silent, handed_out, 2_000), Wait);
    assert_eq!(settle(Evidence::Withdrawn, handed_out, 2_000), PassOver);
}

#[test]
fn a_migration_s_restore_is_left_to_its_driver() {
    let of_migration = Attempt {
        of_migration: true,
        lease_over: true,
        ..OLD
    };
    assert_eq!(every(of_migration), [Wait; 12]);
}

#[test]
fn nothing_goes_back_to_the_archive_while_a_run_may_start() {
    // What the target could do next, for each evidence: a revert is right only where that is
    // nothing, or where the target itself is lost.
    for attempt in [YOUNG, OLD] {
        for evidence in EVERY {
            let may_run = matches!(
                evidence,
                Evidence::Shown
                    | Evidence::Unclear
                    | Evidence::Status(State::Running | State::Restoring | State::Unknown)
                    | Evidence::Fenced(Outcome::Running | Outcome::Restoring)
            );
            let action = settle(evidence, attempt, 2_000);
            assert!(
                !(may_run && matches!(action, Revert | PassOver)),
                "{evidence:?}: {action:?}"
            );
        }
    }
}

#[test]
fn a_target_is_silent_only_after_it_had_its_time_to_answer() {
    let unanswered = |count, for_ms| Unanswered { count, for_ms };
    let silent = |contact, asked| is_silent(contact, asked, 10_000);
    // A process that starts again refuses a few calls at once.
    assert!(!silent(Contact::Unseen, unanswered(1, 30_000)));
    assert!(!silent(Contact::Unseen, unanswered(50, 9_999)));
    assert!(silent(Contact::Unseen, unanswered(3, 10_000)));
    // Its last frame is old already: one question is enough, and none is not.
    assert!(!silent(Contact::Stale, unanswered(0, 0)));
    assert!(silent(Contact::Stale, unanswered(1, 0)));
    // It speaks: the calls that fail say nothing of its runs.
    assert!(!silent(Contact::Live, unanswered(500, 900_000)));
}
