#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use agentrun_identity::Uuid;

use super::*;

fn budget(on_timeout: OnTimeout) -> RoundsBudget {
    RoundsBudget {
        max_rounds: 8,
        residual_bytes: 32 << 20,
        residual: Duration::from_millis(200),
        budget: Duration::from_secs(30),
        on_timeout,
    }
}

fn taken(pages: u64, ms: u64) -> Taken {
    Taken {
        pages,
        disk_bytes: 0,
        copied: Duration::from_millis(ms / 2),
        took: Duration::from_millis(ms),
        offer: RoundOffer::Held,
    }
}

fn handoff(plan: serde_json::Value, running: bool) -> HandoffRecord {
    HandoffRecord {
        plan,
        migration: Uuid::from_bytes([1; 16]),
        running,
        stop_timeout_secs: 120,
        stopped_at_ms: 0,
        running_deadline_ms: None,
    }
}

#[test]
fn a_plan_states_its_budget_of_rounds() {
    let plan = serde_json::json!({
        "mode": {
            "kind": "running",
            "stop_timeout_secs": 120,
            "rounds": {
                "max_rounds": 8,
                "residual_mib": 32,
                "residual_ms": 200,
                "budget_secs": 30,
                "on_timeout": "force_complete"
            }
        }
    });
    let budget = RoundsBudget::of(&handoff(plan.clone(), true)).unwrap();
    assert_eq!(budget.max_rounds, 8);
    assert_eq!(budget.residual_bytes, 32 << 20);
    assert_eq!(budget.residual, Duration::from_millis(200));
    assert_eq!(budget.budget, Duration::from_secs(30));
    assert_eq!(budget.on_timeout, OnTimeout::ForceComplete);
    // A paused handoff, or a plan with no rounds, takes none.
    assert!(RoundsBudget::of(&handoff(plan, false)).is_none());
    let none = serde_json::json!({ "mode": { "kind": "running", "stop_timeout_secs": 120 } });
    assert!(RoundsBudget::of(&handoff(none, true)).is_none());
    let abort = serde_json::json!({ "mode": { "rounds": {
        "max_rounds": 2, "residual_mib": 1, "residual_ms": 1, "budget_secs": 1, "on_timeout": "abort"
    } } });
    assert_eq!(
        RoundsBudget::of(&handoff(abort, true)).unwrap().on_timeout,
        OnTimeout::Abort
    );
}

#[test]
fn the_stop_rules_end_the_rounds_as_the_table_says() {
    let b = budget(OnTimeout::Abort);
    let s = Duration::from_secs(1);
    // No round yet: the rounds go on.
    assert_eq!(rounds_end(&b, &[], s, false), None);
    // converged: small and quick; small but slow is not convergence.
    assert_eq!(
        rounds_end(&b, &[taken(100_000, 900), taken(8_000, 150)], s, false),
        Some(RoundsEnd::Converged)
    );
    assert_eq!(
        rounds_end(&b, &[taken(100_000, 900), taken(8_000, 250)], s, false),
        None
    );
    // Convergence wins over every other end.
    assert_eq!(
        rounds_end(&b, &[taken(10, 10)], Duration::from_secs(60), true),
        Some(RoundsEnd::Converged)
    );
    // deepest: no chain has room.
    assert_eq!(
        rounds_end(&b, &[taken(100_000, 900)], s, true),
        Some(RoundsEnd::Deepest)
    );
    // A small round of memory whose guest writes to its disk all the while is none to stop after.
    let writes = |mib: u64| Taken {
        disk_bytes: mib << 20,
        ..taken(1_000, 150)
    };
    assert_eq!(
        rounds_end(&b, &[taken(1_000, 150)], s, false),
        Some(RoundsEnd::Converged)
    );
    assert_eq!(rounds_end(&b, &[writes(400)], s, false), None);
    assert_eq!(
        rounds_end(&b, &[writes(400), writes(390), writes(380)], s, false),
        Some(RoundsEnd::Stalled)
    );
    // most_rounds.
    let shrinking: Vec<Taken> = (0..8).map(|i| taken(200_000 - i * 20_000, 300)).collect();
    assert_eq!(
        rounds_end(&b, &shrinking, s, false),
        Some(RoundsEnd::MostRounds)
    );
    // stalled: three rounds, each of the last two above 90 percent of the one before.
    assert_eq!(
        rounds_end(
            &b,
            &[taken(100_000, 300), taken(95_000, 300), taken(91_000, 300)],
            s,
            false
        ),
        Some(RoundsEnd::Stalled)
    );
    assert_eq!(
        rounds_end(
            &b,
            &[taken(100_000, 300), taken(95_000, 300), taken(80_000, 300)],
            s,
            false
        ),
        None
    );
    // out_of_time: the next round, as long as the last, would end past the budget.
    assert_eq!(
        rounds_end(&b, &[taken(100_000, 5_000)], Duration::from_secs(26), false),
        Some(RoundsEnd::OutOfTime)
    );
    assert_eq!(
        rounds_end(&b, &[taken(100_000, 3_000)], Duration::from_secs(26), false),
        None
    );
}

#[test]
fn a_round_that_the_target_did_not_take_ends_the_rounds_only_where_no_other_can_run() {
    let b = budget(OnTimeout::ForceComplete);
    let s = Duration::from_secs(1);
    for offer in [RoundOffer::Missed, RoundOffer::Late] {
        let missed = |pages, ms| Taken {
            offer,
            ..taken(pages, ms)
        };
        // Small and quick, or no smaller than the ones before: the next brings it to the target.
        assert_eq!(rounds_end(&b, &[missed(10, 10)], s, false), None);
        assert_eq!(rounds_end(&b, &[missed(10, 10); 3], s, false), None);
        // The time that the target was waited for is none that the next round takes.
        let slow = Taken {
            copied: Duration::from_secs(2),
            ..missed(100_000, 20_000)
        };
        let at = Duration::from_secs;
        assert_eq!(rounds_end(&b, &[slow], at(27), false), None);
        let end = |elapsed, deepest| rounds_end(&b, &[slow], elapsed, deepest);
        assert_eq!(end(at(28), false), Some(RoundsEnd::OutOfTime));
        assert_eq!(end(at(1), true), Some(RoundsEnd::Deepest));
        let most = [missed(10, 10); 8];
        assert_eq!(rounds_end(&b, &most, s, false), Some(RoundsEnd::MostRounds));
    }
}

#[test]
fn the_record_is_written_whole_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let rounds = dir.path().join("rounds");
    assert_eq!(RoundsRecord::read(&rounds).unwrap(), None);
    let record = RoundsRecord {
        checkpoint: "c".into(),
        rounds: 2,
        in_flight: true,
        memory_chain: Some("sha256:00".into()),
    };
    record.write(&rounds).unwrap();
    assert_eq!(RoundsRecord::read(&rounds).unwrap(), Some(record));
    fs::write(rounds.join(RECORD_FILE), b"{").unwrap();
    assert!(RoundsRecord::read(&rounds).is_err());
    let checkpoint = dir.path().join("vm-op");
    assert_eq!(rounds_dir(&checkpoint), dir.path().join(".vm-op.rounds"));
    fs::create_dir_all(rounds_dir(&checkpoint)).unwrap();
    remove_rounds(&checkpoint);
    assert!(!rounds_dir(&checkpoint).exists());
}
