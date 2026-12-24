use agentrun_internal_api::models::{ActiveAnchor, ArchivedAnchor, HandoffAttempt, PendingRestore};

use super::*;
use crate::clock::Clock;
use crate::testkit::Rig;
use std::time::Duration;

/// The recovery of `id` at its `attempts`th attempt, which the store assigned at `assigned_at`.
fn recovery(id: &str, attempts: usize, assigned_at: i64) -> HandoffRecovery {
    HandoffRecovery {
        sandbox_id: id.to_owned(),
        migration_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(attempts as u128 + 1)),
        attempts: vec![HandoffAttempt::default(); attempts],
        anchor: SandboxAnchor::ActiveAnchor(ActiveAnchor {
            pending: Some(PendingRestore {
                assigned_at,
                ..PendingRestore::default()
            }),
            ..ActiveAnchor::default()
        }),
        ..HandoffRecovery::default()
    }
}

#[test]
fn an_attempt_waits_ten_seconds_from_its_assignment() {
    let mut memory = HandoffMemory::default();
    let r = recovery("s1", 1, 0);
    assert!(!memory.due(&r, 9_999));
    assert!(memory.due(&r, 10_000));
    memory.advanced("s1", 1, 10_000);
    assert!(!memory.due(&r, 19_999), "it goes on");
    assert!(memory.due(&r, 20_000));
    // The next attempt has its own wait.
    assert!(!memory.due(&recovery("s1", 2, 15_000), 20_000));
    assert!(memory.due(&recovery("s1", 2, 5_000), 15_000));
}

#[test]
fn a_recovery_that_waits_for_no_target_is_advanced_at_once() {
    let archived = HandoffRecovery {
        anchor: SandboxAnchor::ArchivedAnchor(ArchivedAnchor::default()),
        ..recovery("s1", 1, 0)
    };
    let mut memory = HandoffMemory::default();
    assert!(memory.due(&archived, 1));
    memory.advanced("s1", 1, 1);
    assert!(!memory.due(&archived, 10_000), "no node had room");
    assert!(memory.due(&archived, 10_001));
}

#[tokio::test]
async fn due_handoffs_are_advanced_through_an_api_server() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let now = rig.clock.now_ms();
    rig.store.state.lock().handoffs = vec![recovery("s1", 1, now)];
    let mut memory = HandoffMemory::default();
    assert_eq!(run(&rig.ctx, &rig.api, &mut memory, held).await.unwrap(), 0);
    rig.clock.advance(10_000);
    let held = rig.hold().await;
    // The holder of a new tenure does not wait again.
    let mut memory = HandoffMemory::default();
    assert_eq!(run(&rig.ctx, &rig.api, &mut memory, held).await.unwrap(), 1);
    assert_eq!(
        rig.api.state.lock().advanced,
        vec![agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2))]
    );
    // The wait restarts after an advance.
    assert_eq!(run(&rig.ctx, &rig.api, &mut memory, held).await.unwrap(), 0);
}

/// Those that a cut round did not come to go first in the next one.
#[tokio::test(start_paused = true)]
async fn each_round_begins_with_those_that_waited_longest() {
    let rig = Rig::live(crate::config::Settings::default());
    let old = rig.clock.now_ms() - 60_000;
    let handoff = |n: usize| HandoffRecovery {
        migration_id: agentrun_identity::Uuid::from_bytes((n as u128).to_be_bytes()),
        ..recovery(&format!("s{n:02}"), 1, old)
    };
    rig.store.state.lock().handoffs = (0..40).map(handoff).collect();
    rig.api.state.lock().answers_take = Duration::from_secs(3_600);
    let mut memory = HandoffMemory::default();
    for _ in 0..3 {
        rig.clock.advance(12_000);
        let held = rig.hold().await;
        let round = run(&rig.ctx, &rig.api, &mut memory, held);
        assert!(
            tokio::time::timeout(Duration::from_secs(1), round)
                .await
                .is_err()
        );
    }
    let asked = rig.api.state.lock().advanced.clone();
    let first: BTreeSet<_> = asked[..40].iter().collect();
    assert_eq!((asked.len(), first.len()), (48, 40));
}
