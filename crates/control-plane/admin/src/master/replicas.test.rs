use agentrun_internal_api::models::{ActiveAnchor, AnchorReplica, ArchivedAnchor};

use super::*;
use crate::testkit::{Rig, node_record};
use std::time::Duration;

fn replicated(id: &str, owner: u128) -> SandboxAnchor {
    SandboxAnchor::ActiveAnchor(ActiveAnchor {
        sandbox_id: id.to_owned(),
        owner: node_record("n1", owner, true).instance,
        replica: Some(AnchorReplica::default()),
        ..ActiveAnchor::default()
    })
}

#[tokio::test]
async fn only_a_withdrawn_owner_s_replicas_are_restored() {
    let rig = Rig::new();
    let held = rig.hold().await;
    {
        let mut s = rig.store.state.lock();
        s.replicated.insert(
            agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
            vec![replicated("a", 1), replicated("b", 1)],
        );
        s.replicated.insert(
            agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(2)),
            vec![replicated("c", 2)],
        );
    }
    let registry = Registry::from_records(vec![
        node_record("n1", 1, false),
        node_record("n1", 2, true),
    ]);
    let mut memory = ReplicaMemory::default();
    let round = run(&rig.ctx, &rig.api, &registry, &mut memory, held);
    assert_eq!(round.await.unwrap(), 2);
    assert_eq!(
        rig.api.state.lock().recovered,
        vec!["a".to_owned(), "b".to_owned()]
    );
}

#[tokio::test]
async fn a_round_restores_at_most_sixty_four() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let many: Vec<SandboxAnchor> = (0..100)
        .map(|i| replicated(&format!("s{i:03}"), 1))
        .collect();
    rig.store.state.lock().replicated.insert(
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        many,
    );
    let registry = Registry::from_records(vec![node_record("n1", 1, false)]);
    let mut memory = ReplicaMemory::default();
    let round = run(&rig.ctx, &rig.api, &registry, &mut memory, held);
    assert_eq!(round.await.unwrap(), PER_ROUND);
}

/// A cell whose withdrawn incarnations `1..=owners` left replicas behind.
struct Lost {
    rig: Rig,
    registry: Registry,
    memory: ReplicaMemory,
}

fn owner(n: u128) -> agentrun_identity::Uuid {
    agentrun_identity::Uuid::from_bytes(n.to_be_bytes())
}

impl Lost {
    fn of(owners: u128) -> Self {
        let withdrawn = |n| node_record("n1", n, false);
        Lost {
            rig: Rig::live(crate::config::Settings::default()),
            registry: Registry::from_records((1..=owners).map(withdrawn).collect()),
            memory: ReplicaMemory::default(),
        }
    }

    fn holds(&self, n: u128, ids: impl Iterator<Item = String>) {
        let anchors = ids.map(|id| replicated(&id, n)).collect();
        self.rig
            .store
            .state
            .lock()
            .replicated
            .insert(owner(n), anchors);
    }

    fn refuse(&self, ids: impl Iterator<Item = String>) {
        let refused = ids.map(|id| (id, InternalErrorCode::CapacityUnavailable));
        self.rig.api.state.lock().recover_refused = refused.collect();
    }

    /// One round, 5 s after the last. What was restored has another owner then.
    async fn round(&mut self) -> usize {
        self.rig.clock.advance(5_000);
        let (held, before) = (self.rig.hold().await, self.asked());
        let (ctx, api) = (&self.rig.ctx, &self.rig.api);
        let round = run(ctx, api, &self.registry, &mut self.memory, held);
        let accepted = round.await.unwrap();
        let api = self.rig.api.state.lock();
        let asked = &api.recovered[before..];
        for anchors in self.rig.store.state.lock().replicated.values_mut() {
            anchors.retain(|anchor| {
                let id = crate::testkit::id_of(anchor);
                api.recover_refused.contains_key(&id) || !asked.contains(&id)
            });
        }
        accepted
    }

    fn asked(&self) -> usize {
        self.rig.api.state.lock().recovered.len()
    }
}

#[tokio::test(start_paused = true)]
async fn restores_that_are_refused_hold_up_nobody() {
    let mut lost = Lost::of(2);
    let bad = || (0..80).map(|n| format!("a{n:02}"));
    lost.holds(1, bad().chain((0..40).map(|n| format!("b{n:02}"))));
    lost.holds(2, (0..10).map(|n| format!("c{n:02}")));
    lost.refuse(bad());
    let mut accepted = Vec::new();
    for _ in 0..3 {
        accepted.push(lost.round().await);
    }
    assert_eq!(accepted.iter().sum::<usize>(), 50, "{accepted:?}");
    let refused = &lost.rig.ctx.metrics.recoveries_refused_total;
    assert_eq!(
        refused.get(ReplicaRefusal::Capacity),
        80,
        "each waits after the first"
    );
    assert_eq!(lost.rig.ctx.metrics.replicas_waiting.value(), 80);
}

#[tokio::test(start_paused = true)]
async fn a_refused_restore_waits_longer_each_time_and_is_asked_for_again() {
    let mut lost = Lost::of(1);
    lost.holds(1, ["a".to_owned()].into_iter());
    lost.refuse(["a".to_owned()].into_iter());
    let mut rounds = Vec::new();
    for round in 0..60 {
        let before = lost.asked();
        lost.round().await;
        if lost.asked() > before {
            rounds.push(round);
        }
    }
    // After 10, 20, 40, 80 s, by rounds of 5 s.
    assert_eq!(rounds, [0, 2, 6, 14, 30]);
    // A node with room joins.
    lost.refuse(std::iter::empty());
    let mut accepted = 0;
    for _ in 0..32 {
        accepted += lost.round().await;
    }
    assert_eq!(accepted, 1);
}

#[tokio::test(start_paused = true)]
async fn an_owner_without_replicas_is_read_seldom() {
    let mut lost = Lost::of(500);
    lost.holds(500, ["last".to_owned()].into_iter());
    assert_eq!(lost.round().await, 1);
    lost.round().await;
    let read = lost.rig.store.state.lock().replicated_reads;
    for _ in 0..5 {
        lost.round().await;
    }
    assert_eq!(lost.rig.store.state.lock().replicated_reads, read);
    assert!(read <= 502, "{read}");
    // The one whose sandbox was restored is looked at again each minute, for it may come back.
    for _ in 0..12 {
        lost.round().await;
    }
    assert_eq!(lost.rig.store.state.lock().replicated_reads, read + 1);
    // All are read every 10 to 20 minutes, and not at once.
    let mut most = 0;
    let before = lost.rig.store.state.lock().replicated_reads;
    for _ in 0..240 {
        let last = lost.rig.store.state.lock().replicated_reads;
        lost.round().await;
        most = most.max(lost.rig.store.state.lock().replicated_reads - last);
    }
    let read = lost.rig.store.state.lock().replicated_reads - before;
    assert!((499..1_050).contains(&read), "{read}");
    assert!(most < 30, "{most}");
}

/// Every target refused the restore, so the store holds an archive that nobody paused.
#[tokio::test(start_paused = true)]
async fn an_archive_that_a_failed_restore_left_is_restored_again() {
    let mut lost = Lost::of(1);
    lost.holds(1, ["a".to_owned()].into_iter());
    lost.rig.api.state.lock().recover_refused =
        [("a".to_owned(), InternalErrorCode::Restoring)].into();
    assert_eq!(lost.round().await, 1, "it goes on without the call");
    let refused = &lost.rig.ctx.metrics.recoveries_refused_total;
    assert_eq!(refused.get(ReplicaRefusal::Conflict), 0);

    // It has a target, and is listed no more.
    let anchors = &lost.rig.store.state;
    anchors.lock().replicated.insert(owner(1), Vec::new());
    lost.refuse(std::iter::empty());
    for _ in 0..12 {
        assert_eq!(lost.round().await, 0);
    }
    let archive = |wanted| {
        SandboxAnchor::ArchivedAnchor(ArchivedAnchor {
            sandbox_id: if wanted { "a" } else { "paused" }.to_owned(),
            source: node_record("n1", 1, false).instance,
            resume_wanted: Some(wanted),
            ..ArchivedAnchor::default()
        })
    };
    let back = vec![archive(true), archive(false)];
    (lost.rig.store.state.lock().replicated).insert(owner(1), back);
    let mut accepted = 0;
    for _ in 0..13 {
        accepted += lost.round().await;
    }
    assert_eq!(accepted, 1);
    let asked = lost.rig.api.state.lock().recovered.clone();
    assert_eq!(asked, ["a", "a"], "a paused sandbox stays paused");
}

/// The time of the step runs out while nobody answers: the next one asks for the others.
#[tokio::test(start_paused = true)]
async fn a_round_that_is_cut_goes_on_with_the_next_ones() {
    let mut lost = Lost::of(1);
    lost.holds(1, (0..48).map(|n| format!("s{n:02}")));
    lost.rig.api.state.lock().answers_take = Duration::from_secs(3_600);
    for _ in 0..3 {
        let round = lost.round();
        assert!(
            tokio::time::timeout(Duration::from_secs(1), round)
                .await
                .is_err()
        );
    }
    let asked = lost.rig.api.state.lock().recovered.clone();
    let names: BTreeSet<_> = asked.iter().collect();
    assert_eq!((asked.len(), names.len()), (48, 48));
}
