//! A publication's job over the step runner itself, with a directory for an origin: a reader that
//! holds the root alone reads back what the guest held at its capture, whatever was lost or
//! restarted between two steps.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::{
    DiskChainDocument, GenerationBitmap, GenerationData, MemoryChainDocument, ObjectName,
    PAGE_SIZE, PublicationRoot,
};
use agentrun_identity::{ArtifactId, ObjectDigest, OperationId, SandboxId};
use agentrun_layer_codec::{ChainReader, ReadScratch, ZFile};

use super::{order, snapshot_of};
use crate::PublicationStatus;
use crate::entry::pause::tests::guest_writes;
use crate::entry::publish::JobPhase;
use crate::testing::{FakeNode, RealSteps};

/// Past the retry's wait and its jitter.
const LATER_MS: i64 = 10 * 60 * 1000;

/// What the guest held at a capture.
#[derive(Clone, Debug)]
struct Held {
    /// The first word of its memory's second page, which it writes anew before each capture.
    memory: u64,
    /// The blocks written on its disk.
    disk: BTreeMap<u64, u8>,
}

/// A node whose guest's memory is captured in layers and whose disk stands on a base, and whose
/// publications run for real.
fn node(dir: &std::path::Path) -> FakeNode {
    let node = FakeNode::layered();
    // Small: the disks of these tests are files that the steps read and store.
    super::stand_on_ext4(&node, dir, 4);
    real_steps(&node);
    node
}

/// A process that runs the steps begins, with what the one before left on disk.
fn real_steps(node: &FakeNode) -> Arc<RealSteps> {
    let steps = Arc::new(RealSteps::over(&node.settings, node.dir.path()));
    node.publisher.state.lock().real = Some(Arc::clone(&steps));
    steps
}

fn steps(node: &FakeNode) -> Arc<RealSteps> {
    node.publisher.state.lock().real.clone().unwrap()
}

/// A sandbox that wrote `held.disk` so far writes one block more and is captured.
fn capture(node: &FakeNode, sandbox: SandboxId, held: &mut Held) -> ArtifactId {
    let byte = held.disk.len() as u8 + 1;
    let block = 256 + u64::from(byte);
    guest_writes(node, sandbox, block * PAGE_SIZE, byte);
    held.disk.insert(block, byte);
    let artifact = snapshot_of(node, sandbox);
    held.memory = node.host.memory_written();
    artifact
}

fn begin(node: &FakeNode, artifact: ArtifactId) -> PublicationStatus {
    let engine = node.engine();
    engine
        .ensure_publication(order(artifact, OperationId::new_create()))
        .unwrap();
    engine.turn_publication(artifact).unwrap()
}

/// The job goes on until its root is stored.
fn finish(node: &FakeNode, artifact: ArtifactId) -> PublicationStatus {
    for _ in 0..8 {
        let status = node.engine().turn_publication(artifact).unwrap();
        if status.phase == JobPhase::Published {
            return status;
        }
        assert!(
            matches!(status.phase, JobPhase::Encoding | JobPhase::Sending),
            "{status:?}"
        );
        node.clock.advance(LATER_MS);
    }
    panic!("the publication of {artifact} does not end");
}

/// The page `page` of the memory that `document` describes, from the newest generation that owns
/// it; `objects` are its objects' bytes.
fn page_of(
    document: &MemoryChainDocument,
    objects: &BTreeMap<ObjectName, Vec<u8>>,
    page: u64,
) -> Vec<u8> {
    let pages = document.total_pages();
    let zeros = vec![0u8; PAGE_SIZE as usize];
    for generation in document.generations.iter().rev() {
        let owned = GenerationBitmap::decode(&objects[&generation.owned.name], pages).unwrap();
        if !owned.get(page) {
            continue;
        }
        let zero = GenerationBitmap::decode(&objects[&generation.zero.name], pages).unwrap();
        if zero.get(page) {
            return zeros;
        }
        let before = owned.iter_ones().take_while(|at| *at < page);
        let at = before.filter(|at| !zero.get(*at)).count() as u64 * PAGE_SIZE;
        let mut bytes = zeros;
        match &generation.data {
            GenerationData::Empty => panic!("page {page} has no data"),
            GenerationData::Raw { object } => {
                let from = at as usize;
                bytes.copy_from_slice(&objects[&object.name][from..from + PAGE_SIZE as usize]);
            }
            GenerationData::Zfile { object, index, .. } => {
                let stored = &objects[&object.name];
                let index = &objects[&index.name];
                let file = ZFile::from_frame_index(index, stored.len() as u64).unwrap();
                let mut scratch = ReadScratch::new();
                file.read_at(&stored[..], at, &mut bytes, &mut scratch)
                    .unwrap();
            }
        }
        return bytes;
    }
    zeros
}

/// Reads the publication of `artifact` back from its root alone, and answers the copies the root
/// names.
fn assert_reads_back(
    node: &FakeNode,
    artifact: ArtifactId,
    status: &PublicationStatus,
    held: &Held,
) -> usize {
    let steps = steps(node);
    let location = agentrun_origin::DurableLocation::parse(status.location.as_ref().unwrap());
    let stored = steps.fetch(&location.unwrap().root().key());
    let decoded = PublicationRoot::decode(&stored).unwrap();
    let root = decoded.root();
    assert_eq!(root.artifact_id, artifact);
    let objects: BTreeMap<ObjectName, Vec<u8>> = (root.copies.iter())
        .map(|copy| {
            let key = agentrun_origin::PhysicalCopy::from(*copy).key();
            (copy.name, steps.fetch(&key))
        })
        .collect();
    for (name, bytes) in &objects {
        if let Some(digest) = name.content() {
            assert_eq!(ObjectDigest::of_bytes(bytes), digest, "{name}");
        }
    }
    let document = |chain: &agentrun_identity::ChainIdentity| {
        &objects[&ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes()))]
    };

    let memory = document(&root.memory_chain.as_ref().unwrap().document);
    let memory = MemoryChainDocument::decode(memory).unwrap();
    let page = page_of(&memory, &objects, 1);
    assert_eq!(page[..8], held.memory.to_le_bytes(), "{artifact}'s memory");
    let first = page_of(&memory, &objects, 0);
    let written = first.iter().take_while(|byte| **byte != 0).count();
    assert_eq!(&first[..written], b"memory", "{artifact}'s first page");
    for page in [2, memory.total_pages() - 1] {
        let bytes = page_of(&memory, &objects, page);
        assert!(bytes.iter().all(|byte| *byte == 0), "page {page}");
    }

    let disk = document(&root.rootfs_chain.as_ref().unwrap().document);
    let disk = DiskChainDocument::decode(disk).unwrap();
    let layers = disk.lowers.iter().map(|layer| objects[&layer.name].clone());
    let reader = ChainReader::open(&disk, layers.collect()).unwrap();
    let mut scratch = ReadScratch::new();
    for block in 256..272 {
        let mut bytes = vec![0u8; PAGE_SIZE as usize];
        reader
            .read(block * PAGE_SIZE, &mut bytes, &mut scratch)
            .unwrap();
        let expected = held.disk.get(&block).copied().unwrap_or(0);
        assert!(
            bytes.iter().all(|byte| *byte == expected),
            "block {block} of {artifact} is not {expected}"
        );
    }
    root.copies.len()
}

#[test]
fn what_a_job_publishes_reads_back_as_the_guest_held_it() {
    let dir = tempfile::tempdir().unwrap();
    let node = node(dir.path());
    let sandbox = node.create();
    let mut held = Held {
        memory: 0,
        disk: BTreeMap::new(),
    };
    // The first capture holds the whole memory as one file of its driver's: what comes after it is
    // in layers.
    capture(&node, sandbox, &mut held);
    let mut taken = Vec::new();
    for _ in 0..3 {
        let artifact = capture(&node, sandbox, &mut held);
        taken.push((artifact, held.clone()));
    }
    // Published in another order than taken, each from what its own capture saw.
    for (artifact, held) in taken.iter().rev() {
        let status = begin(&node, *artifact);
        assert_eq!(status.phase, JobPhase::Published, "{status:?}");
        assert_reads_back(&node, *artifact, &status, held);
    }
}

/// What goes wrong between two steps of a job.
#[derive(Clone, Copy, Debug)]
enum Between {
    /// Nothing but the lost answer.
    Nothing,
    /// The process that runs the steps is another.
    StepsRestart,
    /// The node's process is another.
    NodeRestarts,
}

#[test]
fn a_lost_answer_and_a_restart_leave_one_whole_publication() {
    // The answer of the encode is lost, that of the send, or both. Every step waits for the disk,
    // so not each loss meets each restart.
    for (between, first, second) in [
        (Between::Nothing, true, true),
        (Between::StepsRestart, true, false),
        (Between::StepsRestart, false, true),
        (Between::NodeRestarts, true, false),
        (Between::NodeRestarts, false, true),
    ] {
        let case = format!("{between:?}, encode {first}, send {second}");
        let dir = tempfile::tempdir().unwrap();
        let mut node = node(dir.path());
        let sandbox = node.create();
        let mut held = Held {
            memory: 0,
            disk: BTreeMap::new(),
        };
        capture(&node, sandbox, &mut held);
        let artifact = capture(&node, sandbox, &mut held);
        let lose = |node: &mut FakeNode, status: &PublicationStatus, phase: JobPhase| {
            assert_eq!(status.phase, phase, "{case}: {status:?}");
            match between {
                Between::Nothing => {}
                Between::StepsRestart => {
                    real_steps(node);
                }
                Between::NodeRestarts => node.restart(),
            }
            node.clock.advance(LATER_MS);
        };
        if first {
            steps(&node).lose_answer_of(1);
            let status = begin(&node, artifact);
            lose(&mut node, &status, JobPhase::Encoding);
            if second {
                // The encode is asked for again and answered; the send's answer is lost.
                steps(&node).lose_answer_of(2);
                let status = node.engine().turn_publication(artifact).unwrap();
                lose(&mut node, &status, JobPhase::Sending);
            }
        } else {
            steps(&node).lose_answer_of(2);
            let status = begin(&node, artifact);
            lose(&mut node, &status, JobPhase::Sending);
        }
        let status = finish(&node, artifact);
        let copies = assert_reads_back(&node, artifact, &status, &held);
        // No object went up twice, and the lost answers cost the origin nothing.
        assert_eq!(steps(&node).stored("objects/"), copies, "{case}");
        assert_eq!(steps(&node).stored("roots/"), 1, "{case}");
        assert_eq!(steps(&node).lost.load(Ordering::Relaxed), 0, "{case}");
    }
}
