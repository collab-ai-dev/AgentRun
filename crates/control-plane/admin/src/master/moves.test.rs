use std::sync::Arc;

use super::*;
use crate::testkit::{Rig, node_record};

/// The restores of a lost node take their step's time; the handoffs and evacuations have theirs.
#[tokio::test(start_paused = true)]
async fn a_step_that_waits_for_restores_ends_with_its_time() {
    let rig = Rig::live(crate::config::Settings::default());
    rig.hold().await;
    let lost = node_record("n1", 1, false);
    {
        let mut store = rig.store.state.lock();
        let anchor = agentrun_internal_api::models::ActiveAnchor {
            sandbox_id: "s1".to_owned(),
            owner: lost.instance.clone(),
            replica: Some(Default::default()),
            ..Default::default()
        };
        let anchor = agentrun_internal_api::models::SandboxAnchor::ActiveAnchor(anchor);
        (store.replicated).insert(lost.instance.instance_uid, vec![anchor]);
        store.registry = vec![lost];
    }
    rig.api.state.lock().answers_take = Duration::from_secs(3_600);
    let round = MoveRound::new(Arc::clone(&rig.ctx));
    let start = tokio::time::Instant::now();
    // The tenure is renewed meanwhile, as its own loop does.
    let renew = async {
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_secs(5)).await;
            rig.hold().await;
        }
    };
    let (ended, ()) = tokio::join!(
        async {
            let ended = round.round().await;
            (ended.is_ok(), start.elapsed())
        },
        renew
    );
    assert_eq!(ended, (true, BUDGET));
    assert_eq!(rig.ctx.metrics.steps_cut_total.get(Step::Replicas), 1);
}

#[tokio::test]
async fn a_round_needs_the_tenure() {
    let rig = Rig::new();
    assert!(MoveRound::new(Arc::clone(&rig.ctx)).round().await.is_err());
}
