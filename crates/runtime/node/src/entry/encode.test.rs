#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_artifact_format::{Region, VmmIdentity};
use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, ChainIdentity, SandboxId};
use agentrun_node_store::{BodyCodec, EncodeOwner, NodeState, WriterUse};
use agentrun_publication::memory::{SeedInput, encode_seed};
use agentrun_publication::selected::{SelectedResult, Settled};
use agentrun_publication::store::PublicationStore;

use crate::PauseRequest;
use crate::engine::CheckpointRecord;
use crate::kp::{Point, hook};
use crate::testing::{FakeNode, mutation};

fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

/// A paused sandbox whose checkpoint owes its memory encode.
fn owing(node: &FakeNode) -> (SandboxId, ArtifactId) {
    let id = node.create();
    let paused = node.engine().pause(id, pause()).unwrap();
    let artifact = paused.checkpoint().unwrap();
    node.engine()
        .owe_memory_encode(artifact, id, EncodeOwner::Pause)
        .unwrap();
    (id, artifact)
}

/// A chain seeded from a small image whose bytes are `fill`: two fills, two chains.
fn chain(artifact: ArtifactId, fill: u8) -> SelectedResult {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("memory.bin");
    let state = dir.path().join("vmstate.bin");
    std::fs::write(&image, vec![fill; 4 * 4096]).unwrap();
    std::fs::write(&state, b"state").unwrap();
    let store = PublicationStore::open(&dir.path().join("store")).unwrap();
    let encoded = encode_seed(
        &store,
        &SeedInput {
            image: &image,
            state: &state,
            regions: &[Region {
                guest_base: 0,
                len: 4 * 4096,
            }],
            vmm: VmmIdentity {
                backend: "firecracker".to_owned(),
                snapshot_format: "firecracker-14".to_owned(),
                cpu_template: "T2".to_owned(),
            },
            compression: agentrun_publication::Compression::None,
            subject: artifact,
            producer: "agentrun-test 1",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    SelectedResult {
        document: encoded.document,
        objects: encoded.objects,
    }
}

/// An encoder that counts its runs.
fn counted(
    runs: &Arc<AtomicUsize>,
    result: SelectedResult,
) -> impl FnOnce() -> Result<SelectedResult, BoxError> + Send + use<> {
    let runs = Arc::clone(runs);
    move || {
        runs.fetch_add(1, Ordering::SeqCst);
        Ok(result)
    }
}

/// Settles once with a crash armed at `point`: the call ends where it stands.
fn crash_at(node: &FakeNode, artifact: ArtifactId, point: &'static str, result: SelectedResult) {
    hook::arm(move |at, _| at == Point::Named(point));
    let crashed = std::panic::catch_unwind(AssertUnwindSafe(|| {
        node.engine()
            .settle_memory_encode(artifact, move || Ok(result))
    }));
    hook::disarm();
    assert!(crashed.is_err(), "the settle reached {point}");
}

fn sandbox_chain(node: &FakeNode, id: SandboxId) -> Option<ChainIdentity> {
    let entry = node.engine().core.row(&id)?;
    entry
        .record
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.memory_chain.as_ref())
        .and_then(|section| section.value().get("document").cloned())
        .and_then(|value| value.as_str().map(str::to_owned))
        .and_then(|text| ChainIdentity::parse(&text).ok())
}

fn row_state(node: &FakeNode, artifact: ArtifactId) -> Option<String> {
    node.engine()
        .pending_memory_encodes()
        .unwrap()
        .into_iter()
        .find(|row| row.artifact_id == artifact)
        .map(|row| {
            row.body
                .decode::<super::EncodeRecord>("memory_encodes")
                .unwrap()
                .state
        })
}

#[test]
fn an_encode_selects_then_installs_both_projections_and_removes_its_row() {
    let node = FakeNode::new();
    let (id, artifact) = owing(&node);
    let a = chain(artifact, 0xa);
    let runs = Arc::new(AtomicUsize::new(0));
    let settled = node
        .engine()
        .settle_memory_encode(artifact, counted(&runs, a.clone()))
        .unwrap();
    assert!(
        matches!(
            &settled,
            Settled::Installed {
                encoded: true,
                repairs: 0,
                ..
            }
        ),
        "{settled:?}"
    );
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(
        node.engine().installed_memory_chain(artifact).unwrap(),
        Some(a.identity())
    );
    assert_eq!(sandbox_chain(&node, id), Some(a.identity()));
    assert_eq!(row_state(&node, artifact), None);
    // The row is gone: the artifact row is the truth, and nothing encodes again.
    let again = node
        .engine()
        .settle_memory_encode(artifact, counted(&runs, a))
        .unwrap();
    assert_eq!(again, Settled::Gone);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn e1_a_crash_before_select_leaves_the_row_pending_and_the_retry_installs_its_own() {
    let node = FakeNode::new();
    let (id, artifact) = owing(&node);
    let a = chain(artifact, 0xa);
    let b = chain(artifact, 0xb);
    crash_at(&node, artifact, "E1", a.clone());
    assert_eq!(row_state(&node, artifact).as_deref(), Some("pending"));
    assert_eq!(
        node.engine().installed_memory_chain(artifact).unwrap(),
        None
    );
    let runs = Arc::new(AtomicUsize::new(0));
    node.engine()
        .settle_memory_encode(artifact, counted(&runs, b.clone()))
        .unwrap();
    assert_eq!(runs.load(Ordering::SeqCst), 1, "B is encoded");
    assert_eq!(
        node.engine().installed_memory_chain(artifact).unwrap(),
        Some(b.identity())
    );
    assert_eq!(sandbox_chain(&node, id), Some(b.identity()));
    assert_ne!(a.identity(), b.identity());
    assert_eq!(row_state(&node, artifact), None);
}

#[test]
fn e2_a_crash_after_select_installs_the_selected_result_and_never_encodes_again() {
    let node = FakeNode::new();
    let (id, artifact) = owing(&node);
    let a = chain(artifact, 0xa);
    crash_at(&node, artifact, "E2", a.clone());
    assert_eq!(row_state(&node, artifact).as_deref(), Some("selected"));
    assert_eq!(
        node.engine().installed_memory_chain(artifact).unwrap(),
        None
    );
    let runs = Arc::new(AtomicUsize::new(0));
    let settled = node
        .engine()
        .settle_memory_encode(artifact, counted(&runs, chain(artifact, 0xb)))
        .unwrap();
    assert!(matches!(settled, Settled::Installed { encoded: false, .. }));
    assert_eq!(
        runs.load(Ordering::SeqCst),
        0,
        "a selected row never encodes"
    );
    assert_eq!(
        node.engine().installed_memory_chain(artifact).unwrap(),
        Some(a.identity())
    );
    assert_eq!(sandbox_chain(&node, id), Some(a.identity()));
    assert_eq!(row_state(&node, artifact), None);
}

#[test]
fn e3_and_e4_resume_from_the_row() {
    for point in ["E3", "E4"] {
        let node = FakeNode::new();
        let (id, artifact) = owing(&node);
        let a = chain(artifact, 0xa);
        crash_at(&node, artifact, point, a.clone());
        assert_eq!(row_state(&node, artifact).as_deref(), Some("selected"));
        assert_eq!(
            node.engine().installed_memory_chain(artifact).unwrap(),
            Some(a.identity()),
            "{point}: the artifact projection stands"
        );
        assert_eq!(
            sandbox_chain(&node, id).is_some(),
            point == "E4",
            "{point}: the sandbox projection"
        );
        let runs = Arc::new(AtomicUsize::new(0));
        let settled = node
            .engine()
            .settle_memory_encode(artifact, counted(&runs, chain(artifact, 0xb)))
            .unwrap();
        assert!(matches!(
            settled,
            Settled::Installed {
                encoded: false,
                repairs: 0,
                ..
            }
        ));
        assert_eq!(runs.load(Ordering::SeqCst), 0);
        assert_eq!(sandbox_chain(&node, id), Some(a.identity()));
        assert_eq!(
            row_state(&node, artifact),
            None,
            "{point}: the row is finished"
        );
    }
}

#[test]
fn e5_a_kill_meanwhile_ends_the_row_and_the_encode_writes_nothing() {
    let node = FakeNode::new();
    let (id, artifact) = owing(&node);
    let engine = node.engine().clone();
    let a = chain(artifact, 0xa);
    let settled = node
        .engine()
        .settle_memory_encode(artifact, move || {
            // The sandbox is killed after the encode wrote its objects, before its select.
            engine.kill(id, mutation()).unwrap();
            Ok(a)
        })
        .unwrap();
    assert_eq!(settled, Settled::Gone);
    assert_eq!(row_state(&node, artifact), None);
    assert_eq!(
        node.engine().installed_memory_chain(artifact).unwrap(),
        None
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Ended);
}

#[test]
fn a_planted_chain_is_repaired_from_the_selected_result() {
    let node = FakeNode::new();
    let (_, artifact) = owing(&node);
    let c = chain(artifact, 0xc);
    // The artifact row holds a planted chain C.
    node.engine()
        .store()
        .node()
        .write(WriterUse::StepRecords, |txn| {
            let mut row = txn.artifact(&artifact)?.unwrap();
            let mut record: CheckpointRecord = row.body.decode("artifacts")?;
            record.memory_chain = Some(serde_json::json!({ "document": c.identity().to_string() }));
            row.body = BodyCodec::json("artifacts", &record)?;
            txn.put_artifact(&row)
        })
        .unwrap();
    let a = chain(artifact, 0xa);
    let settled = node
        .engine()
        .settle_memory_encode(artifact, move || Ok(a.clone()))
        .unwrap();
    assert!(
        matches!(settled, Settled::Installed { repairs: 1, .. }),
        "{settled:?}"
    );
    assert_ne!(
        node.engine().installed_memory_chain(artifact).unwrap(),
        Some(c.identity())
    );
}

#[test]
fn concurrent_callers_encode_once() {
    let node = FakeNode::new();
    let (_, artifact) = owing(&node);
    let a = chain(artifact, 0xa);
    let runs = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let engine = node.engine().clone();
            let encoder = counted(&runs, a.clone());
            std::thread::spawn(move || engine.settle_memory_encode(artifact, encoder).unwrap())
        })
        .collect();
    let settled: Vec<Settled> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    assert_eq!(
        settled
            .iter()
            .filter(|s| matches!(s, Settled::Installed { .. }))
            .count(),
        1
    );
}

fn restores(node: &FakeNode) -> usize {
    node.host
        .calls()
        .iter()
        .filter(|call| **call == "restore")
        .count()
}

fn is_unavailable(error: &crate::EngineError) -> bool {
    agentrun_error::ErrorExt::status_code(error)
        == agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::ArtifactUnavailable)
}

/// Marks the checkpoint of `id`'s pause as a held capture's diff over rounds.
fn mark_diff(node: &FakeNode, id: SandboxId) {
    let entry = node.engine().core.row(&id).unwrap();
    let directory = entry.record.snapshot.as_ref().unwrap().directory.clone();
    crate::testing::FakeDriver::mark_diff(std::path::Path::new(&directory));
}

#[test]
fn a_paused_diff_whose_encode_settled_resumes_only_over_an_image_of_its_chain() {
    let node = FakeNode::new();
    let (id, artifact) = owing(&node);
    mark_diff(&node, id);
    let a = chain(artifact, 0xa);
    let identity = a.identity();
    node.engine()
        .settle_memory_encode(artifact, move || Ok(a))
        .unwrap();
    // The settle installed the chain and removed its row: the checkpoint alone says it is a diff.
    assert_eq!(sandbox_chain(&node, id), Some(identity));
    assert!(row_state(&node, artifact).is_none());

    let asked = restores(&node);
    let error = node.engine().resume(id, mutation()).unwrap_err();
    assert!(is_unavailable(&error), "{error}");
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
    assert_eq!(
        restores(&node),
        asked,
        "the diff's own file is never mapped"
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
    // The refused resume wants an image of the chain.
    assert!(
        node.engine()
            .core
            .flat_builds
            .due(std::time::Instant::now())
            .iter()
            .any(|wanted| wanted.chain == identity)
    );
}

#[test]
fn a_paused_diff_that_names_no_chain_is_refused_retryably() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, pause()).unwrap();
    // No encode row and no chain: what a dropped row would leave.
    mark_diff(&node, id);
    let asked = restores(&node);
    let error = node.engine().resume(id, mutation()).unwrap_err();
    assert!(is_unavailable(&error), "{error}");
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
    assert_eq!(restores(&node), asked);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);
}

#[test]
fn a_paused_checkpoint_of_every_page_resumes_from_its_own_file() {
    let node = FakeNode::new();
    let id = node.create();
    node.engine().pause(id, pause()).unwrap();
    assert_eq!(
        node.engine().resume(id, mutation()).unwrap().state(),
        NodeState::Running
    );
}
