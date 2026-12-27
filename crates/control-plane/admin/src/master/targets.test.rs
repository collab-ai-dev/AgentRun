use agentrun_internal_api::models::{
    DistributionLevel, PushedToolkit, RegisteredStartupRef, RegisteredTemplateRef,
    TemplateTargetPush, ToolsImage, ToolsRelease,
};

use super::*;
use crate::testkit::{Rig, node_record, pass_time, speaking};

/// A release of `images` and `kernels`, each a digest.
fn release(state: ToolsReleaseState, images: &[&str], kernels: &[&str]) -> ToolsRelease {
    let image = |digest: &&str| ToolsImage {
        digest: (*digest).to_owned(),
        ..ToolsImage::default()
    };
    let kernel = |digest: &&str| ToolsKernel {
        digest: (*digest).to_owned(),
        ..ToolsKernel::default()
    };
    ToolsRelease {
        state,
        images: images.iter().map(image).collect(),
        kernels: Some(kernels.iter().map(kernel).collect()),
        ..ToolsRelease::default()
    }
}

#[test]
fn a_file_of_two_releases_is_pushed_once_and_none_of_a_retired_one() {
    let releases = ToolsReleases {
        releases: vec![
            release(ToolsReleaseState::Active, &["b", "c"], &["f"]),
            release(ToolsReleaseState::Staged, &["a", "c"], &["f", "c"]),
            release(ToolsReleaseState::Retired, &["d"], &["d"]),
        ],
    };
    let (images, kernels) = tools_of(&releases);
    let images: Vec<&str> = images.iter().map(|image| image.digest.as_str()).collect();
    let kernels: Vec<&str> = kernels.iter().map(|k| k.digest.as_str()).collect();
    assert_eq!((images, kernels), (vec!["b", "c", "a"], vec!["f", "c"]));
}

#[test]
fn the_revision_rises_only_when_the_set_changes() {
    let mut m = TargetsMemory::default();
    assert!(m.adopt(TargetSet::default()));
    assert_eq!(m.revision(), 1);
    assert!(!m.adopt(TargetSet::default()));
    assert_eq!(m.revision(), 1);
    let next = TargetSet {
        toolkits: Some(vec![PushedToolkit::default()]),
        ..TargetSet::default()
    };
    assert!(m.adopt(next));
    assert_eq!(m.revision(), 2);
}

#[tokio::test]
async fn each_node_is_pushed_until_it_holds_the_current_set() {
    let rig = Rig::new();
    let held = rig.hold().await;
    rig.store.state.lock().distributed = vec![RegisteredTemplateRef {
        artifact_id: "tpl".to_owned(),
        ..RegisteredTemplateRef::default()
    }];
    let policies = Policies::default();
    let mut memory = TargetsMemory::default();
    let mut registry = Registry::from_records(vec![
        node_record("n1", 1, true),
        node_record("n2", 2, false),
    ]);
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    {
        let pushes = rig.nodes.state.lock().pushes.clone();
        assert_eq!(pushes.len(), 1, "only admitted nodes are pushed");
        assert_eq!(pushes[0].1.fence, held.fence);
        assert_eq!(pushes[0].1.revision, 1);
        assert_eq!(pushes[0].1.templates.len(), 1);
    }
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(
        rig.nodes.state.lock().pushes.len(),
        1,
        "an unchanged set is not pushed again"
    );

    // A node that joins is told in the round that sees it.
    registry = Registry::from_records(vec![node_record("n1", 1, true), node_record("n3", 3, true)]);
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.nodes.state.lock().pushes.len(), 2);

    // A changed set goes to every node, at the next revision.
    rig.store.state.lock().toolkits = vec![PushedToolkit::default()];
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    let pushes = rig.nodes.state.lock().pushes.clone();
    assert_eq!(pushes.len(), 4);
    assert!(pushes[2..].iter().all(|(_, p)| p.revision == 2));
}

#[tokio::test]
async fn a_failed_push_is_tried_again_after_a_pause() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let policies = Policies::default();
    let mut memory = TargetsMemory::default();
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    rig.nodes.state.lock().push_fails.insert("n1".to_owned());
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    rig.nodes.state.lock().push_fails.clear();
    let facts = speaking(&rig, &registry);
    let soon = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
    soon.await.unwrap();
    assert_eq!(rig.nodes.state.lock().pushes.len(), 0, "too soon");
    rig.clock.advance(AGAIN.0.as_millis() as i64);
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.nodes.state.lock().pushes.len(), 1);
}

#[tokio::test]
async fn a_node_that_started_again_is_told_and_one_that_left_is_forgotten() {
    let rig = Rig::new();
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let mut round = async |records: Vec<agentrun_internal_api::models::NodeRecord>| {
        let registry = Registry::from_records(records);
        let facts = speaking(&rig, &registry);
        let held = rig.hold().await;
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        round.await.unwrap();
        let held: Vec<_> = memory.acked.keys().map(|node| node.instance_uid).collect();
        (rig.nodes.state.lock().pushes.len(), held)
    };
    let (old, new) = (node_record("n1", 1, true), node_record("n1", 11, true));
    let (first, second) = (old.instance.instance_uid, new.instance.instance_uid);
    assert_eq!(round(vec![old]).await, (1, vec![first]));
    assert_eq!(round(vec![new]).await, (2, vec![second]));
    assert_eq!(round(Vec::new()).await, (2, Vec::new()));
}

/// A control process that starts again keeps its incarnation, and holds no set until it is told.
#[tokio::test]
async fn a_node_that_is_heard_on_another_stream_is_told_again() {
    let rig = Rig::new();
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let registry = Registry::from_records(vec![node_record("n1", 1, true)]);
    let mut round = async |stream: Option<u64>| {
        let mut facts = speaking(&rig, &registry);
        match stream {
            Some(stream) => facts.views[0].stream = stream,
            None => facts.views[0].open = false,
        }
        let held = rig.hold().await;
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        round.await.unwrap();
        let pushes = rig.nodes.state.lock().pushes.len();
        (pushes, rig.ctx.metrics.nodes_without_targets.get(()))
    };
    assert_eq!(round(Some(1)).await, (1, 1));
    assert_eq!(round(Some(1)).await, (1, 0));
    // While it is silent it may still hold the set.
    assert_eq!(round(None).await, (1, 0));
    assert_eq!(round(Some(2)).await, (2, 1));
    assert_eq!(round(Some(2)).await, (2, 0));
}

/// The version's image is the same in all of them.
#[tokio::test]
async fn each_change_of_an_entry_and_each_release_that_comes_or_goes_is_pushed() {
    let rig = Rig::new();
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let registry = many(1);
    let mut round = async || {
        // The set is read again.
        let held = pass_time(&rig, 30_000).await;
        let facts = speaking(&rig, &registry);
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        round.await.unwrap();
        let nodes = rig.nodes.state.lock();
        (nodes.pushes.len(), nodes.targets["n0001"].clone())
    };
    rig.store.state.lock().distributed = vec![RegisteredTemplateRef {
        artifact_id: "tpl".to_owned(),
        manifest_digest: "sha256:00".to_owned(),
        ..RegisteredTemplateRef::default()
    }];
    assert_eq!(round().await.0, 1);
    assert_eq!(round().await.0, 1, "nothing changed");

    let checkpoint = RegisteredStartupRef {
        artifact_id: "ck".to_owned(),
        ..RegisteredStartupRef::default()
    };
    rig.store.state.lock().distributed[0].startups = vec![checkpoint];
    let (pushes, push) = round().await;
    assert_eq!((pushes, push.templates[0].startups.len()), (2, 1));

    rig.store.state.lock().distributed[0].level = DistributionLevel::Full;
    let (pushes, push) = round().await;
    assert_eq!(
        (pushes, push.templates[0].level),
        (3, DistributionLevel::Full)
    );

    let files = |push: &TemplateTargetPush| {
        let images = push
            .tools
            .iter()
            .flatten()
            .map(|image| image.digest.clone());
        let kernels = push.kernels.iter().flatten().map(|k| k.digest.clone());
        images.chain(kernels).collect::<Vec<_>>()
    };
    for (n, state, kernels, told) in [
        (4, ToolsReleaseState::Active, &["k1"][..], &["i", "k1"][..]),
        (
            5,
            ToolsReleaseState::Active,
            &["k1", "k2"],
            &["i", "k1", "k2"],
        ),
        (6, ToolsReleaseState::Retired, &["k1", "k2"], &[]),
    ] {
        rig.store.state.lock().releases = vec![release(state, &["i"], kernels)];
        let (pushes, push) = round().await;
        assert_eq!((pushes, push.revision), (n, n as u64));
        assert_eq!(files(&push), told);
    }
}

/// A push may be answered after the set moved on: the node holds what it answered.
#[test]
fn an_answer_to_an_older_push_is_not_the_current_set() {
    let node = NodeIdentity::of_key(&node_record("n1", 1, true).instance);
    let mut memory = TargetsMemory::default();
    memory.adopt(TargetSet::default());
    let pushed = memory.revision();
    memory.adopt(TargetSet {
        toolkits: Some(vec![PushedToolkit::default()]),
        ..TargetSet::default()
    });
    memory.answered(node.clone(), 1, Some((3, pushed)), Duration::ZERO);
    assert!(!memory.current(&node, Some(1), 3), "it is pushed again");
    memory.answered(
        node.clone(),
        1,
        Some((3, memory.revision())),
        Duration::ZERO,
    );
    assert!(memory.current(&node, Some(1), 3));
    assert!(
        !memory.current(&node, Some(1), 4),
        "the next tenure tells it again"
    );
}

#[tokio::test]
async fn a_policy_that_was_not_read_does_not_have_the_set_read_again() {
    let rig = Rig::new();
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let registry = Registry::default();
    let mut round = async |after: i64| {
        rig.clock.advance(after);
        let held = rig.hold().await;
        let facts = speaking(&rig, &registry);
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        round.await.unwrap();
        rig.store.state.lock().distributed_reads
    };
    rig.store.state.lock().policy.template_generation = 9;
    assert_eq!(round(0).await, 1);
    rig.store.state.lock().unavailable.insert("policy_snapshot");
    assert_eq!(round(10_000).await, 1);
    assert_eq!(round(19_999).await, 1);
    assert_eq!(round(1).await, 2, "thirty seconds old");
    // It is read again, and says what it said before.
    rig.store.state.lock().unavailable.clear();
    assert_eq!(round(5_000).await, 2);
}

/// One read that fails does not keep the rest of the set from a node: a cell whose toolkits do not
/// read still tells a node that joins of its templates, and the step says that it failed.
#[tokio::test]
async fn a_part_of_the_set_that_is_not_read_stands_as_it_was() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let template = |id: &str| RegisteredTemplateRef {
        artifact_id: id.to_owned(),
        ..RegisteredTemplateRef::default()
    };
    let toolkit = PushedToolkit::default();
    let nodes = |count: u128| {
        let names = (1..=count).map(|n| node_record(&format!("n{n}"), n, true));
        Registry::from_records(names.collect())
    };
    let mut round = async |count: u128, unread: &[&'static str]| {
        rig.store.state.lock().unavailable = unread.iter().copied().collect();
        let registry = nodes(count);
        let facts = speaking(&rig, &registry);
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        let ended = round.await;
        let pushes = std::mem::take(&mut rig.nodes.state.lock().pushes);
        (ended.is_ok(), pushes)
    };
    {
        let mut state = rig.store.state.lock();
        state.distributed = vec![template("one")];
        state.toolkits = vec![toolkit.clone()];
    }
    // No template was read yet: a push would have the node let go of those it holds.
    let (ended, pushes) = round(1, &["distributed_templates"]).await;
    assert!(!ended && pushes.is_empty(), "{pushes:?}");
    // No toolkit was read yet: the push says nothing of toolkits.
    let (ended, pushes) = round(1, &["pushed_toolkits"]).await;
    assert!(!ended);
    assert_eq!(pushes[0].1.templates, [template("one")]);
    assert_eq!(pushes[0].1.toolkits, None);
    let (ended, pushes) = round(1, &[]).await;
    assert!(ended);
    assert_eq!(pushes[0].1.toolkits, Some(vec![toolkit.clone()]));
    // What was read stands for the node that joins.
    let (ended, pushes) = round(2, &["pushed_toolkits"]).await;
    assert!(!ended);
    assert_eq!((pushes.len(), &*pushes[0].0), (1, "n2"));
    assert_eq!(pushes[0].1.toolkits, Some(vec![toolkit]));
}

#[tokio::test]
async fn the_set_is_read_again_on_a_new_generation_or_after_thirty_seconds() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let policies = Policies::default();
    let mut memory = TargetsMemory::default();
    let registry = Registry::default();
    rig.store.state.lock().policy.revision = 1;
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.store.state.lock().distributed_reads, 1);
    rig.store.state.lock().policy.template_generation = 9;
    rig.store.state.lock().policy.revision = 2;
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.store.state.lock().distributed_reads, 2);
    rig.clock.advance(30_000);
    let held = rig.hold().await;
    let facts = speaking(&rig, &registry);
    run(&rig.ctx, &registry, &facts, &policies, &mut memory, held)
        .await
        .unwrap();
    assert_eq!(rig.store.state.lock().distributed_reads, 3);
}

fn many(count: u128) -> Registry {
    let records = (1..=count).map(|n| node_record(&format!("n{n:04}"), n, true));
    Registry::from_records(records.collect())
}

#[tokio::test(start_paused = true)]
async fn a_takeover_tells_a_thousand_nodes_in_a_second_with_one_body() {
    let rig = Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let registry = many(1_000);
    let slow = |record: &agentrun_internal_api::models::NodeRecord| {
        (record.instance.node_id.clone(), Duration::from_millis(20))
    };
    rig.nodes.state.lock().answers_take = registry.records().map(slow).collect();
    let facts = speaking(&rig, &registry);
    let start = tokio::time::Instant::now();
    let mut memory = TargetsMemory::default();
    let policies = Policies::default();
    let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
    round.await.unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "{:?}",
        start.elapsed()
    );
    let nodes = rig.nodes.state.lock();
    assert_eq!(nodes.targets.len(), 1_000);
    let bodies: std::collections::BTreeSet<_> = nodes.push_bodies.iter().collect();
    assert_eq!(bodies.len(), 1, "encoded once");
    assert_eq!(rig.ctx.metrics.target_pushes_total.value(), 1_000);
}

/// Ten nodes of fifty take the connection and never answer; two rounds of a bounded time tell
/// everybody else, and a node that recovers is told once.
#[tokio::test(start_paused = true)]
async fn nodes_that_never_answer_hold_ten_places_and_nobody_up() {
    let rig = Rig::live(crate::config::Settings::default());
    let registry = many(50);
    let hangs = |n: u32| (format!("n{n:04}"), Duration::from_secs(3_600));
    rig.nodes.state.lock().answers_take = (1..=10).map(hangs).collect();
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let mut round = async || {
        let held = rig.hold().await;
        let facts = speaking(&rig, &registry);
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        let _ = tokio::time::timeout(Duration::from_secs(5), round).await;
    };
    round().await;
    assert_eq!(rig.nodes.state.lock().targets.len(), 40);
    rig.nodes.state.lock().answers_take.clear();
    round().await;
    round().await;
    assert_eq!(rig.nodes.state.lock().targets.len(), 50);
    assert_eq!(rig.nodes.state.lock().pushes.len(), 50, "each once");
}

/// A round's time serves a part of the cell: the next one begins with the rest.
#[tokio::test(start_paused = true)]
async fn two_cut_rounds_serve_a_cell_that_one_cannot() {
    let rig = Rig::live(crate::config::Settings::default());
    let registry = many(500);
    let slow = |record: &agentrun_internal_api::models::NodeRecord| {
        (record.instance.node_id.clone(), Duration::from_millis(100))
    };
    rig.nodes.state.lock().answers_take = registry.records().map(slow).collect();
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let mut round = async || {
        let held = rig.hold().await;
        let facts = speaking(&rig, &registry);
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        let _ = tokio::time::timeout(Duration::from_secs(1), round).await;
        rig.nodes.state.lock().targets.len()
    };
    let first = round().await;
    assert!((250..500).contains(&first), "{first}");
    assert_eq!(round().await, 500);
}

/// The node took the push and its answer was lost: the same push again is answered.
#[tokio::test]
async fn a_push_whose_answer_was_lost_is_sent_once_more() {
    let rig = Rig::new();
    let registry = many(1);
    (rig.nodes.state.lock().push_answers_lost).insert("n0001".to_owned());
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let mut pushes = Vec::new();
    for _ in 0..4 {
        let held = rig.hold().await;
        let facts = speaking(&rig, &registry);
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        round.await.unwrap();
        rig.clock.advance(5_000);
        pushes.push(rig.nodes.state.lock().pushes.len());
    }
    assert_eq!(pushes, [1, 2, 2, 2]);
    let failures = &rig.ctx.metrics.call_failures_total;
    assert_eq!(failures.get(Target::Node), 1);
}

/// The versions that the store had no room for are counted, until a later read has room.
#[tokio::test]
async fn the_versions_that_no_node_is_told_of_are_counted() {
    let rig = Rig::new();
    let registry = many(1);
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    for left_out in [0, 76, 0] {
        rig.store.state.lock().left_out = left_out;
        let held = pass_time(&rig, 30_000).await;
        let facts = speaking(&rig, &registry);
        let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
        round.await.unwrap();
        let counted = rig.ctx.metrics.templates_not_pushed.value();
        assert_eq!(counted, i64::from(left_out));
    }
    // Nothing of the set changed, so the node was told once.
    assert_eq!(rig.nodes.state.lock().targets.len(), 1);
}

/// A dead node costs no connection: it is told once it speaks again.
#[tokio::test]
async fn a_node_that_does_not_speak_is_not_called() {
    let rig = Rig::new();
    let held = rig.hold().await;
    let registry = many(2);
    let mut facts = speaking(&rig, &registry);
    facts.views[0].last_frame_ms = Some(0);
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
    round.await.unwrap();
    assert_eq!(rig.nodes.state.lock().targets.len(), 1);
    assert_eq!(rig.ctx.metrics.nodes_without_targets.value(), 2);
    let facts = speaking(&rig, &registry);
    let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
    round.await.unwrap();
    assert_eq!(rig.nodes.state.lock().targets.len(), 2);
}

/// Once the tenure is lost no further push begins.
#[tokio::test(start_paused = true)]
async fn no_push_starts_after_the_tenure_was_lost() {
    let rig = Rig::live(crate::config::Settings::default());
    let held = rig.hold().await;
    let registry = many(100);
    let slow = |record: &agentrun_internal_api::models::NodeRecord| {
        (record.instance.node_id.clone(), Duration::from_millis(100))
    };
    rig.nodes.state.lock().answers_take = registry.records().map(slow).collect();
    let facts = speaking(&rig, &registry);
    let (policies, mut memory) = (Policies::default(), TargetsMemory::default());
    let round = run(&rig.ctx, &registry, &facts, &policies, &mut memory, held);
    let lose = async {
        tokio::time::sleep(Duration::from_millis(50)).await;
        rig.ctx.tenure.drop_held();
    };
    let (round, ()) = tokio::join!(round, lose);
    round.unwrap();
    assert_eq!(rig.nodes.state.lock().pushes.len(), PUSHES);
}
