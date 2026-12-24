use std::sync::Arc;

use super::*;
use crate::testkit::{Rig, node_record};

#[tokio::test]
async fn a_claim_that_finds_another_holder_releases_what_was_held() {
    let rig = Rig::new();
    let worker = Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7());
    assert_eq!(worker.claim().await, Claim::Acquired { fence: 1 });
    rig.clock.advance(16_000);
    rig.take_over();
    assert_eq!(worker.claim().await, Claim::Elsewhere);
    assert_eq!(rig.facts.state.lock().released, 1);
}

/// A sum over the replicas counts the holder alone.
#[tokio::test]
async fn the_warm_profiles_have_series_at_the_holder_alone() {
    use agentrun_internal_api::models::StoreWarmProfile;
    use agentrun_metrics::MetricFamily;

    let rig = Rig::new();
    rig.store.state.lock().policy.revision = 1;
    rig.store.state.lock().policy.warm_profiles = vec![StoreWarmProfile {
        tenant_id: "tenant01".to_owned(),
        id: "p1".to_owned(),
        count: 1,
        ..StoreWarmProfile::default()
    }];
    let targets = || {
        let mut series = 0;
        let family: &dyn MetricFamily = &rig.ctx.metrics.warm_target;
        family.visit(&mut |_, _| series += 1);
        series
    };
    let worker = Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7());
    worker.warm().await;
    assert_eq!(targets(), 0, "no tenure yet");
    worker.claim().await;
    worker.warm().await;
    assert_eq!(targets(), 1);
    rig.clock.advance(16_000);
    rig.take_over();
    assert_eq!(worker.claim().await, Claim::Elsewhere);
    assert_eq!(targets(), 0);
}

#[tokio::test]
async fn the_holder_loops_run_only_while_the_tenure_is_held() {
    let rig = Rig::new();
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    let worker = Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7());
    worker.master().await;
    assert_eq!(rig.store.state.lock().prunes, 0);
    worker.claim().await;
    worker.master().await;
    assert_eq!(rig.store.state.lock().prunes, 1);
}

#[tokio::test]
async fn run_stops_on_shutdown() {
    let rig = Rig::new();
    let worker = Arc::new(Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7()));
    worker.run(async {}).await;
    assert!(!rig.ctx.tenure.holds());
}

/// Migrations that nobody answers for hold up the moves alone.
#[tokio::test(start_paused = true)]
async fn a_slow_move_does_not_delay_the_judgement() {
    use agentrun_internal_api::models::{HandoffRecovery, SandboxAnchor};

    let rig = Rig::live(crate::config::Settings::default());
    rig.store.state.lock().registry = vec![node_record("n1", 1, true)];
    rig.store.state.lock().handoffs = vec![HandoffRecovery {
        sandbox_id: "s1".to_owned(),
        anchor: SandboxAnchor::ArchivedAnchor(Default::default()),
        ..HandoffRecovery::default()
    }];
    rig.api.state.lock().answers_take = Duration::from_secs(3_600);
    let worker = Arc::new(Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7()));
    let minute = tokio::time::sleep(Duration::from_secs(60));
    worker.run(minute).await;
    let rounds = |which| rig.ctx.metrics.rounds_total.get(which);
    assert!(rounds(Loop::Moves) <= 5, "{}", rounds(Loop::Moves));
    assert!(rounds(Loop::Master) >= 11, "{}", rounds(Loop::Master));
    assert!(rounds(Loop::Contacts) >= 11, "{}", rounds(Loop::Contacts));
}

/// The tenure goes while a round waits for a node that never answers: the round ends with it, and
/// the claims go on in their time.
#[tokio::test(start_paused = true)]
async fn a_lost_tenure_ends_the_round_that_waits() {
    let rig = Rig::live(crate::config::Settings::default());
    let registry = vec![node_record("n1", 1, true)];
    rig.store.state.lock().registry = registry.clone();
    let hangs = ("n1".to_owned(), Duration::from_secs(3_600));
    rig.nodes.state.lock().answers_take = [hangs].into();
    let worker = Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7());
    worker.claim().await;
    let registry = crate::registry::Registry::from_records(registry);
    rig.facts.state.lock().views = crate::testkit::speaking(&rig, &registry).views;
    let start = tokio::time::Instant::now();
    let lose = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let state = &rig.store.state;
        state.lock().tenure = Some(("admin-b".to_owned(), 9, i64::MAX, 0));
        assert_eq!(worker.claim().await, Claim::Elsewhere);
    };
    tokio::join!(worker.master(), lose);
    assert_eq!(start.elapsed(), Duration::from_secs(1));
    assert_eq!(rig.facts.state.lock().released, 1);
}

/// A stop does not wait for the rounds, however long their calls take.
#[tokio::test(start_paused = true)]
async fn a_stop_ends_a_round_that_waits() {
    let rig = Rig::live(crate::config::Settings::default());
    rig.store.state.lock().handoffs = vec![agentrun_internal_api::models::HandoffRecovery {
        sandbox_id: "s1".to_owned(),
        anchor: agentrun_internal_api::models::SandboxAnchor::ArchivedAnchor(Default::default()),
        ..Default::default()
    }];
    rig.api.state.lock().answers_take = Duration::from_secs(3_600);
    let worker = Arc::new(Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7()));
    let start = tokio::time::Instant::now();
    worker.run(tokio::time::sleep(Duration::from_secs(7))).await;
    // And the second after which the tenure goes back.
    assert_eq!(start.elapsed(), Duration::from_secs(8));
    assert_eq!(rig.api.state.lock().advanced.len(), 1);
}

/// A replica that stops ends its lease, so the next one holds the tenure at its next claim and
/// not when the lease runs out. One that did not hold it leaves the holder's lease alone.
#[tokio::test(start_paused = true)]
async fn a_stop_gives_the_tenure_back() {
    let rig = Rig::live(crate::config::Settings::default());
    let holder = Arc::new(Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7()));
    let clock: Arc<dyn crate::clock::Clock> = rig.clock.clone();
    let ttl = Duration::from_secs(15);
    let next = crate::tenure::Tenure::new("default".to_owned(), "w2".to_owned(), ttl, clock);
    let while_it_runs = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        next.claim(&rig.store).await
    };
    let seen = Arc::new(parking_lot::Mutex::new(None));
    let kept = Arc::clone(&seen);
    holder
        .run(async { *kept.lock() = Some(while_it_runs.await) })
        .await;
    assert_eq!(*seen.lock(), Some(Claim::Elsewhere));
    let claimed = next.claim(&rig.store).await;
    assert_eq!(claimed, Claim::Acquired { fence: 2 });

    let standby = Arc::new(Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7()));
    let stops = tokio::time::sleep(Duration::from_secs(1));
    standby.run(stops).await;
    assert_eq!(next.claim(&rig.store).await, Claim::Renewed);
}

/// A process whose loop hangs is started again; one that holds no tenure is not.
#[tokio::test(start_paused = true)]
async fn a_loop_that_ends_no_round_makes_the_process_dead_and_a_standby_is_live() {
    let minutes = |n: u64| Duration::from_secs(60 * n);
    let standby = Rig::live(crate::config::Settings::default());
    standby.store.state.lock().tenure = Some(("admin-b".to_owned(), 9, i64::MAX, 0));
    let worker = Arc::new(Worker::new(
        Arc::clone(&standby.ctx),
        ProcessEpoch::new_v7(),
    ));
    let running = tokio::spawn(Arc::clone(&worker).run(tokio::time::sleep(minutes(30))));
    tokio::time::sleep(minutes(29)).await;
    assert_eq!(worker.is_live(), Ok(()));
    running.await.unwrap();

    // The store takes the claims, and never answers what the judgement asks first.
    let rig = Rig::live(crate::config::Settings::default());
    rig.store.state.lock().registry_takes = minutes(600);
    let worker = Arc::new(Worker::new(Arc::clone(&rig.ctx), ProcessEpoch::new_v7()));
    let running = tokio::spawn(Arc::clone(&worker).run(tokio::time::sleep(minutes(4))));
    tokio::time::sleep(minutes(2)).await;
    assert_eq!(worker.is_live(), Ok(()), "a round may wait for a slow call");
    tokio::time::sleep(minutes(1)).await;
    let dead = worker.is_live();
    assert_eq!(dead, Err("a loop ended no round in its time"));
    running.await.unwrap();
}
