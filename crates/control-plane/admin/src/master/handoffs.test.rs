use agentrun_internal_api::models::HandoffAttempt;

use super::*;
use crate::testkit::Rig;

fn recovery(id: &str, attempts: usize) -> HandoffRecovery {
    HandoffRecovery {
        sandbox_id: id.to_owned(),
        migration_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(attempts as u128 + 1)),
        attempts: vec![HandoffAttempt::default(); attempts],
        ..HandoffRecovery::default()
    }
}

#[test]
fn an_attempt_waits_ten_seconds_from_when_it_was_seen() {
    let mut m = HandoffMemory::default();
    let r = recovery("s1", 1);
    assert!(!m.due(&r, 0));
    assert!(!m.due(&r, 9_999));
    assert!(m.due(&r, 10_000));
    // A new attempt starts its own wait.
    assert!(!m.due(&recovery("s1", 2), 10_001));
}

#[tokio::test]
async fn due_handoffs_are_advanced_through_an_api_server() {
    let rig = Rig::new();
    let held = rig.hold().await;
    rig.store.state.lock().handoffs = vec![recovery("s1", 1)];
    let mut memory = HandoffMemory::default();
    assert_eq!(run(&rig.ctx, &rig.api, &mut memory, held).await.unwrap(), 0);
    rig.clock.advance(10_000);
    let held = rig.hold().await;
    assert_eq!(run(&rig.ctx, &rig.api, &mut memory, held).await.unwrap(), 1);
    assert_eq!(
        rig.api.state.lock().advanced,
        vec![agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2))]
    );
    // The wait restarts after an advance.
    assert_eq!(run(&rig.ctx, &rig.api, &mut memory, held).await.unwrap(), 0);
}
