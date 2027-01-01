#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::time::Duration;

use agentrun_identity::{ArtifactId, OperationId};
use agentrun_publication::{EncodeOrder, FailureClass, PublicationOutcome, StepClass, StepKind};

use super::{JobPhase, PublicationKind, PublicationOrder};
use crate::testing::{FakeNode, mutation};
use crate::{Clock, SnapshotRequest};

// Only Linux: the pages that a guest wrote into a layer of its memory are those that the layer's
// file has blocks for, which no other system tells page by page.
#[cfg(target_os = "linux")]
#[path = "publish_through.test.rs"]
mod through;

/// A checkpoint of a running sandbox of the node.
pub(crate) fn snapshot(node: &FakeNode) -> ArtifactId {
    snapshot_of(node, node.create())
}

/// A checkpoint of the running sandbox `source` of the node.
pub(crate) fn snapshot_of(node: &FakeNode, source: agentrun_identity::SandboxId) -> ArtifactId {
    node.engine()
        .snapshot(
            source,
            SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id
}

/// The order of a snapshot's publication.
pub(crate) fn order(artifact: ArtifactId, operation: OperationId) -> PublicationOrder {
    PublicationOrder {
        artifact_id: artifact,
        operation_id: operation,
        kind: PublicationKind::Snapshot,
        encode: EncodeOrder {
            artifact_id: artifact,
            operation_id: operation,
            artifact: None,
            memory: None,
            disk: None,
            written_drives: Vec::new(),
            tools: None,
            class: StepClass::Background,
        },
    }
}

/// The objects that the job of `artifact` says this node holds.
pub(crate) fn held_objects(
    node: &FakeNode,
    artifact: ArtifactId,
) -> Option<Vec<agentrun_identity::ObjectDigest>> {
    let job = super::read_job(&node.engine().core, &artifact)
        .unwrap()
        .unwrap();
    super::held_of(&job.record).map(|(_, objects, _)| objects)
}

/// A publication encoded over the disk chain `document`, whose send failed: its artifact.
pub(crate) fn encoded_over(node: &FakeNode, document: &[u8]) -> ArtifactId {
    use agentrun_identity::{ChainIdentity, ObjectDigest};
    let engine = node.engine();
    let artifact = snapshot(node);
    let digest = ObjectDigest::of_bytes(document);
    let objects = engine.core.publication_dir().join("objects");
    std::fs::create_dir_all(&objects).unwrap();
    std::fs::write(objects.join(digest.to_string()), document).unwrap();
    {
        let mut state = node.publisher.state.lock();
        state.outcomes.push(PublicationOutcome::Encoded {
            content: agentrun_publication::EncodedContent {
                manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
                manifest: "{}".to_owned(),
                memory_chain: None,
                rootfs_chain: Some(ChainIdentity::from_bytes(*digest.as_bytes())),
                objects: 1,
                bytes: 1,
            },
        });
        state.outcomes.push(failed(FailureClass::Retryable));
    }
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    let waiting = engine.turn_publication(artifact).unwrap();
    assert_eq!(waiting.phase, JobPhase::Sending);
    artifact
}

fn failed(class: FailureClass) -> PublicationOutcome {
    PublicationOutcome::Failed {
        class,
        reason: format!("an injected {class} failure"),
        open: BTreeMap::new(),
    }
}

#[test]
fn a_job_encodes_then_sends_and_waits_for_its_readiness() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    let operation = OperationId::new_create();
    let ensured = engine
        .ensure_publication(order(artifact, operation))
        .unwrap();
    assert_eq!(ensured.phase, JobPhase::Encoding);
    assert_eq!(ensured.fence, 1);
    // A second ensure finds the row and writes nothing.
    let again = engine
        .ensure_publication(order(artifact, operation))
        .unwrap();
    assert_eq!(again, ensured);

    assert!(engine.held_manifests().is_empty());
    let turned = engine.turn_publication(artifact).unwrap();
    assert_eq!(turned.phase, JobPhase::Published);
    assert!(turned.content.is_some(), "encode's content is kept");
    // The publication is learned as held, under its manifest.
    let manifest = turned.content.as_ref().unwrap().manifest_digest;
    assert_eq!(
        engine.held_manifests(),
        vec![agentrun_identity::ObjectDigest::from_bytes(
            *manifest.as_bytes()
        )]
    );
    assert!(turned.location.is_some(), "the root's location is kept");
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 1);
    assert_eq!(node.publisher.ran(artifact, StepKind::Send), 1);
    // Each step ran under its own fence, and each outcome was forgotten once recorded.
    let state = node.publisher.state.lock();
    let fences: Vec<u64> = state.ran.iter().map(|(_, _, fence)| *fence).collect();
    assert_eq!(fences, vec![1, 2]);
    assert_eq!(state.acknowledged, vec![(artifact, 1), (artifact, 2)]);
    drop(state);

    // A published job is not turned again; its readiness ends it, kept for retention.
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Published
    );
    let ready = engine.publication_readied(artifact).unwrap();
    assert_eq!(ready.phase, JobPhase::Ready);
    assert!(ready.ended_at_ms.is_some());
    // A readied row is learned again at start, before the first telling.
    let mut node = node;
    node.restart();
    let restarted = node.engine();
    assert!(restarted.held_manifests().is_empty());
    let told = restarted.held_update((1, 1)).unwrap();
    assert!(told.replace);
    assert_eq!(told.learned.len(), 1);
    assert_eq!(
        restarted.held_manifests(),
        vec![agentrun_identity::ObjectDigest::from_bytes(
            *manifest.as_bytes()
        )]
    );
    let engine = node.engine();
    assert_eq!(
        engine
            .ensure_publication(order(artifact, operation))
            .unwrap()
            .phase,
        JobPhase::Ready
    );
    assert!(engine.owed_publications().unwrap().is_empty());
}

/// The copies a send answers for the objects `names`, new ones.
pub(crate) fn sent_copies(names: &[&[u8]]) -> Vec<agentrun_publication::SentCopy> {
    names
        .iter()
        .map(|name| agentrun_publication::SentCopy {
            name: agentrun_artifact_format::ObjectName::Content(
                agentrun_identity::ObjectDigest::of_bytes(name),
            ),
            copy: agentrun_identity::CopyId::new_v7(),
            size: 1,
            new: true,
        })
        .collect()
}

/// A send that stored `objects` under the root named `root`.
pub(crate) fn sent(root: &str, objects: &[agentrun_publication::SentCopy]) -> PublicationOutcome {
    PublicationOutcome::Sent {
        location: format!("origin://test/roots/{root}"),
        objects: objects.to_vec(),
        sent_bytes: 1,
        present_bytes: 0,
    }
}

/// The repair each send ordered so far named.
pub(crate) fn repairs(node: &FakeNode) -> Vec<Option<agentrun_publication::CopyRepair>> {
    let state = node.publisher.state.lock();
    let steps = state
        .steps
        .iter()
        .map(|step| serde_json::from_value(step.clone()).unwrap());
    steps
        .filter_map(|step| match step {
            agentrun_publication::PublicationStep::Send(order) => Some(order.repair),
            _ => None,
        })
        .collect()
}

/// The control store refused the commit of a published root for copies a condemnation took: the
/// job sends once more, told what was refused, and nothing is encoded again.
#[test]
fn a_refused_commit_owes_one_send_that_names_what_was_taken() {
    let node = FakeNode::new();
    let artifact = snapshot(&node);
    let engine = node.engine();
    let first = sent_copies(&[b"a", b"b"]);
    let mut second = first.clone();
    second[1].copy = agentrun_identity::CopyId::new_v7();
    let taken = [first[1].name];
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    let encoded = PublicationOutcome::Encoded {
        content: agentrun_publication::EncodedContent {
            manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
            manifest: "{}".to_owned(),
            memory_chain: None,
            rootfs_chain: None,
            objects: 2,
            bytes: 2,
        },
    };
    node.publisher.state.lock().outcomes = vec![encoded, sent("one", &first), sent("two", &second)];
    let published = engine.turn_publication(artifact).unwrap();
    assert_eq!(
        published.location.as_deref(),
        Some("origin://test/roots/one")
    );

    assert!(engine.publication_stale(artifact, &taken).unwrap());
    let owed = engine.publication_status(artifact).unwrap().unwrap();
    assert_eq!((owed.phase, owed.next_at_ms), (JobPhase::Sending, 0));
    assert_eq!(
        owed.location, None,
        "the refused root is committed by no one"
    );
    // The same refusal, told again while the send is owed, starts no other.
    assert!(engine.publication_stale(artifact, &taken).unwrap());
    let repaired = engine.turn_publication(artifact).unwrap();
    assert_eq!(repaired.phase, JobPhase::Published);
    assert_eq!(
        repaired.location.as_deref(),
        Some("origin://test/roots/two")
    );
    assert_eq!(repaired.copies, second);
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 1);
    let ordered = repairs(&node);
    assert_eq!(ordered.len(), 2);
    assert!(ordered[0].is_none());
    let repair = ordered[1].as_ref().unwrap();
    assert_eq!(repair.location, "origin://test/roots/one");
    assert_eq!((&repair.copies, &repair.stale[..]), (&first, &taken[..]));

    // The attempt repairs its root three times. A store that refuses that one too ends it, and
    // the reason names what was taken.
    for _ in 0..2 {
        assert!(engine.publication_stale(artifact, &taken).unwrap());
        let again = engine.turn_publication(artifact).unwrap();
        assert_eq!(again.phase, JobPhase::Published);
    }
    assert!(!engine.publication_stale(artifact, &taken).unwrap());
    let ended = engine.publication_status(artifact).unwrap().unwrap();
    assert_eq!(ended.phase, JobPhase::Failed);
    assert!(ended.reason.unwrap().contains(&taken[0].to_string()));
    assert_eq!(repairs(&node).len(), 4);
    // An ended publication sends nothing.
    assert!(!engine.publication_stale(artifact, &taken).unwrap());
}

#[test]
fn an_ensure_of_a_checkpoint_the_node_does_not_hold_is_refused() {
    let node = FakeNode::new();
    let artifact = ArtifactId::new_v7(false, crate::testing::tenant());
    let error = node
        .engine()
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap_err();
    assert!(
        matches!(error, crate::EngineError::ArtifactUnavailable { .. }),
        "{error}"
    );
}

#[test]
fn a_retryable_failure_waits_a_jittered_retry_and_runs_anew_under_the_next_fence() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    node.publisher
        .state
        .lock()
        .outcomes
        .push(failed(FailureClass::Retryable));
    let start = node.clock.now_ms();
    let waiting = engine.turn_publication(artifact).unwrap();
    assert_eq!(waiting.phase, JobPhase::Encoding);
    assert_eq!(waiting.attempt, 1);
    assert_eq!(waiting.fence, 2);
    let wait = waiting.next_at_ms - start;
    assert!(
        (7_500..=22_500).contains(&wait),
        "a retry waits half to one and a half of 15 s: {wait} ms"
    );
    // Before its time the job waits, and holds no turn.
    assert_eq!(engine.turn_publication(artifact).unwrap(), waiting);
    assert_eq!(engine.core.jobs.running(), 0);
    node.clock.advance(wait);
    let done = engine.turn_publication(artifact).unwrap();
    assert_eq!(done.phase, JobPhase::Published);
    assert_eq!(done.attempt, 0);
    let state = node.publisher.state.lock();
    let encodes: Vec<u64> = state
        .ran
        .iter()
        .filter(|(_, kind, _)| *kind == StepKind::Encode)
        .map(|(_, _, fence)| *fence)
        .collect();
    assert_eq!(
        encodes,
        vec![1, 2],
        "the retry ran anew under the next fence"
    );
}

#[test]
fn the_retries_of_many_jobs_spread_over_the_jitter() {
    let node = FakeNode::new();
    let engine = node.engine();
    let mut waits = Vec::new();
    for _ in 0..8 {
        let artifact = snapshot(&node);
        engine
            .ensure_publication(order(artifact, OperationId::new_create()))
            .unwrap();
        node.publisher.state.lock().down.push(true);
        let status = engine.turn_publication(artifact).unwrap();
        waits.push(status.next_at_ms - node.clock.now_ms());
    }
    waits.sort_unstable();
    waits.dedup();
    assert!(
        waits.len() > 1,
        "the nodes of a cell do not come back at once"
    );
}

#[test]
fn a_send_resumes_the_uploads_a_failed_send_left_open() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    let mut open = BTreeMap::new();
    open.insert("objects/sha256:aa.copy".to_owned(), "upload-1".to_owned());
    {
        let mut state = node.publisher.state.lock();
        state.outcomes.push(PublicationOutcome::Encoded {
            content: agentrun_publication::EncodedContent {
                manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
                manifest: "{}".to_owned(),
                memory_chain: None,
                rootfs_chain: None,
                objects: 1,
                bytes: 1,
            },
        });
        state.outcomes.push(PublicationOutcome::Failed {
            class: FailureClass::Retryable,
            reason: "a part failed".to_owned(),
            open: open.clone(),
        });
    }
    let waiting = engine.turn_publication(artifact).unwrap();
    assert_eq!(waiting.phase, JobPhase::Sending);
    node.clock.advance(30_000);
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Published
    );
    let state = node.publisher.state.lock();
    let last = state.steps.last().unwrap();
    assert_eq!(last["step"], "send");
    assert_eq!(last["uploads"]["objects/sha256:aa.copy"], "upload-1");
}

#[test]
fn a_blocked_job_waits_for_an_operator_and_is_asked_again_at_once_after_a_restart() {
    let mut node = FakeNode::new();
    let artifact = snapshot(&node);
    node.engine()
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    node.publisher
        .state
        .lock()
        .outcomes
        .push(failed(FailureClass::Blocked));
    let blocked = node.engine().turn_publication(artifact).unwrap();
    assert_eq!(blocked.phase, JobPhase::Blocked);
    assert_eq!(blocked.next_at_ms - node.clock.now_ms(), 300_000);
    node.clock.advance(60_000);
    assert_eq!(
        node.engine().turn_publication(artifact).unwrap().phase,
        JobPhase::Blocked,
        "an operator is asked only every reprobe time"
    );
    // A restart asks again at once.
    node.clock.advance(1_000);
    node.restart();
    assert_eq!(
        node.engine().turn_publication(artifact).unwrap().phase,
        JobPhase::Published
    );
}

#[test]
fn a_channel_that_refuses_for_good_blocks_the_job() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    node.publisher.state.lock().down.push(false);
    let blocked = engine.turn_publication(artifact).unwrap();
    assert_eq!(blocked.phase, JobPhase::Blocked);
    assert!(blocked.reason.unwrap().contains("down"));
    node.clock.advance(300_000);
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Published
    );
}

#[test]
fn a_terminal_failure_ends_the_job_failed() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    node.publisher
        .state
        .lock()
        .outcomes
        .push(PublicationOutcome::Gone);
    let failed = engine.turn_publication(artifact).unwrap();
    assert_eq!(failed.phase, JobPhase::Failed);
    assert!(failed.ended_at_ms.is_some());
    node.clock.advance(3_600_000);
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Failed
    );
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 1);
    assert!(engine.publication_readied(artifact).is_err());
}

#[test]
fn a_send_that_finds_nothing_laid_out_has_the_checkpoint_encoded_once_more() {
    let encoded = || PublicationOutcome::Encoded {
        content: agentrun_publication::EncodedContent {
            manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
            manifest: "{}".to_owned(),
            memory_chain: None,
            rootfs_chain: None,
            objects: 1,
            bytes: 1,
        },
    };
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    node.publisher.state.lock().outcomes = vec![encoded(), PublicationOutcome::Gone];
    // The node lost its power after the encode: its record does not read, the checkpoint does.
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Published
    );
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 2);
    assert_eq!(node.publisher.ran(artifact, StepKind::Send), 2);

    // One that finds nothing again ends the job: something takes what each encode lays out.
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    node.publisher.state.lock().outcomes = vec![
        encoded(),
        PublicationOutcome::Gone,
        encoded(),
        PublicationOutcome::Gone,
    ];
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Failed
    );
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 2);
}

#[test]
fn a_publication_names_the_closure_as_its_seal_saw_it() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    let record = engine.checkpoint_record(&artifact).unwrap();
    let sealed = record.layout.clone().expect("the seal keeps its layout");
    assert!(!sealed.is_empty());
    // A file of the closure grows after the seal.
    let (grown, size) = sealed.last().cloned().unwrap();
    let path = std::path::Path::new(&record.directory).join(&grown);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend_from_slice(&[0x5a; 4096]);
    std::fs::write(&path, bytes).unwrap();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let state = node.publisher.state.lock();
    let encode = state.steps.first().unwrap();
    let layout = encode["artifact"]["layout"].as_array().unwrap();
    let entry = layout.iter().find(|e| e["name"] == grown.as_str()).unwrap();
    assert_eq!(entry["size"], size, "the seal's length, not the grown one");
}

#[test]
fn a_terminal_failure_aborts_the_uploads_its_sends_left_open() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    let mut open = BTreeMap::new();
    open.insert("objects/sha256:aa.copy".to_owned(), "upload-1".to_owned());
    {
        let mut state = node.publisher.state.lock();
        state.outcomes.push(PublicationOutcome::Encoded {
            content: agentrun_publication::EncodedContent {
                manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
                manifest: "{}".to_owned(),
                memory_chain: None,
                rootfs_chain: None,
                objects: 1,
                bytes: 1,
            },
        });
        state.outcomes.push(PublicationOutcome::Failed {
            class: FailureClass::Retryable,
            reason: "a part failed".to_owned(),
            open: open.clone(),
        });
        state.outcomes.push(failed(FailureClass::Terminal));
    }
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Sending
    );
    assert!(
        node.publisher.state.lock().aborted.is_empty(),
        "a retry resumes them"
    );
    node.clock.advance(30_000);
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Failed
    );
    assert_eq!(node.publisher.state.lock().aborted, vec![open]);
}

#[test]
fn an_encode_waits_until_the_disk_can_hold_what_it_writes() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    let mut asked = order(artifact, OperationId::new_create());
    asked.encode.memory = Some(agentrun_publication::MemoryPlan::Blob);
    let delta = node.dir.path().join("sealed.cow");
    std::fs::write(&delta, vec![7u8; 1 << 20]).unwrap();
    asked.encode.disk = Some(agentrun_publication::DiskPlan::Cut(
        agentrun_publication::CutDisk {
            file: "rootfs.img".to_owned(),
            checkpoints: vec![delta],
            referenced: node.dir.path().join("chain.json"),
            compression: agentrun_publication::Compression::Lz4,
        },
    ));
    // The filesystem has room for a part of the delta. The mark that other work stops at is passed
    // long before that, and is not what an encode stops at.
    node.disk.set(1 << 30, 512 << 10);
    engine.ensure_publication(asked).unwrap();
    let waits = engine.turn_publication(artifact).unwrap();
    assert_eq!(waits.phase, JobPhase::Encoding);
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 0);
    node.disk.set(1 << 30, 4 << 20);
    node.clock.advance(3_600_000);
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Published
    );
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 1);
    assert!(engine.core.ledger.idle());
}

#[test]
fn a_cancel_ends_the_job_and_stops_its_step() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    let cancelled = engine.cancel_publication(artifact).unwrap().unwrap();
    assert_eq!(cancelled.phase, JobPhase::Cancelled);
    assert_eq!(node.publisher.state.lock().cancelled, vec![(artifact, 1)]);
    assert_eq!(
        engine.turn_publication(artifact).unwrap().phase,
        JobPhase::Cancelled
    );
    assert_eq!(node.publisher.ran(artifact, StepKind::Encode), 0);
}

#[test]
fn a_restart_resumes_an_owed_job_and_the_schedule_turns_it() {
    let mut node = FakeNode::new();
    let artifact = snapshot(&node);
    node.engine()
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    node.restart();
    let owed = node.engine().owed_publications().unwrap();
    assert_eq!(owed.len(), 1);
    assert_eq!(owed[0].artifact_id, artifact);
    assert_eq!(node.engine().publish_due(), 1);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let status = node.engine().publication_status(artifact).unwrap().unwrap();
        if status.phase == JobPhase::Published {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "the job never ran");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_reset_of_the_host_ends_what_was_not_stored_and_sends_no_file_of_before() {
    let mut node = FakeNode::new();
    let (cut, landed, export) = (snapshot(&node), snapshot(&node), snapshot(&node));
    node.engine()
        .ensure_publication(order(cut, OperationId::new_create()))
        .unwrap();
    laid_job(&node, landed, digest(3), &[digest(1)], true);
    laid_job(&node, export, digest(7), &[digest(2)], false);
    assert_eq!(node.engine().held_manifests().len(), 2);
    node.crash();
    node.identity.boot_id = "boot-2".to_owned();
    node.boot();
    let engine = node.engine();
    for ended in [cut, export] {
        let status = engine.publication_status(ended).unwrap().unwrap();
        assert_eq!(status.phase, JobPhase::Failed);
        assert!(status.reason.unwrap().starts_with("host_reset"));
        assert!(status.held_root.is_none() && status.copies.is_empty());
    }
    // One whose root is stored waits for its readiness, with the copies the origin has.
    let stored = engine.publication_status(landed).unwrap().unwrap();
    assert_eq!(stored.phase, JobPhase::Published);
    assert_eq!(stored.copies.len(), 1);
    assert!(stored.location.is_some());
    assert_eq!(engine.publish_due(), 0);
    assert!(engine.owed_publications().unwrap().is_empty());
    assert!(engine.held_manifests().is_empty());
    for artifact in [cut, landed, export] {
        let row = engine
            .store()
            .node()
            .read(|view| view.artifact(&artifact))
            .unwrap();
        assert!(row.is_none(), "no row says that a checkpoint is held");
    }
}

#[test]
fn no_more_jobs_than_turns_run_at_once() {
    const BACKGROUND: StepClass = StepClass::Background;
    let turns = super::JobTurns::new();
    let tenant = crate::testing::tenant();
    let artifacts: Vec<ArtifactId> = (0..6).map(|_| ArtifactId::new_v7(false, tenant)).collect();
    let held: Vec<_> = artifacts
        .iter()
        .filter_map(|artifact| turns.claim(*artifact, BACKGROUND, 4))
        .collect();
    assert_eq!(held.len(), 4);
    assert_eq!(turns.running(), 4);
    // A job turns once at a time.
    assert!(turns.claim(artifacts[0], BACKGROUND, 8).is_none());
    assert!(turns.claim(artifacts[4], BACKGROUND, 4).is_none());
    // A handoff's guest is stopped: its job waits for no background job.
    let handoff = turns.claim(artifacts[5], StepClass::Handoff, 4);
    assert!(handoff.is_some());
    // The job that found no turn is told of the first one given back.
    drop(handoff);
    let woken = turns.wake.wait(Duration::ZERO).unwrap();
    assert!(woken.by_event);
    drop(held);
    assert_eq!(turns.running(), 0);
    assert!(turns.claim(artifacts[5], BACKGROUND, 4).is_some());
    assert!(
        !turns.wake.wait(Duration::ZERO).unwrap().by_event,
        "nothing waited"
    );
}

#[test]
fn the_phases_read_back_and_an_unknown_one_reads_blocked() {
    for phase in JobPhase::ALL {
        assert_eq!(JobPhase::read(phase.as_str()), phase);
    }
    assert_eq!(JobPhase::read("bogus"), JobPhase::Blocked);
}

#[test]
fn an_order_as_it_lies_settles_no_plan_and_runs_in_the_background() {
    let artifact = ArtifactId::new_v7(false, crate::testing::tenant());
    let operation = agentrun_identity::OperationId::from_uuid(agentrun_identity::Uuid::now_v7());
    let order = PublicationOrder::as_it_lies(artifact, operation, PublicationKind::Snapshot);
    assert_eq!(order.artifact_id, artifact);
    assert_eq!(order.encode.artifact_id, artifact);
    assert_eq!(order.encode.operation_id, operation);
    assert!(order.encode.memory.is_none() && order.encode.disk.is_none());
    assert_eq!(
        order.encode.class,
        agentrun_publication::StepClass::Background
    );
}

/// The memory plan an encode step names, wherever the step's JSON holds it.
fn memory_plan(value: &serde_json::Value) -> Option<serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => map
            .get("memory")
            .filter(|plan| !plan.is_null())
            .cloned()
            .or_else(|| map.values().find_map(memory_plan)),
        serde_json::Value::Array(items) => items.iter().find_map(memory_plan),
        _ => None,
    }
}

#[test]
fn a_checkpoint_holding_its_memory_whole_is_encoded_as_a_seed_under_the_node_s_compression() {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.memory_object_compression = agentrun_publication::Compression::Zstd(3);
    });
    node.host.inject(crate::testing::FakeFault::WholeMemory);
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let plan = steps.iter().find_map(memory_plan).expect("a memory plan");
    let image = &plan["encode"]["image"];
    assert_eq!(plan["encode"]["file"], crate::testing::MEMORY_FILE);
    assert_eq!(image["page_size"], 4096);
    assert!(image["compression"].to_string().contains('3'), "{plan}");
}

#[test]
fn a_recorded_order_s_chain_stands_for_the_image_and_the_row_names_it() {
    use agentrun_publication::memory::{SeedInput, encode_seed, with_prefetch};

    let node = FakeNode::new();
    node.host.inject(crate::testing::FakeFault::WholeMemory);
    let engine = node.engine();
    let artifact = snapshot(&node);
    // The build's recorder left a chain of the checkpoint's subject in the node's store, its
    // order as the chain's prefetch list.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("image"), vec![7u8; 8 * 4096]).unwrap();
    std::fs::write(dir.path().join("state"), b"state").unwrap();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let seed = encode_seed(
        &store,
        &SeedInput {
            image: &dir.path().join("image"),
            state: &dir.path().join("state"),
            regions: &[agentrun_artifact_format::Region {
                guest_base: 0,
                len: 8 * 4096,
            }],
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: "fake".to_owned(),
                snapshot_format: "fake-v1".to_owned(),
                cpu_template: "T2S".to_owned(),
            },
            compression: agentrun_publication::Compression::None,
            subject: artifact,
            producer: "agentrun-test 1",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    let order_of_reads = vec![agentrun_artifact_format::PageRun {
        first_page: 2,
        pages: 3,
    }];
    let chain = with_prefetch(&store, seed.identity(), order_of_reads)
        .unwrap()
        .identity();
    engine
        .store()
        .node()
        .write(agentrun_node_store::WriterUse::Metadata, |txn| {
            txn.put_metadata(
                &crate::entry::recorder::recorded_key(artifact),
                &chain.to_string(),
            )
        })
        .unwrap();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let plan = steps.iter().find_map(memory_plan).expect("a memory plan");
    assert_eq!(plan["sealed"]["chain"], chain.to_string(), "{plan}");
    assert_eq!(plan["sealed"]["file"], crate::testing::MEMORY_FILE);
    let named = steps
        .iter()
        .find_map(memory_chain)
        .expect("the row names a chain");
    assert_eq!(named.as_str(), Some(chain.to_string().as_str()));
}

#[test]
fn a_checkpoint_the_backend_says_nothing_of_keeps_its_memory_a_blob() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    assert!(!steps.is_empty());
    assert!(steps.iter().all(|step| memory_plan(step).is_none()));
}

/// The chain that the job of `artifact` takes its checkpoint's memory as, which the row of its
/// artifact names too.
fn sealed_memory(node: &FakeNode, artifact: ArtifactId) -> agentrun_identity::ChainIdentity {
    let engine = node.engine();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let encode = steps
        .iter()
        .find(|step| step["step"] == "encode" && step["artifact_id"] == artifact.to_string())
        .expect("an encode step");
    let plan = memory_plan(encode).expect("a memory plan");
    let sealed = &plan["sealed"];
    assert_eq!(sealed["file"], crate::subsystems::MEMORY_BASE, "{plan}");
    assert_eq!(memory_chain(encode).as_ref(), Some(&sealed["chain"]));
    agentrun_identity::ChainIdentity::parse(sealed["chain"].as_str().unwrap()).unwrap()
}

/// The generations of `chain`, which the node's publication store holds whole.
fn generations(
    node: &FakeNode,
    chain: agentrun_identity::ChainIdentity,
) -> Vec<agentrun_artifact_format::Generation> {
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    assert!(agentrun_publication::memory::holds_whole(&store, chain).unwrap());
    crate::entry::memory_bases::tests::document_of(node, chain).generations
}

/// The checkpoints of a guest whose memory is layers over one image: the first keeps the image,
/// the others the layers since.
fn over_one_image(node: &FakeNode, layered: usize) -> Vec<ArtifactId> {
    let engine = node.engine();
    let id = crate::testing::sandbox();
    engine.create(node.boot_request(id)).unwrap();
    let mut taken = Vec::new();
    for _ in 0..=layered {
        taken.push(snapshot_of(node, id));
    }
    taken.split_off(1)
}

/// Only Linux: the pages that a guest wrote into a layer of its memory are those that the layer's
/// file has blocks for, which no other system tells page by page.
#[cfg(target_os = "linux")]
#[test]
fn a_checkpoint_of_memory_layers_is_encoded_here_as_one_generation_over_the_chain_of_its_base() {
    let node = FakeNode::layered();
    let engine = node.engine();
    let taken = over_one_image(&node, 2);
    let chains: Vec<_> = taken
        .iter()
        .map(|artifact| sealed_memory(&node, *artifact))
        .collect();
    assert_ne!(chains[0], chains[1]);
    let (first, second) = (generations(&node, chains[0]), generations(&node, chains[1]));
    // The image's own generations, and one of what the guest wrote over it.
    let record = crate::entry::create::load_checkpoint(&engine.core, &taken[0]).unwrap();
    let base = std::path::Path::new(&record.directory).join(crate::subsystems::MEMORY_BASE);
    let work = tempfile::tempdir().unwrap();
    let state = work.path().join("state");
    std::fs::write(&state, b"vm state").unwrap();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let len = std::fs::metadata(&base).unwrap().len();
    let seed = agentrun_publication::memory::encode_seed(
        &store,
        &agentrun_publication::memory::SeedInput {
            image: &base,
            state: &state,
            regions: &[agentrun_artifact_format::Region { guest_base: 0, len }],
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: "fake".to_owned(),
                snapshot_format: "fake-v1".to_owned(),
                cpu_template: "T0".to_owned(),
            },
            compression: node.settings.memory_object_compression,
            subject: taken[0],
            producer: "agentrun-test 1",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    let of_image = &seed.document.document().generations;
    // Both name the objects that any chain of the image does: they are stored once, and a node
    // that holds the image decoded maps it under each of them.
    for chain in [&first, &second] {
        assert_eq!(chain[..of_image.len()], of_image[..]);
        assert_eq!(chain.len(), of_image.len() + 1);
    }
}

/// A sandbox that was paused without its memory and booted on another node serves its disks from
/// a published closure, and its memory is all its own. The image of its first capture alone is
/// not what it held at the second.
#[test]
fn memory_layers_beside_served_disks_are_published_with_their_base() {
    let node = FakeNode::layered();
    let engine = node.engine();
    let artifact = over_one_image(&node, 1)[0];
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    };
    let path = std::path::Path::new(&record.directory).join(crate::subsystems::SERVED_CLOSURE);
    std::fs::write(path, serde_json::to_vec(&closure).unwrap()).unwrap();
    let chain = sealed_memory(&node, artifact);
    assert!(generations(&node, chain).len() > 1);
}

/// Without its base a checkpoint's memory layers are half of a memory, which a restore would take
/// for the whole.
#[test]
fn memory_layers_whose_base_is_gone_are_refused_never_sent_alone() {
    let node = FakeNode::layered();
    let engine = node.engine();
    let artifact = over_one_image(&node, 1)[0];
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let base = std::path::Path::new(&record.directory).join(crate::subsystems::MEMORY_BASE);
    std::fs::remove_file(&base).unwrap();
    std::os::unix::fs::symlink("gone", &base).unwrap();
    let error = engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap_err();
    assert!(
        matches!(error, crate::EngineError::ArtifactUnavailable { .. }),
        "{error:?}"
    );
    assert!(engine.publication_status(artifact).unwrap().is_none());
}

/// A reclaim of the store ends what a finished publication held. One that is being encoded over
/// the same base names its objects only once its row is written.
#[test]
fn an_encode_here_waits_for_no_reclaim_and_no_reclaim_runs_beside_it() {
    let node = FakeNode::layered();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let alone = store.reclaiming().unwrap().unwrap();
    let artifact = over_one_image(&node, 1)[0];
    let engine = node.engine().clone();
    let asked = std::thread::spawn(move || {
        engine
            .ensure_publication(order(artifact, OperationId::new_create()))
            .map(|status| status.phase)
    });
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !asked.is_finished(),
        "it encodes while the store is reclaimed"
    );
    drop(alone);
    assert_eq!(asked.join().unwrap().unwrap(), JobPhase::Encoding);
    assert!(store.reclaiming().unwrap().is_some());
}

/// The first value named `key` in a step, not null.
fn named(value: &serde_json::Value, key: &str) -> Option<serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => map
            .get(key)
            .filter(|found| !found.is_null())
            .cloned()
            .or_else(|| map.values().find_map(|value| named(value, key))),
        serde_json::Value::Array(items) => items.iter().find_map(|value| named(value, key)),
        _ => None,
    }
}

#[test]
fn a_startup_build_s_image_reads_document_is_named_by_the_row_of_its_publication() {
    use agentrun_artifact_format::{Extent, ImageReads, ImageRecord, ObjectName};

    let node = FakeNode::new();
    let engine = node.engine();
    let source = node.create();
    let snapshot = || {
        engine
            .snapshot(
                source,
                SnapshotRequest {
                    mutation: mutation(),
                    hook_timeout_ms: None,
                },
            )
            .unwrap()
            .artifact_id
    };
    // A checkpoint whose build recorded no image: its row names no document.
    let unrecorded = snapshot();
    engine
        .ensure_publication(order(unrecorded, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(unrecorded).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    assert!(!steps.is_empty());
    assert!(
        steps
            .iter()
            .all(|step| named(step, "image_reads").is_none())
    );

    // The build's recorder wrote a document into the publication store and named it in the
    // node's store.
    let artifact = snapshot();
    let frozen = ImageReads {
        images: vec![ImageRecord {
            image: agentrun_identity::ChainIdentity::from_bytes([4; 32]),
            reads: vec![Extent {
                offset: 0,
                length: 8192,
            }],
        }],
    }
    .freeze()
    .unwrap();
    let name = ObjectName::Content(frozen.digest());
    let size = frozen.bytes().len() as u64;
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    store.write_object(&name, frozen.bytes()).unwrap();
    engine
        .store()
        .node()
        .write(agentrun_node_store::WriterUse::Metadata, |txn| {
            txn.put_metadata(
                &crate::entry::recorder::image_reads_key(artifact),
                &crate::entry::recorder::image_reads_text(&name, size),
            )
        })
        .unwrap();
    node.publisher.state.lock().steps.clear();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let row = steps
        .iter()
        .find_map(|step| named(step, "image_reads"))
        .expect("the row names the document");
    assert_eq!(row["name"], name.to_string(), "{row}");
    assert_eq!(row["size"], size);
    assert_eq!(
        row["media_type"],
        crate::entry::recorder::IMAGE_READS_MEDIA_TYPE
    );

    // A row the order carries keeps the document it names.
    let carried = snapshot();
    engine
        .store()
        .node()
        .write(agentrun_node_store::WriterUse::Metadata, |txn| {
            txn.put_metadata(
                &crate::entry::recorder::image_reads_key(carried),
                &crate::entry::recorder::image_reads_text(&name, size),
            )
        })
        .unwrap();
    let other = agentrun_publication::store::StoredObject {
        name: ObjectName::Content(agentrun_identity::ObjectDigest::of_bytes(b"another")),
        size: 7,
        media_type: crate::entry::recorder::IMAGE_READS_MEDIA_TYPE.to_owned(),
    };
    let mut ordered = order(carried, OperationId::new_create());
    let checkpoint = crate::entry::create::load_checkpoint(&engine.core, &carried).unwrap();
    let mut row = super::closure_row(&engine.core, &checkpoint).unwrap();
    assert_eq!(row.image_reads, None);
    row.image_reads = Some(other.clone());
    ordered.encode.artifact = Some(row);
    node.publisher.state.lock().steps.clear();
    engine.ensure_publication(ordered).unwrap();
    engine.turn_publication(carried).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let kept = steps
        .iter()
        .find_map(|step| named(step, "image_reads"))
        .expect("the row keeps its document");
    assert_eq!(kept["name"], other.name.to_string(), "{kept}");
}

/// The memory chain an artifact row of a step names, wherever the step's JSON holds it.
fn memory_chain(value: &serde_json::Value) -> Option<serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => map
            .get("memory_chain")
            .filter(|chain| !chain.is_null())
            .cloned()
            .or_else(|| map.values().find_map(memory_chain)),
        serde_json::Value::Array(items) => items.iter().find_map(memory_chain),
        _ => None,
    }
}

/// A running handoff's plan that takes up to `max_rounds` rounds.
fn running_handoff(max_rounds: u32) -> crate::engine::HandoffRecord {
    crate::engine::HandoffRecord {
        plan: serde_json::json!({
            "migration": "test",
            "mode": {
                "kind": "running",
                "stop_timeout_secs": 20,
                "rounds": {
                    "max_rounds": max_rounds,
                    "residual_mib": 1,
                    "residual_ms": 60000,
                    "budget_secs": 30,
                    "on_timeout": "abort"
                }
            }
        }),
        migration: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_f000_0000_7000_8000_0000_0000_0042,
        )),
        running: true,
        stop_timeout_secs: 20,
        stopped_at_ms: 0,
        running_deadline_ms: None,
    }
}

/// A node whose publisher carries rounds and whose closure goes to its peers; its VMs take
/// rounds that copy `pages`.
fn rounds_node(pages: &[u64]) -> FakeNode {
    let node = FakeNode::new();
    node.publisher.state.lock().encodes_rounds = true;
    node.archives
        .peers
        .store(true, std::sync::atomic::Ordering::SeqCst);
    node.host.take_rounds(pages);
    node
}

/// Runs the archives and the publication jobs a few times.
fn settle(node: &FakeNode) {
    for _ in 0..4 {
        let engine = node.engine();
        engine.run_archives();
        for status in engine.owed_publications().unwrap() {
            engine.turn_publication(status.artifact_id).unwrap();
        }
    }
}

#[test]
fn a_held_capture_after_rounds_is_published_as_the_last_generation_of_their_chain() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), running_handoff(8))
        .unwrap();
    let relayed = node.archives.handoff_rounds.lock().clone();
    assert_eq!(relayed.len(), 2);
    settle(&node);
    // The stop's encode lies over the last round's chain, and the publication takes its chain
    // as sealed, standing for the capture's memory file.
    let state = node.publisher.state.lock();
    let last = agentrun_identity::ChainIdentity::from_bytes(*relayed[1].memory_chain.as_bytes());
    assert_eq!(state.stop_encodes.len(), 1, "{:?}", state.stop_encodes);
    assert_eq!(state.stop_encodes[0].1, last);
    let plan = state
        .steps
        .iter()
        .find_map(memory_plan)
        .expect("a memory plan");
    assert_eq!(
        plan["sealed"]["file"],
        crate::testing::MEMORY_FILE,
        "{plan}"
    );
    assert_eq!(plan["sealed"]["chain"], state.stop_chains[0].to_string());
    // The checkpoint names its chain. The archive held the sandbox, so the node's own pass names it
    // there too, and then nothing is owed.
    let (artifact, chain) = (state.stop_encodes[0].0, state.stop_chains[0]);
    drop(state);
    let engine = node.engine();
    let named = engine.installed_memory_chain(artifact).unwrap();
    assert_eq!(named, Some(chain));
    engine.settle_owed_encodes(&|| false);
    assert!(engine.pending_memory_encodes().unwrap().is_empty());
    assert_eq!(node.publisher.state.lock().stop_encodes.len(), 1);
}

#[test]
fn a_stop_over_rounds_wakes_the_loop_of_the_owed_encodes() {
    let node = rounds_node(&[50_000, 20]);
    let id = node.create();
    let owed = &node.engine().core.encodes_owed;
    let woken = || owed.wait(std::time::Duration::ZERO).unwrap().by_event;
    assert!(!woken());
    node.engine()
        .handoff_pause(id, mutation(), running_handoff(8))
        .unwrap();
    assert!(woken());
}

#[test]
fn a_source_fallback_after_rounds_restores_at_once_from_the_image_its_publication_wanted() {
    let node = rounds_node(&[50_000, 20]);
    node.remote
        .serves_flattens
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let id = node.create();
    let paused = node
        .engine()
        .handoff_pause(id, mutation(), running_handoff(8))
        .unwrap();
    let artifact = paused.checkpoint().unwrap();
    settle(&node);
    // The stop's encode sealed the held capture's diff over the rounds, in objects that the
    // node's publication store holds whole.
    let chain = node.publisher.state.lock().stop_chains[0];
    // The commit ended the held VM: the sandbox is archived on the capture it kept.
    let engine = node.engine();
    let view = engine.get(id).unwrap();
    assert_eq!(view.state(), agentrun_node_store::NodeState::Ended);
    assert_eq!(view.entry().record.ended_here, Some(false));
    // The sealed chain was wanted by the build from its encode, before any restore asked.
    assert!(
        engine
            .core
            .flat_builds
            .due(std::time::Instant::now())
            .iter()
            .any(|wanted| wanted.chain == chain),
        "the encode wants an image of the sealed chain"
    );
    assert_eq!(engine.build_flat(&|| false).built, 1);

    // The targets failed: the source's own attempt, the first restore it is asked, runs over
    // the chain's image, never the diff alone.
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.digest = agentrun_identity::SemanticDigest::of_bytes(b"source fallback");
    let restored = engine
        .restore_archived(
            request,
            crate::ArchivedLease {
                tenancy: agentrun_identity::Tenancy(2),
                lease_until_ms: node.clock.now_ms() + 900_000,
                execution: None,
            },
            None,
            crate::StartOptions::default(),
        )
        .unwrap();
    assert_eq!(
        restored.sandbox.state(),
        agentrun_node_store::NodeState::Running
    );
    let images: Vec<_> = engine
        .core
        .flat
        .view()
        .into_iter()
        .filter(|image| image.chain == Some(chain))
        .collect();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].leases, 1, "the run maps the chain's image");
}

#[test]
fn a_held_capture_after_rounds_is_never_published_as_an_image_of_its_own() {
    // A driver that names the capture's file as a whole image: the diff holds only the pages
    // written since the last round, so it is still encoded over the rounds' chain.
    let node = rounds_node(&[50_000, 20]);
    node.host.inject(crate::testing::FakeFault::WholeMemory);
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), running_handoff(8))
        .unwrap();
    let relayed = node.archives.handoff_rounds.lock().clone();
    assert_eq!(relayed.len(), 2);
    settle(&node);
    let state = node.publisher.state.lock();
    let last = agentrun_identity::ChainIdentity::from_bytes(*relayed[1].memory_chain.as_bytes());
    assert_eq!(state.stop_encodes.len(), 1, "{:?}", state.stop_encodes);
    assert_eq!(state.stop_encodes[0].1, last);
    let plan = state
        .steps
        .iter()
        .find_map(memory_plan)
        .expect("a memory plan");
    assert!(plan.get("sealed").is_some(), "{plan}");
}

#[test]
fn rounds_and_their_stop_are_encoded_into_the_node_s_publication_store() {
    let node = rounds_node(&[20]);
    node.publisher.state.lock().round_encoder =
        Some(crate::subsystems::RoundEncoder::of(&node.settings));
    let id = node.create();
    node.engine()
        .handoff_pause(id, mutation(), running_handoff(8))
        .unwrap();
    // One round, which converged: a seed of the booted guest's memory, one page of it written.
    let relayed = node.archives.handoff_rounds.lock().clone();
    assert_eq!(relayed.len(), 1);
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let first = agentrun_identity::ChainIdentity::from_bytes(*relayed[0].memory_chain.as_bytes());
    let round =
        agentrun_publication::memory::sealed_chain(&store, first, relayed[0].artifact).unwrap();
    let round = round.document.document();
    assert_eq!(round.generations.len(), 1);
    assert_eq!(round.generations[0].owned_pages, round.total_pages());
    settle(&node);
    let state = node.publisher.state.lock();
    // Each try that found no chain lay over the round's, and the first that did was the last.
    assert!(!state.stop_encodes.is_empty());
    assert!(state.stop_chains.len() <= 1, "{:?}", state.stop_chains);
    assert!(
        state
            .stop_encodes
            .iter()
            .all(|(_, parent)| *parent == first)
    );
    let plan = state.steps.iter().find_map(memory_plan);
    let holes = agentrun_publication::memory::shows_holes(&node.settings.data_dir).unwrap();
    if !holes {
        // A filesystem that shows no holes page by page cannot say what the stop's diff holds:
        // the publication waits, and the guest's memory is never sent short.
        assert!(plan.is_none(), "{plan:?}");
        return;
    }
    let plan = plan.expect("a memory plan");
    let chain =
        agentrun_identity::ChainIdentity::parse(plan["sealed"]["chain"].as_str().unwrap()).unwrap();
    let stop =
        agentrun_publication::memory::sealed_chain(&store, chain, relayed[0].artifact).unwrap();
    let stop = stop.document.document();
    assert_eq!(stop.generations.len(), 2, "the round's and the stop's");
    assert_eq!(stop.vmm.backend, "fake");
}

#[test]
fn a_guest_resumed_from_a_checkpoint_takes_no_round() {
    let node = rounds_node(&[20]);
    let id = node.create();
    node.engine()
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    node.engine().resume(id, mutation()).unwrap();
    node.engine()
        .handoff_pause(id, mutation(), running_handoff(8))
        .unwrap();
    // Its first round would lie over the checkpoint it was paged from: the stop captures every
    // page, and no encode over rounds is owed.
    assert!(!node.host.calls().contains(&"take_round"));
    assert!(node.archives.handoff_rounds.lock().is_empty());
    settle(&node);
    assert!(node.publisher.state.lock().stop_encodes.is_empty());
}

/// The disk plan an encode step names, wherever the step's JSON holds it.
fn disk_plan(value: &serde_json::Value) -> Option<serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => map
            .get("disk")
            .filter(|plan| !plan.is_null())
            .cloned()
            .or_else(|| map.values().find_map(disk_plan)),
        serde_json::Value::Array(items) => items.iter().find_map(disk_plan),
        _ => None,
    }
}

/// A local node whose template's disk stands on `base`.
pub(crate) fn local_node_over(base: Option<&std::path::Path>) -> FakeNode {
    let node = FakeNode::local();
    stand_on(&node, base);
    node
}

/// The disk of the node's template stands on `base` from here on.
fn stand_on(node: &FakeNode, base: Option<&std::path::Path>) {
    let local = node.local.as_ref().unwrap();
    let mut record = (*local.template(crate::testing::TEMPLATE).unwrap()).clone();
    record.disk_base = base.map(std::path::Path::to_path_buf);
    if let Some(base) = base {
        let size = std::fs::metadata(base).unwrap().len();
        record.disk_mib = size >> 20;
        let agentrun_vmm_ir::Root::Block {
            backing: agentrun_vmm_ir::RootBacking::LocalChain { size_bytes, .. },
            ..
        } = &mut record.spec.root
        else {
            panic!("{:?}", record.spec.root);
        };
        *size_bytes = size;
    }
    local.install_template(record).unwrap();
}

/// A node of local disks whose template disk stands on an ext4 base in `dir`.
pub(crate) fn local_node_over_ext4(dir: &std::path::Path) -> FakeNode {
    let node = FakeNode::local();
    stand_on_ext4(&node, dir, 1_024);
    node
}

/// The disk of the node's template is from here on one of `mib` MiB, on a sparse base in `dir` that
/// holds an ext4 superblock (4 KiB blocks): a disk that the node may publish written.
fn stand_on_ext4(node: &FakeNode, dir: &std::path::Path, mib: u64) {
    let base = dir.join("base.ext4");
    let file = std::fs::File::create(&base).unwrap();
    file.set_len(mib << 20).unwrap();
    let mut superblock = [0u8; 1024];
    superblock[0x18] = 2;
    superblock[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    std::os::unix::fs::FileExt::write_all_at(&file, &superblock, 1024).unwrap();
    stand_on(node, Some(&base));
}

#[test]
fn a_checkpoint_s_held_disk_chain_is_encoded_as_layers_over_its_base() {
    let dir = tempfile::tempdir().unwrap();
    let node = local_node_over_ext4(dir.path());
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let plan = steps.iter().find_map(disk_plan).expect("a disk plan");
    let local = &plan["local"];
    // A handoff's target imports the layers from a peer, which serves them by digest.
    assert_eq!(local["content_names"], true, "{plan}");
    let file = local["file"].as_str().unwrap();
    assert!(
        file.starts_with("drive-") && file.ends_with(".img"),
        "{plan}"
    );
    let image = local["base"]["image"].as_str().unwrap();
    assert!(image.ends_with(file), "{plan}");
    let deltas = local["deltas"].as_array().unwrap();
    assert!(!deltas.is_empty(), "{plan}");
    // The deltas are the hold's chain, newest first, as the encoder walks it.
    let head = std::path::Path::new(deltas[0].as_str().unwrap());
    let chain = agentrun_chains::DiskChain::from_head(
        head.parent().unwrap(),
        &head.file_name().unwrap().to_string_lossy(),
    )
    .unwrap();
    assert_eq!(chain.sealed().len(), deltas.len());
}

#[test]
fn a_disk_that_no_guest_wrote_to_is_published_as_its_base() {
    let node = local_node_over(None);
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    assert!(!steps.is_empty());
    assert!(steps.iter().all(|step| disk_plan(step).is_none()));
}

/// A layered checkpoint of a node's sandbox standing for one restored over a served memory
/// device: its served record names `chain` (the chain a seed of its `memory.base` encodes,
/// unless another is given) as the chain the device served. The chain is another tenant's, as a
/// published template's is. Answers the checkpoint and the seed's document.
pub(crate) fn served_layers(
    node: &FakeNode,
    chain: Option<String>,
) -> (
    ArtifactId,
    agentrun_artifact_format::Frozen<agentrun_artifact_format::MemoryChainDocument>,
) {
    let engine = node.engine();
    let id = crate::testing::sandbox();
    engine.create(node.boot_request(id)).unwrap();
    let request = || SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    engine.snapshot(id, request()).unwrap();
    let artifact = engine.snapshot(id, request()).unwrap().artifact_id;
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let directory = std::path::Path::new(&record.directory);
    let state = directory.join("state-for-the-seed");
    std::fs::write(&state, b"served vm state").unwrap();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let image = directory.join(crate::subsystems::MEMORY_BASE);
    let len = std::fs::metadata(&image).unwrap().len();
    let seed = agentrun_publication::memory::encode_seed(
        &store,
        &agentrun_publication::memory::SeedInput {
            image: &image,
            state: &state,
            regions: &[agentrun_artifact_format::Region { guest_base: 0, len }],
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: "fake".to_owned(),
                snapshot_format: "fake-v1".to_owned(),
                cpu_template: "T0".to_owned(),
            },
            compression: Default::default(),
            subject: ArtifactId::new_v7(false, crate::testing::other_tenant()),
            producer: "test",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    std::fs::remove_file(&state).unwrap();
    let manifest =
        chain.unwrap_or_else(|| String::from_utf8(seed.document.bytes().to_vec()).unwrap());
    let document = agentrun_identity::ObjectDigest::of_bytes(manifest.as_bytes());
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: Some(crate::subsystems::ServedChain { document, manifest }),
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    };
    std::fs::write(
        directory.join(crate::subsystems::SERVED_CLOSURE),
        serde_json::to_vec(&closure).unwrap(),
    )
    .unwrap();
    (artifact, seed.document)
}

/// Only Linux: the pages that a guest wrote into a layer of its memory are those that the layer's
/// file has blocks for, which no other system tells page by page.
#[cfg(target_os = "linux")]
#[test]
fn memory_layers_over_a_served_chain_are_published_as_one_generation_over_it() {
    let node = FakeNode::layered();
    let engine = node.engine();
    let (artifact, served) = served_layers(&node, None);
    let parent = served.identity();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let plan = steps.iter().find_map(memory_plan).expect("a memory plan");
    let sealed = &plan["sealed"];
    assert_eq!(sealed["file"], crate::subsystems::MEMORY_BASE, "{plan}");
    // The chain extends the one the device served by one generation, and the row names it.
    let chain = agentrun_identity::ChainIdentity::parse(sealed["chain"].as_str().unwrap()).unwrap();
    assert_ne!(chain, parent);
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let encoded = agentrun_publication::memory::sealed_chain(&store, chain, artifact).unwrap();
    let generations = &encoded.document.document().generations;
    let parents = &served.document().generations;
    assert_eq!(generations.len(), parents.len() + 1);
    assert_eq!(generations[..parents.len()], parents[..]);
    assert!(agentrun_publication::memory::holds_whole(&store, chain).unwrap());
    let named = steps
        .iter()
        .find_map(memory_chain)
        .expect("the row names a chain");
    assert_eq!(named.as_str(), Some(chain.to_string().as_str()));
    // The store held the served chain already: nothing was fetched for it.
    assert_eq!(
        node.remote
            .fetches
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}

/// A served guest's publication fetches nothing of what its memory lies over: it names it. What
/// the origin turns out to lack is fetched then, and the same closure is sent again.
#[test]
fn a_publication_over_a_served_closure_names_what_the_origin_holds() {
    use std::sync::atomic::Ordering::SeqCst;
    let node = FakeNode::layered_with(|settings| {
        settings.durable_origin = Some("o1".to_owned());
    });
    let engine = node.engine();
    let (artifact, served) = served_layers(&node, None);
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let path = std::path::Path::new(&record.directory).join(crate::subsystems::SERVED_CLOSURE);
    let mut closure: crate::subsystems::ServedClosure =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let data = agentrun_publication::memory::data_objects(&served);
    let origin = tempfile::tempdir().unwrap();
    for object in &data {
        closure
            .grants
            .push(agentrun_node_channel::records::backing::Grant {
                blob: object.name.to_string(),
                copy: agentrun_identity::CopyId::new_v7(),
            });
        let at = origin.path().join(object.name.to_string());
        std::fs::rename(store.object_path(&object.name), &at).unwrap();
        let key = crate::entry::remote::granted_key(&closure.grants, object.name);
        node.remote.objects.lock().insert(key, at);
    }
    assert!(!data.is_empty());
    std::fs::write(&path, serde_json::to_vec(&closure).unwrap()).unwrap();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    assert_eq!(node.remote.fetches.load(SeqCst), 0);

    let names: Vec<_> = data.iter().map(|object| object.name).collect();
    let sent = |new| PublicationOutcome::Sent {
        location: "origin://o1/roots/x".to_owned(),
        objects: (data.iter())
            .map(|object| agentrun_publication::SentCopy {
                name: object.name,
                copy: agentrun_identity::CopyId::new_v7(),
                size: object.size,
                new,
            })
            .collect(),
        sent_bytes: 0,
        present_bytes: 0,
    };
    let encoded = PublicationOutcome::Encoded {
        content: agentrun_publication::EncodedContent {
            manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
            manifest: "{}".to_owned(),
            memory_chain: None,
            rootfs_chain: None,
            objects: 1,
            bytes: 1,
        },
    };
    node.publisher.state.lock().outcomes = vec![
        encoded,
        PublicationOutcome::Unreferenced {
            names: names.clone(),
        },
        sent(true),
    ];
    let done = engine.turn_publication(artifact).unwrap();
    assert_eq!(done.phase, JobPhase::Published, "{done:?}");
    let steps = node.publisher.state.lock().steps.clone();
    let kinds: Vec<_> = steps.iter().map(|step| step["step"].clone()).collect();
    assert_eq!(kinds, ["encode", "send", "send"]);
    let named = &steps[0]["memory"]["sealed"]["referenced"];
    assert_eq!(named.as_array().unwrap().len(), data.len(), "{named}");
    assert_eq!(node.remote.fetches.load(SeqCst), 1);
    for object in &data {
        assert!(store.holds(&object.name, object.size), "{}", object.name);
    }
    // Stored by this node, it is held here.
    let held = held_objects(&node, artifact).unwrap();
    assert_eq!(held.len(), data.len());
}

#[test]
fn a_handoff_over_a_served_closure_names_the_copies_that_closure_grants() {
    let node = FakeNode::layered();
    node.archives
        .peers
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let engine = node.engine();
    let (artifact, served) = served_layers(&node, None);
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let path = std::path::Path::new(&record.directory).join(crate::subsystems::SERVED_CLOSURE);
    let mut closure: crate::subsystems::ServedClosure =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let object = agentrun_publication::memory::document_objects(served.document())[0].name;
    let copy = agentrun_identity::CopyId::new_v7();
    closure.grants = vec![agentrun_node_channel::records::backing::Grant {
        blob: object.to_string(),
        copy,
    }];
    std::fs::write(&path, serde_json::to_vec(&closure).unwrap()).unwrap();
    let mut handoff = order(artifact, OperationId::new_create());
    handoff.kind = PublicationKind::Archive;
    handoff.encode.class = StepClass::Handoff;
    engine.ensure_publication(handoff).unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let send = steps
        .iter()
        .find(|step| step["step"] == "send")
        .expect("a send step");
    assert_eq!(send["peers_only"], true, "{send}");
    assert_eq!(
        send["granted"],
        serde_json::json!([{ "name": object.to_string(), "copy": copy }]),
        "a target reads what no peer serves by the copy the origin holds"
    );
}

#[test]
fn memory_over_a_served_chain_no_plan_extends_is_refused_never_sent_as_its_hole() {
    let node = FakeNode::layered();
    let engine = node.engine();
    // The record names a chain of another guest's size.
    let work = tempfile::tempdir().unwrap();
    let image = work.path().join("memory");
    std::fs::File::create(&image)
        .unwrap()
        .set_len(4096)
        .unwrap();
    let state = work.path().join("state");
    std::fs::write(&state, b"vm state").unwrap();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let other = agentrun_publication::memory::encode_seed(
        &store,
        &agentrun_publication::memory::SeedInput {
            image: &image,
            state: &state,
            regions: &[agentrun_artifact_format::Region {
                guest_base: 0,
                len: 4096,
            }],
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: "fake".to_owned(),
                snapshot_format: "fake-v1".to_owned(),
                cpu_template: "T0".to_owned(),
            },
            compression: Default::default(),
            subject: ArtifactId::new_v7(false, crate::testing::tenant()),
            producer: "test",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    let manifest = String::from_utf8(other.document.bytes().to_vec()).unwrap();
    let (artifact, _) = served_layers(&node, Some(manifest));
    let error = engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap_err();
    assert!(
        matches!(error, crate::EngineError::ArtifactUnavailable { .. }),
        "{error:?}"
    );
    assert!(node.publisher.state.lock().steps.is_empty());
}

// ---- a handoff's export record

/// A job of `artifact` that the fake publisher answers as a handoff held for the peers, its
/// root `root` binding copies of `objects`; their files laid in the publication store.
fn held_export(
    node: &FakeNode,
    artifact: ArtifactId,
    root: agentrun_identity::ObjectDigest,
    objects: &[agentrun_identity::ObjectDigest],
) {
    laid_job(node, artifact, root, objects, false);
    let turned = node.engine().publication_status(artifact).unwrap().unwrap();
    assert_eq!(turned.held_root, Some(root.to_string()));
}

/// A job of `artifact` that the fake publisher answers as stored at the origin, its readiness
/// acknowledged: a landed publication, its root `root` binding copies of `objects`.
fn landed(
    node: &FakeNode,
    artifact: ArtifactId,
    root: agentrun_identity::ObjectDigest,
    objects: &[agentrun_identity::ObjectDigest],
) {
    laid_job(node, artifact, root, objects, true);
    let ready = node.engine().publication_readied(artifact).unwrap();
    assert_eq!(ready.phase, JobPhase::Ready);
}

/// A job of `artifact` published with its root `root` binding copies of `objects`, their files
/// laid in the publication store: sent to the origin, else held for the peers. Its manifest's
/// digest is the root's.
fn laid_job(
    node: &FakeNode,
    artifact: ArtifactId,
    root: agentrun_identity::ObjectDigest,
    objects: &[agentrun_identity::ObjectDigest],
    sent: bool,
) {
    use agentrun_artifact_format::ObjectName;
    let published = node.engine().core.publication_dir();
    let copies: Vec<agentrun_publication::SentCopy> = objects
        .iter()
        .map(|object| {
            let name = ObjectName::Content(*object);
            let file = published.join("objects").join(name.to_string());
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"bytes").unwrap();
            agentrun_publication::SentCopy {
                name,
                copy: agentrun_identity::CopyId::new_v7(),
                size: 5,
                new: true,
            }
        })
        .collect();
    std::fs::create_dir_all(published.join("roots")).unwrap();
    std::fs::write(published.join("roots").join(root.to_string()), b"root").unwrap();
    std::fs::write(published.join(format!("{artifact}.root")), root.to_string()).unwrap();
    {
        let mut state = node.publisher.state.lock();
        state.outcomes.push(PublicationOutcome::Encoded {
            content: agentrun_publication::EncodedContent {
                manifest_digest: agentrun_identity::ContentDigest::from_bytes(*root.as_bytes()),
                manifest: "{}".to_owned(),
                memory_chain: None,
                rootfs_chain: None,
                objects: objects.len() as u64,
                bytes: 5,
            },
        });
        state.outcomes.push(if sent {
            PublicationOutcome::Sent {
                location: format!("roots/{root}"),
                objects: copies,
                sent_bytes: 5,
                present_bytes: 0,
            }
        } else {
            PublicationOutcome::Held {
                root: root.to_string(),
                objects: copies,
            }
        });
    }
    let engine = node.engine();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    let turned = engine.turn_publication(artifact).unwrap();
    assert_eq!(turned.phase, JobPhase::Published);
    // A held root binds nothing at an origin: its record keeps the copies as the export's.
    let record = super::read_job(&engine.core, &artifact)
        .unwrap()
        .unwrap()
        .record;
    assert_eq!(record.copies.len(), objects.len());
    assert_eq!(turned.copies.len(), if sent { objects.len() } else { 0 });
}

fn digest(n: u8) -> agentrun_identity::ObjectDigest {
    agentrun_identity::ObjectDigest::from_bytes([n; 32])
}

fn content_file(node: &FakeNode, n: u8) -> std::path::PathBuf {
    node.engine()
        .core
        .publication_dir()
        .join("objects")
        .join(agentrun_artifact_format::ObjectName::Content(digest(n)).to_string())
}

#[test]
fn a_release_reclaims_a_handoffs_export_but_what_another_record_names() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    held_export(&node, artifact, digest(7), &[digest(1), digest(2)]);
    // The export is learned as held with every object it holds.
    assert_eq!(engine.held_manifests(), vec![digest(7)]);
    // Object 2 is also another import's.
    crate::entry::held::keep_entry(
        &crate::entry::held::imports_dir(&node.settings.data_dir).join("other.entry"),
        digest(9),
        &[digest(2)],
    );

    assert!(
        engine
            .release_artifact(artifact.tenant(), artifact)
            .unwrap()
    );
    assert!(!content_file(&node, 1).exists());
    assert!(content_file(&node, 2).is_file());
    let published = engine.core.publication_dir();
    assert!(!published.join("roots").join(digest(7).to_string()).exists());
    assert!(!published.join(format!("{artifact}.root")).exists());
    // The record names nothing now, and the held index forgot what went.
    let status = engine.publication_status(artifact).unwrap().unwrap();
    assert!(status.copies.is_empty() && status.held_root.is_none());
    // Its manifest is no longer held, and is not learned again.
    assert!(engine.held_manifests().is_empty());
    crate::entry::publish::learn_published(&engine.core);
    assert!(engine.held_manifests().is_empty());
}

#[test]
fn the_sweep_reclaims_an_export_whose_artifact_has_no_row() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    held_export(&node, artifact, digest(7), &[digest(1)]);
    assert_eq!(engine.sweep().exports_reclaimed, 0, "its row still stands");
    engine
        .core
        .store
        .node()
        .write(agentrun_node_store::WriterUse::StepRecords, |txn| {
            txn.delete_artifact(&artifact)
        })
        .unwrap();
    assert_eq!(engine.sweep().exports_reclaimed, 1);
    assert!(!content_file(&node, 1).exists());
    assert_eq!(engine.sweep().exports_reclaimed, 0, "reclaimed once");
}

#[test]
fn a_release_of_a_checkpoint_whose_publication_owes_work_is_refused() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    assert!(
        engine
            .release_artifact(artifact.tenant(), artifact)
            .is_err()
    );
    // Readied, it no longer holds the checkpoint here.
    engine.turn_publication(artifact).unwrap();
    engine.publication_readied(artifact).unwrap();
    assert!(
        engine
            .release_artifact(artifact.tenant(), artifact)
            .unwrap()
    );
}

// ---- landed publications

#[test]
fn the_guard_evicts_landed_publications_the_oldest_first_and_keeps_what_another_names() {
    let node = FakeNode::new();
    let engine = node.engine();
    let (older, younger) = (snapshot(&node), snapshot(&node));
    landed(&node, older, digest(7), &[digest(1), digest(2), digest(3)]);
    node.clock.advance(1_000);
    landed(&node, younger, digest(8), &[digest(3)]);
    assert_eq!(engine.held_manifests(), vec![digest(7), digest(8)]);
    // No pressure: nothing goes.
    assert_eq!(engine.guard_disk().landed_evicted, 0);

    // 88 bytes of 100 used: 13 above the mark eviction works toward; the older frees 14.
    node.disk.set(100, 12);
    let report = engine.guard_disk();
    assert_eq!(report.landed_evicted, 1, "{report:?}");
    assert_eq!(report.landed_evicted_bytes, 14);
    assert!(!content_file(&node, 1).exists() && !content_file(&node, 2).exists());
    assert!(content_file(&node, 3).is_file(), "the younger names it");
    let published = engine.core.publication_dir();
    assert!(!published.join("roots").join(digest(7).to_string()).exists());
    assert!(
        published
            .join("roots")
            .join(digest(8).to_string())
            .is_file()
    );
    assert_eq!(engine.held_manifests(), vec![digest(8)]);
    crate::entry::publish::learn_published(&engine.core);
    assert_eq!(
        engine.held_manifests(),
        vec![digest(8)],
        "an evicted one is not learned again"
    );
    assert!(
        engine
            .publication_status(older)
            .unwrap()
            .unwrap()
            .copies
            .is_empty()
    );

    // Evicted once: the next pass takes the younger.
    let report = engine.guard_disk();
    assert_eq!(report.landed_evicted, 1, "{report:?}");
    assert!(!content_file(&node, 3).exists());
    assert!(engine.held_manifests().is_empty());
    assert_eq!(engine.guard_disk().landed_evicted, 0);
}

#[test]
fn an_ended_publications_files_are_reclaimed_before_retention_drops_its_row() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    landed(&node, artifact, digest(7), &[digest(1)]);
    assert_eq!(engine.sweep().ended_reclaimed, 0, "it ended just now");
    let retention = engine.store().config().terminal_retention;
    node.clock
        .advance(i64::try_from(retention.as_millis()).unwrap() / 2 + 1);
    assert_eq!(engine.sweep().ended_reclaimed, 1);
    assert!(!content_file(&node, 1).exists());
    assert_eq!(engine.sweep().ended_reclaimed, 0, "reclaimed once");
}

#[test]
fn ended_publications_go_in_one_sweep_and_an_object_that_a_later_one_names_stays() {
    let node = FakeNode::new();
    let engine = node.engine();
    let half = i64::try_from(engine.store().config().terminal_retention.as_millis()).unwrap() / 2;
    let artifacts: Vec<_> = (0..super::RECLAIM_BATCH + 1)
        .map(|_| snapshot(&node))
        .collect();
    let (last, first) = artifacts.split_last().unwrap();
    // Each names an object of its own and one that all of them name; the first two share a third.
    for (at, artifact) in first.iter().enumerate() {
        let own = 10 + u8::try_from(at).unwrap();
        let shared: &[u8] = if at < 2 { &[1, 2] } else { &[1] };
        let mut objects = vec![digest(own)];
        objects.extend(shared.iter().map(|byte| digest(*byte)));
        landed(&node, *artifact, digest(100 + own), &objects);
    }
    node.clock.advance(half);
    landed(&node, *last, digest(250), &[digest(1)]);
    node.clock.advance(1);

    assert_eq!(engine.sweep().ended_reclaimed, first.len());
    let left = |byte| content_file(&node, byte).exists();
    assert!((10..10 + first.len()).all(|own| !left(u8::try_from(own).unwrap())));
    assert!(!left(2), "nobody names it any more");
    assert!(left(1), "the one that is not due yet names it");

    node.clock.advance(half);
    assert_eq!(engine.sweep().ended_reclaimed, 1);
    assert!(!left(1));
}

#[test]
fn an_ended_publication_goes_beside_one_that_owes_work_and_not_beside_an_encoder() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    landed(&node, artifact, digest(7), &[digest(1)]);
    let half = i64::try_from(engine.store().config().terminal_retention.as_millis()).unwrap() / 2;
    node.clock.advance(half + 1);
    let owing = snapshot(&node);
    engine
        .ensure_publication(order(owing, OperationId::new_create()))
        .unwrap();

    let published = engine.core.publication_dir();
    let store = agentrun_publication::store::PublicationStore::open(&published).unwrap();
    let encoding = store.encoding().unwrap().unwrap();
    assert_eq!(engine.sweep().ended_reclaimed, 0);
    assert!(content_file(&node, 1).exists());
    drop(encoding);

    assert_eq!(engine.sweep().ended_reclaimed, 1);
    assert!(!content_file(&node, 1).exists());
}

/// Lays the object `n` in the publication store and records it as one that nothing names.
fn loose(node: &FakeNode, name: &agentrun_artifact_format::ObjectName) -> std::path::PathBuf {
    let core = &node.engine().core;
    let file = core
        .publication_dir()
        .join("objects")
        .join(name.to_string());
    std::fs::write(&file, b"bytes").unwrap();
    crate::entry::maintenance::record_candidates(
        core,
        crate::testing::sandbox(),
        OperationId::new_create(),
        std::iter::once(name.to_string()),
    )
    .unwrap();
    file
}

#[test]
fn a_publication_that_owes_work_keeps_all_that_it_names_and_stops_no_reclaim() {
    use agentrun_artifact_format::{DiskChainDocument, ObjectName};
    use agentrun_publication::{DiskBase, DiskPlan, LocalDisk};
    let node = FakeNode::new();
    let engine = node.engine();
    let core = &engine.core;
    let (disk, _) = node.publish_chain(8 << 20, 1, false);
    let document = DiskChainDocument::decode(&disk.document).unwrap();
    let artifact = encoded_over(&node, &disk.document);
    // What the encode wrote beside the chain is in the record that it left in the store alone.
    let blob = ObjectName::Content(digest(1));
    let encoded = serde_json::json!({
        "artifact_id": artifact,
        "operation_id": OperationId::new_create(),
        "manifest": "{}",
        "manifest_digest": agentrun_identity::ContentDigest::of_bytes(b"m"),
        "template": "t",
        "agent_version": "1.0",
        "manifest_file": "m.json",
        "blobs": [{ "name": blob.to_string(), "size": 5, "media_type": "application/octet-stream" }],
        "manifest_object": digest(2).to_string(),
    });
    let committed = core
        .publication_dir()
        .join(format!("{artifact}.encoded.json"));
    std::fs::write(&committed, serde_json::to_vec(&encoded).unwrap()).unwrap();
    // An operator is asked, and may take days.
    node.publisher
        .state
        .lock()
        .outcomes
        .push(failed(FailureClass::Blocked));
    node.clock.advance(3_600_000);
    let blocked = engine.turn_publication(artifact).unwrap();
    assert_eq!(blocked.phase, JobPhase::Blocked);

    let retired_beside = |kept: &[&ObjectName]| {
        let stray = loose(&node, &ObjectName::Content(digest(9)));
        let kept: Vec<_> = kept.iter().map(|name| loose(&node, name)).collect();
        node.clock.advance(1);
        engine.sweep();
        assert!(!stray.exists(), "an object that nothing names goes");
        kept.iter().map(|file| file.exists()).collect::<Vec<_>>()
    };
    let layers = [&document.lowers[0].name, &document.lowers[1].name];
    assert_eq!(retired_beside(&[&blob, layers[0], layers[1]]), [true; 3]);

    // Before its encode has written anything, the job keeps the chain that the encode reads.
    let base = node.dir.path().join("base.chain.json");
    std::fs::write(&base, &disk.document).unwrap();
    std::fs::remove_file(&committed).unwrap();
    let mut job = super::read_job(core, &artifact).unwrap().unwrap();
    job.phase = JobPhase::Encoding;
    job.record.encoded = None;
    job.record.next_at_ms = i64::MAX;
    job.record.encode.disk = Some(DiskPlan::Local(LocalDisk {
        file: "drive-0.img".to_owned(),
        base: DiskBase::Chain(base),
        deltas: Vec::new(),
        compression: Default::default(),
        content_names: false,
        recorded: None,
        derived_from: None,
        shared: None,
    }));
    assert!(super::swap(core, JobPhase::Blocked, &job).unwrap());
    assert_eq!(
        retired_beside(&[&blob, layers[0], layers[1]]),
        [false, true, true]
    );

    // A phase that this build does not know keeps its names too.
    let mut row = job.row(core.now_ms()).unwrap();
    row.phase = "of_a_later_build".to_owned();
    let moved = super::write_job(core, &job.record.operation_id, |txn| {
        txn.swap_publication_intent(JobPhase::Encoding.as_str(), &row)
    });
    assert!(moved.unwrap());
    assert_eq!(retired_beside(&layers), [true; 2]);
}

#[test]
fn an_ended_job_stays_as_long_as_the_settings_say() {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.terminal_retention = std::time::Duration::from_secs(60);
    });
    let engine = node.engine();
    let artifact = snapshot(&node);
    landed(&node, artifact, digest(7), &[digest(1)]);
    node.clock.advance(30_001);
    assert_eq!(engine.sweep().ended_reclaimed, 1);
    assert!(engine.publication_status(artifact).unwrap().is_some());
    node.clock.advance(30_000);
    engine.sweep();
    assert_eq!(engine.publication_status(artifact).unwrap(), None);
}

#[test]
fn a_published_job_nobody_calls_ready_ends_by_itself() {
    let node = FakeNode::new();
    let engine = node.engine();
    let artifact = snapshot(&node);
    laid_job(&node, artifact, digest(7), &[digest(1)], true);
    let phase = || engine.publication_status(artifact).unwrap().unwrap().phase;
    let half = i64::try_from(engine.store().config().terminal_retention.as_millis()).unwrap() / 2;
    node.clock.advance(half - 1);
    engine.sweep();
    assert_eq!(phase(), JobPhase::Published, "its commit may still name it");
    node.clock.advance(2);
    assert_eq!(engine.sweep().ended_reclaimed, 0, "it ended just now");
    assert_eq!(phase(), JobPhase::Ready);
    node.clock.advance(half + 1);
    assert_eq!(engine.sweep().ended_reclaimed, 1);
    assert!(!content_file(&node, 1).exists());
}

/// The node has another VMM or host kernel since the capture. The checkpoint is restored where its
/// own format is read, which is no longer here.
#[test]
fn a_checkpoint_keeps_the_format_of_its_capture_over_a_restart_under_another() {
    use agentrun_vmm_driver::Driver as _;
    use agentrun_vmm_ir::{IoEngine, KvmAbiClass, RestoreFormatKey};

    let mut node = FakeNode::new();
    let sandbox = node.create();
    let request = crate::SnapshotRequest {
        mutation: crate::testing::mutation(),
        hook_timeout_ms: None,
    };
    let artifact = (node.engine().snapshot(sandbox, request))
        .unwrap()
        .artifact_id;
    let format = |node: &FakeNode| {
        let record = node.engine().checkpoint_record(&artifact).unwrap();
        record.restore_format
    };
    let wrote = format(&node);
    assert_eq!(wrote, RestoreFormatKey::simulated().unwrap());

    let abi = KvmAbiClass::Linux {
        major: 6,
        minor: 12,
        pvm: true,
    };
    let later = RestoreFormatKey::firecracker(IoEngine::Async, abi, 9, 0).unwrap();
    node.host.write_format(later.clone());
    node.restart();
    assert_eq!(node.engine().driver().restore_format_key(), later);
    assert_eq!(format(&node), wrote);
    let stated = crate::restore_format_of(&later);
    assert_eq!(stated.virt, Some(agentrun_internal_api::models::Virt::Pvm));
    assert_ne!(stated.family, crate::restore_format_of(&wrote).family);
}
