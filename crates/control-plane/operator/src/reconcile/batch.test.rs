use std::sync::Arc;

use agentrun_api::models::ErrorCode;
use serde_json::json;

use super::super::STABLE;
use super::super::testkit::{World, record, refusal, rest, said};
use super::*;
use crate::crd::BATCH_FINALIZER;

fn spec(replicas: u32, shard_size: u32) -> SandboxBatchSpec {
    SandboxBatchSpec {
        template: "owner/tpl".to_owned(),
        replicas,
        shard_size,
        ..SandboxBatchSpec::default()
    }
}

fn world(spec: SandboxBatchSpec) -> World {
    let mut b = SandboxBatch::new("b1", spec);
    b.metadata.namespace = Some("ns".to_owned());
    b.metadata.uid = Some("ub".to_owned());
    b.metadata.generation = Some(1);
    World::of(&b)
}

impl World {
    async fn batch_pass(&self) -> Outcome {
        let batch: SandboxBatch = self.kube.read();
        self.operator.batch(&batch).await.unwrap()
    }

    /// Passes until one settles.
    async fn settle(&self) {
        for _ in 0..100 {
            match self.batch_pass().await {
                Outcome::Settled => return,
                outcome => rest(outcome).await,
            }
        }
        panic!("the batch does not settle: {:?}", self.ready());
    }

    /// Lets the creates' window pass, and one pass see it.
    async fn outlast(&self) {
        tokio::time::sleep(Duration::from_secs(150)).await;
        assert_eq!(self.batch_pass().await, Outcome::Settled);
        assert!(self.batch_status().unsettled.is_empty());
    }

    fn batch_status(&self) -> crate::crd::SandboxBatchStatus {
        self.kube.read::<SandboxBatch>().status.unwrap_or_default()
    }

    fn scale(&self, replicas: u32) {
        self.kube.edit(|r| r["spec"]["replicas"] = json!(replicas));
    }

    /// The indexes of the replicas that live, in order.
    fn indexes(&self) -> Vec<u32> {
        let s = self.cell.0.lock();
        let mut all: Vec<u32> = s
            .lives
            .iter()
            .filter_map(|l| replica_index(&l.record, "ub"))
            .collect();
        all.sort_unstable();
        all
    }

    fn plant(&self, id: &str, index: u32) {
        let key = replica_key("ub", index);
        let labels = [
            (OPERATOR_KEY_LABEL, key.as_str()),
            (OPERATOR_BATCH_LABEL, "k8s:ub:1"),
        ];
        let mut planted = record(id, SandboxState::Running, &labels);
        planted.created_at_ms = u64::from(u32::MAX);
        self.cell.0.lock().add(planted, 0);
    }
}

fn upto(n: u32) -> Vec<u32> {
    (0..n).collect()
}

#[test]
fn a_shard_creates_the_lowest_missing_replicas() {
    let present: BTreeSet<u32> = [0, 1, 3].into_iter().collect();
    assert_eq!(next_shard(10, 4, &present), vec![2]);
    let present: BTreeSet<u32> = (0..4).collect();
    assert_eq!(next_shard(10, 4, &present), vec![4, 5, 6, 7]);
    assert_eq!(
        next_shard(300, 1000, &BTreeSet::new()).len(),
        128,
        "at most 128 a shard"
    );
    assert!(next_shard(4, 4, &(0..4).collect()).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_batch_creates_one_shard_a_pass_and_counts_its_running_replicas() {
    let w = world(spec(5, 2));
    assert_eq!(w.batch_pass().await, Outcome::Changing(SOON));
    assert_eq!(
        w.kube.0.lock().finalizers,
        vec![vec![BATCH_FINALIZER.to_owned()]]
    );
    {
        let s = w.cell.0.lock();
        assert_eq!((s.creates.len(), s.lists), (2, 0));
        let labels = s.creates[1].labels.clone().unwrap();
        assert_eq!(labels[OPERATOR_KEY_LABEL], "k8s:ub:1:1");
        assert_eq!(labels[OPERATOR_BATCH_LABEL], "k8s:ub:1");
    }
    assert_eq!(w.ready(), said("False", "BatchProgressing"));
    w.settle().await;
    assert_eq!(w.indexes(), upto(5));
    // What was sent stays on record until every list would show it.
    assert_eq!(w.batch_status().unsettled, upto(5));
    w.outlast().await;
    let status = w.batch_status();
    assert_eq!((status.ready, status.sandbox_ids.len()), (5, 5));
    assert_eq!((status.sent_through, status.unsettled.len()), (5, 0));
    assert_eq!(status.create_started_at, None);
    assert_eq!(w.ready(), said("True", "BatchReady"));

    let writes = w.kube.0.lock().status_writes;
    assert_eq!(w.batch_pass().await, Outcome::Settled);
    assert_eq!(w.kube.0.lock().status_writes, writes);
}

#[tokio::test(start_paused = true)]
async fn a_shard_of_128_is_made_sixteen_at_once() {
    let w = world(spec(128, 128));
    w.cell.0.lock().create_takes = Duration::from_millis(500);
    let started = tokio::time::Instant::now();
    w.settle().await;
    assert!(started.elapsed() < Duration::from_secs(6));
    let s = w.cell.0.lock();
    assert_eq!(s.most_on_their_way as usize, BATCH_CREATES);
    assert_eq!(s.lives.len(), 128);
}

#[tokio::test(start_paused = true)]
async fn all_batches_together_have_sixty_four_creates_on_their_way() {
    let worlds: Vec<World> = (0..6).map(|_| world(spec(16, 16))).collect();
    let shared = &worlds[0];
    shared.cell.0.lock().create_takes = Duration::from_secs(1);
    let batch: SandboxBatch = shared.kube.read();
    // Six resources, one operator: the versions of the one resource do not matter here.
    let writers: Vec<_> = (0..6).map(|_| shared.operator.creates.acquire()).collect();
    drop(writers);
    let passes = (0..6).map(|n| {
        let mut batch = batch.clone();
        batch.metadata.uid = Some(format!("u{n}"));
        batch.metadata.resource_version = None;
        batch.metadata.finalizers = Some(vec![BATCH_FINALIZER.to_owned()]);
        async move { shared.operator.batch(&batch).await.unwrap() }
    });
    futures_util::future::join_all(passes).await;
    let s = shared.cell.0.lock();
    assert_eq!(s.most_on_their_way, 64);
    assert_eq!(s.lives.len(), 96);
}

#[tokio::test(start_paused = true)]
async fn progress_is_on_record_while_a_shard_is_made() {
    let w = Arc::new(world(spec(32, 32)));
    w.cell.0.lock().create_takes = Duration::from_secs(8);
    let pass = {
        let w = Arc::clone(&w);
        tokio::spawn(async move { w.batch_pass().await })
    };
    tokio::time::sleep(Duration::from_millis(100)).await;
    let first = w.batch_status();
    assert_eq!((first.sent_through, first.unsettled.len()), (32, 32));
    assert_eq!(first.ready, 0);
    tokio::time::sleep(Duration::from_secs(11)).await;
    let second = w.batch_status();
    assert_eq!((second.ready, second.unsettled.len()), (16, 32));
    assert_ne!(second.create_started_at, first.create_started_at);
    assert!(matches!(
        pass.await.unwrap(),
        Outcome::Settled | Outcome::Changing(_)
    ));
}

#[tokio::test(start_paused = true)]
async fn a_silent_node_brings_no_replacement_and_holds_up_no_new_replica() {
    let w = world(spec(256, 128));
    w.settle().await;
    w.cell.0.lock().nodes = 2;
    for lives in w.cell.0.lock().lives.iter_mut().take(20) {
        lives.node = 1;
    }
    w.cell.0.lock().silent.insert(1);
    for is_lenient in [false, true] {
        w.cell.0.lock().is_lenient = is_lenient;
        for _ in 0..10 {
            let outcome = w.batch_pass().await;
            assert_eq!(outcome, Outcome::Unknown(Duration::from_secs(10)));
            assert_eq!(w.ready(), said("Unknown", "ListIncomplete"));
        }
        assert_eq!(w.cell.0.lock().creates.len(), 256);
    }
    // What was never sent a create needs no list.
    w.scale(260);
    w.batch_pass().await;
    assert_eq!(w.indexes(), upto(260));
    let status = w.batch_status();
    assert_eq!((status.sent_through, status.ready), (260, 260));
    assert_eq!(status.sandbox_ids.len(), 260);
    w.cell.0.lock().silent.clear();
    w.settle().await;
    assert_eq!(w.cell.0.lock().creates.len(), 260);
}

#[tokio::test(start_paused = true)]
async fn an_index_held_twice_is_repaired_without_a_person() {
    let w = world(spec(3, 3));
    w.settle().await;
    w.plant("younger", 1);
    assert_eq!(w.batch_pass().await, Outcome::Changing(SOON));
    let kill = ("younger".to_owned(), "k8s:ub:kill:younger".to_owned());
    assert_eq!(w.cell.0.lock().kills, vec![kill]);
    w.settle().await;
    assert_eq!(w.indexes(), upto(3));
    let events = w.kube.0.lock();
    assert_eq!(events.events[0].0, "DuplicateRemoved");
}

#[tokio::test(start_paused = true)]
async fn fewer_replicas_end_the_highest_indexes_first() {
    let w = world(spec(10, 4));
    w.settle().await;
    w.scale(4);
    assert_eq!(w.batch_pass().await, Outcome::Changing(SOON));
    let killed: Vec<String> = w
        .cell
        .0
        .lock()
        .kills
        .iter()
        .map(|(id, _)| id.clone())
        .collect();
    let expected: Vec<String> = (5..=10).rev().map(|n| format!("sbx-{n:04}")).collect();
    assert_eq!(killed, expected);
    w.settle().await;
    assert_eq!(w.indexes(), upto(4));
    assert_eq!(w.kube.0.lock().events[0].0, "ScaledDown");
    w.outlast().await;
    w.scale(12);
    w.settle().await;
    assert_eq!(w.indexes(), upto(12));
    w.scale(0);
    w.settle().await;
    assert_eq!(w.indexes(), Vec::<u32>::new());
}

#[tokio::test(start_paused = true)]
async fn lost_answers_leave_each_index_once() {
    let w = world(spec(20, 20));
    w.cell.0.lock().lost_answers = 1;
    w.cell.0.lock().list_lags = Duration::from_secs(20);
    // The first lost answer ends the shard. No list shows any of it for a while.
    w.batch_pass().await;
    let status = w.batch_status();
    assert_eq!((status.ready, status.unsettled.len()), (15, 16));
    w.settle().await;
    assert_eq!(w.indexes(), upto(20));
    assert_eq!(w.cell.0.lock().creates.len(), 20);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_ends_the_shard_and_counts_what_is_refused_for_good() {
    let w = world(spec(100, 100));
    w.cell.0.lock().create_error = Some(refusal(400, ErrorCode::InvalidRequest, false));
    assert_eq!(w.batch_pass().await, Outcome::Refused(STABLE));
    assert_eq!(w.ready(), said("False", "ControlPlaneRejected"));
    let sent = w.cell.0.lock().creates.len();
    assert!(sent <= BATCH_CREATES, "{sent}");
    let status = w.batch_status();
    assert_eq!(status.failed as usize, sent);
    assert!(status.unsettled.is_empty(), "nothing is in doubt");
    w.cell.0.lock().create_error = Some(refusal(429, ErrorCode::QuotaExceeded, true));
    assert!(matches!(w.batch_pass().await, Outcome::Refused(_)));
    assert_eq!(w.batch_status().failed, 0);
    w.cell.0.lock().create_error = None;
    w.settle().await;
    assert_eq!(w.indexes(), upto(100));
}

#[tokio::test(start_paused = true)]
async fn a_changed_template_is_refused_and_mixes_nothing() {
    let w = world(spec(2, 2));
    w.settle().await;
    w.kube
        .edit(|r| r["spec"]["template"] = json!("owner/other"));
    w.scale(4);
    assert_eq!(w.batch_pass().await, Outcome::Settled);
    assert_eq!(w.ready(), said("False", "ImmutableField"));
    assert_eq!(w.cell.0.lock().creates.len(), 2);
    assert!(w.cell.0.lock().kills.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_replica_that_ended_is_made_again_and_one_that_paused_is_left() {
    let w = world(spec(3, 3));
    w.settle().await;
    w.cell.0.lock().lives.remove(1);
    // It ended soon after its create: the list that misses it may be an old one.
    w.batch_pass().await;
    assert_eq!(w.cell.0.lock().creates.len(), 3);
    w.settle().await;
    assert_eq!(w.indexes(), upto(3));
    w.outlast().await;
    w.cell.0.lock().lives.remove(1);
    w.settle().await;
    assert_eq!(w.indexes(), upto(3));
    w.cell.0.lock().set("sbx-0001", SandboxState::Paused);
    assert_eq!(w.batch_pass().await, Outcome::Settled);
    assert_eq!(w.ready(), said("False", "BatchProgressing"));
    assert_eq!(w.batch_status().ready, 2);
}

#[tokio::test(start_paused = true)]
async fn a_sandbox_of_someone_else_keeps_its_index_and_its_life() {
    let w = world(spec(3, 3));
    w.settle().await;
    w.cell.0.lock().lives[1].record.template = "owner/another@1".to_owned();
    assert_eq!(w.batch_pass().await, Outcome::Settled);
    assert_eq!(w.ready(), said("False", "ForeignSandbox"));
    let s = w.cell.0.lock();
    assert_eq!((s.creates.len(), s.kills.len()), (3, 0));
}

#[tokio::test(start_paused = true)]
async fn deleting_a_batch_of_300_leaves_none() {
    let w = world(spec(300, 128));
    w.settle().await;
    w.delete();
    let mut passes = 0;
    loop {
        let outcome = w.batch_pass().await;
        passes += 1;
        if outcome == Outcome::Released {
            break;
        }
        assert_eq!(outcome, Outcome::Changing(SOON));
        assert_eq!(w.ready(), said("False", "Deleting"));
        rest(outcome).await;
    }
    assert_eq!(passes, 4, "three shards, and the list that is empty");
    assert!(w.is_gone());
    assert!(w.cell.0.lock().lives.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_deletion_while_the_api_is_down_waits_and_goes_on() {
    let w = world(spec(4, 4));
    w.settle().await;
    w.delete();
    let down = ApiError::Transport("refused".to_owned());
    w.cell.0.lock().read_error = Some(down.clone());
    w.cell.0.lock().change_error = Some(down);
    for _ in 0..5 {
        assert!(matches!(w.batch_pass().await, Outcome::Unknown(_)));
    }
    assert_eq!(w.batch_status().sandbox_ids.len(), 4);
    // The list alone fails: a node is silent. The replicas on record end all the same.
    w.cell.0.lock().change_error = None;
    assert!(matches!(w.batch_pass().await, Outcome::Unknown(_)));
    assert!(w.cell.0.lock().lives.is_empty());
    assert!(!w.is_gone());
    // A create of a moment ago may still show, whoever ended what is on record.
    w.cell.0.lock().read_error = None;
    assert_eq!(w.batch_pass().await, Outcome::Unknown(2 * CHANGING));
    assert_eq!(w.ready(), said("Unknown", "CreateUnsettled"));
    tokio::time::sleep(Duration::from_secs(150)).await;
    assert_eq!(w.batch_pass().await, Outcome::Released);
    assert!(w.is_gone());
}

#[tokio::test(start_paused = true)]
async fn a_batch_deleted_in_the_middle_of_its_creates_leaves_none() {
    let w = world(spec(40, 40));
    w.cell.0.lock().create_takes = Duration::from_secs(30);
    let batch: SandboxBatch = w.kube.read();
    let died = tokio::time::timeout(Duration::from_secs(10), w.operator.batch(&batch)).await;
    assert!(died.is_err());
    w.delete();
    loop {
        let outcome = w.batch_pass().await;
        if outcome == Outcome::Released {
            break;
        }
        rest(outcome).await;
    }
    assert!(w.cell.0.lock().lives.is_empty());
}

/// A small generator: the same seed, the same hour.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: u64) -> u64 {
        // The step and the mix of SplitMix64.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

/// An hour in which nodes fall silent, answers are lost, lists lag, the operator is killed in the
/// middle of a pass, copies of the resource are old, and its owner changes its mind. No index is
/// ever held twice, and at the end each has one sandbox.
async fn an_hour(seed: u64) {
    let mut dice = Dice(seed);
    let w = world(spec(12, 5));
    {
        let mut s = w.cell.0.lock();
        s.nodes = 4;
        s.create_takes = Duration::from_millis(700);
    }
    let started = tokio::time::Instant::now();
    let mut asked = 12;
    let mut old: SandboxBatch = w.kube.read();
    while started.elapsed() < Duration::from_secs(3_600) {
        {
            let mut s = w.cell.0.lock();
            match dice.below(12) {
                0 => {
                    let node = dice.below(4) as u32;
                    s.silent.insert(node);
                }
                1..=3 => s.silent.clear(),
                4 => s.lost_answers = dice.below(4) as u32,
                5 => s.list_lags = Duration::from_secs(dice.below(40)),
                6 => s.is_lenient = !s.is_lenient,
                _ => {}
            }
        }
        if dice.below(15) == 0 {
            asked = dice.below(20) as u32;
            w.scale(asked);
        }
        let batch = match dice.below(8) {
            0 => old.clone(),
            _ => w.kube.read(),
        };
        old = w.kube.read();
        let dies_in = match dice.below(6) {
            0 => Duration::from_millis(dice.below(2_000)),
            _ => Duration::from_secs(600),
        };
        let outcome = tokio::time::timeout(dies_in, w.operator.batch(&batch)).await;
        match outcome {
            Ok(Ok(outcome)) => rest(outcome).await,
            _ => tokio::time::sleep(Duration::from_secs(5)).await,
        }
    }
    {
        let mut s = w.cell.0.lock();
        s.silent.clear();
        s.lost_answers = 0;
        s.list_lags = Duration::ZERO;
    }
    w.settle().await;
    assert_eq!(w.indexes(), upto(asked), "seed {seed}");
    let twice = |(reason, _): &(&str, String)| *reason == "DuplicateRemoved";
    let events = w.kube.0.lock().events.clone();
    assert!(!events.iter().any(twice), "seed {seed}: {events:?}");
    assert_eq!(w.ready(), said("True", "BatchReady"), "seed {seed}");
    w.delete();
    while !w.is_gone() {
        let outcome = w.batch_pass().await;
        rest(outcome).await;
    }
    assert!(w.cell.0.lock().lives.is_empty(), "seed {seed}");
}

#[tokio::test(start_paused = true)]
async fn an_hour_of_failures_ends_with_the_replicas_asked_for() {
    for seed in 0..100 {
        an_hour(seed).await;
    }
}
