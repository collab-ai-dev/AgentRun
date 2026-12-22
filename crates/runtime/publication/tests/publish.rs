//! A publication end to end: `encode` and `send` through the remote process's publisher into a
//! directory origin, the ready transition, then a reader that holds only the durable location
//! reads the root, the chains and the blobs back from the origin and reassembles the disk and
//! the memory through the layer codec.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/testkit.test.rs"]
mod testkit;

use std::collections::BTreeMap;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::{
    DiskChainDocument, Manifest, MemoryChainDocument, ObjectName, PublicationRoot,
};
use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_origin::{DirectoryOrigin, DurableLocation, Origin, PhysicalCopy, ReadBounds};
use agentrun_publication::ready::{Readiness, ReadyAnswer, ReadyRequest, commit_ready};
use agentrun_publication::runner::Publisher;
use agentrun_publication::target::OriginTarget;
use agentrun_publication::{
    Compression, CutDisk, DiskBase, DiskPlan, LocalDisk, PublicationOutcome, PublicationStep,
    SendOrder, SentCopy, StepRecord,
};
use parking_lot::Mutex;
use testkit::{Checkpoint, Registry, read_disk, read_memory};

struct Bed {
    root: tempfile::TempDir,
    origin: Origin,
    registry: Arc<Registry>,
    publisher: Publisher<OriginTarget, Arc<Registry>>,
}

fn bed() -> Bed {
    let root = tempfile::tempdir().unwrap();
    let origin =
        Origin::Directory(DirectoryOrigin::new("o1", &root.path().join("origin")).unwrap());
    let registry = Arc::new(Registry::default());
    let publisher = Publisher::new(
        agentrun_publication::store::PublicationStore::open(&root.path().join("published"))
            .unwrap(),
        agentrun_publication::journal::StepJournal::open(&root.path().join("state")).unwrap(),
        Arc::new(OriginTarget::new(origin.clone())),
        Arc::clone(&registry),
        "agentrun-test 1",
    );
    Bed {
        root,
        origin,
        registry,
        publisher,
    }
}

/// The control store's ready transition, in memory: it checks the list, inserts `present` rows
/// for the new copies and moves the artifact to `ready`.
#[derive(Default)]
struct ControlStore {
    ready: Mutex<BTreeMap<ArtifactId, (String, Vec<SentCopy>)>>,
}

impl Readiness for ControlStore {
    async fn index(&self, _artifact: ArtifactId, _batch: &[SentCopy]) -> Result<(), BoxError> {
        Ok(())
    }

    async fn ready(&self, request: &ReadyRequest, _indexed: bool) -> Result<ReadyAnswer, BoxError> {
        self.ready.lock().insert(
            request.artifact_id,
            (request.location.to_string(), request.copies.clone()),
        );
        Ok(ReadyAnswer::Ready)
    }
}

async fn fetch(origin: &Origin, key: &str) -> Vec<u8> {
    let meta = origin.head(key).await.unwrap().expect(key);
    let bounds = ReadBounds {
        timeout: Duration::from_secs(5),
        deadline: None,
    };
    let mut stream = origin.read_range(key, 0, meta.size, bounds).await.unwrap();
    stream.collect().await.unwrap().to_vec()
}

/// Publishes `step` (an encode) and its send under fences 1 and 2; answers both records.
async fn publish(bed: &Bed, step: PublicationStep) -> (StepRecord, StepRecord) {
    let PublicationStep::Encode(order) = &step else {
        panic!("not an encode");
    };
    let artifact = order.artifact_id;
    let encoded = bed.publisher.publish(1, step).await.unwrap();
    let PublicationOutcome::Encoded { content } = &encoded.outcome else {
        panic!("{encoded:?}");
    };
    bed.publisher.acknowledge(artifact, 1).unwrap();
    let send = PublicationStep::Send(SendOrder {
        artifact_id: artifact,
        manifest_digest: content.manifest_digest,
        uploads: BTreeMap::new(),
        peers_only: false,
        granted: Vec::new(),
    });
    let sent = bed.publisher.publish(2, send).await.unwrap();
    (encoded, sent)
}

/// Everything a restore holding only `location` reads, checked against `checkpoint`.
async fn read_back(origin: &Origin, location: &str, checkpoint: &Checkpoint) {
    let location = DurableLocation::parse(location).unwrap();
    assert_eq!(location.origin(), "o1");
    let stored = fetch(origin, &location.root().key()).await;
    let decoded = PublicationRoot::decode(&stored).unwrap();
    let root = decoded.root().clone();
    assert_eq!(root.artifact_id, checkpoint.artifact);
    let carried: BTreeMap<ObjectName, Vec<u8>> = decoded
        .carried()
        .map(|(object, bytes)| (object.name, bytes.to_vec()))
        .collect();

    // Every object resolves from the root alone: objects/<name>.<copy>.
    let mut objects: BTreeMap<ObjectName, Vec<u8>> = BTreeMap::new();
    for entry in &root.copies {
        let bytes = fetch(origin, &PhysicalCopy::from(*entry).key()).await;
        if let Some(carried) = carried.get(&entry.name) {
            assert_eq!(carried, &bytes, "the bundle carries {}", entry.name);
        }
        if let Some(digest) = entry.name.content() {
            assert_eq!(
                ObjectDigest::of_bytes(&bytes),
                digest,
                "{} by content",
                entry.name
            );
        }
        objects.insert(entry.name, bytes);
    }
    let get = |name: &ObjectName| objects.get(name).cloned().expect("a copy of every object");

    let memory = root.memory_chain.as_ref().unwrap();
    let document = MemoryChainDocument::decode(&get(&ObjectName::Content(
        ObjectDigest::from_bytes(*memory.document.as_bytes()),
    )))
    .unwrap();
    assert_eq!(document.identity(), memory.document);
    assert_eq!(document.subject, checkpoint.artifact);
    assert_eq!(read_memory(&document, &get), checkpoint.memory_bytes());

    let disk = root.rootfs_chain.as_ref().unwrap();
    let document = DiskChainDocument::decode(&get(&ObjectName::Content(ObjectDigest::from_bytes(
        *disk.document.as_bytes(),
    ))))
    .unwrap();
    assert_eq!(read_disk(&document, &get), checkpoint.disk_bytes());

    // The manifest's blobs: each the laid-out file, the checkpoint manifest canonical.
    let manifest: &Manifest = root.manifest.document();
    for blob in &manifest.blobs {
        let bytes = get(&ObjectName::Content(blob.digest));
        if blob.name == "manifest.json" {
            let text = String::from_utf8(bytes).unwrap();
            assert!(
                text.contains("$ARTIFACT/drive-0.img") && !text.contains("node_local"),
                "{text}"
            );
        } else {
            assert_eq!(
                bytes,
                fs::read(checkpoint.dir.join(&blob.name)).unwrap(),
                "{}",
                blob.name
            );
        }
    }
}

#[tokio::test]
async fn a_checkpoint_publishes_and_reads_back_from_its_root_alone() {
    for compression in [Compression::Lz4, Compression::None] {
        let bed = bed();
        let checkpoint = Checkpoint::new(&bed.root.path().join("node"));
        let step = PublicationStep::Encode(Box::new(checkpoint.encode_order(compression)));
        let (encoded, sent) = publish(&bed, step).await;
        let PublicationOutcome::Encoded { content } = &encoded.outcome else {
            panic!("{encoded:?}");
        };
        let PublicationOutcome::Sent {
            location,
            objects,
            sent_bytes,
            present_bytes,
        } = &sent.outcome
        else {
            panic!("{sent:?}");
        };
        assert_eq!(*present_bytes, 0);
        assert!(*sent_bytes > 0);
        assert_eq!(objects.len() as u64, content.objects);

        // The ready transition takes the manifest, its digest and every copy.
        let control = ControlStore::default();
        let request =
            ReadyRequest::new(checkpoint.artifact, content, location, objects.clone()).unwrap();
        let answer = commit_ready(&control, &request, 3, Duration::from_millis(1))
            .await
            .unwrap();
        assert_eq!(answer, ReadyAnswer::Ready);
        assert!(control.ready.lock().contains_key(&checkpoint.artifact));
        bed.publisher.acknowledge(checkpoint.artifact, 2).unwrap();
        bed.publisher.release(checkpoint.artifact).unwrap();

        // The node reclaims the checkpoint; the origin is all a reader needs.
        fs::remove_dir_all(bed.root.path().join("published")).unwrap();
        read_back(&bed.origin, location, &checkpoint).await;
    }
}

#[tokio::test]
async fn a_second_publication_reuses_the_present_copies_of_the_first() {
    let bed = bed();
    let first = Checkpoint::new(&bed.root.path().join("first"));
    let step = PublicationStep::Encode(Box::new(first.encode_order(Compression::Lz4)));
    let (_, sent) = publish(&bed, step).await;
    let PublicationOutcome::Sent { objects, .. } = &sent.outcome else {
        panic!("{sent:?}");
    };
    // The cell learns the first publication's copies at its ready transition.
    for copy in objects {
        bed.registry.insert(copy.name, copy.copy);
    }
    let first_copies: BTreeMap<ObjectName, SentCopy> =
        objects.iter().map(|c| (c.name, *c)).collect();

    // Another checkpoint of the same bytes: every object named by its content is reused; the
    // deltas' layers have assigned names of their own and go up as new copies.
    let second = Checkpoint::new(&bed.root.path().join("second"));
    let step = PublicationStep::Encode(Box::new(second.encode_order(Compression::Lz4)));
    let (_, sent) = publish(&bed, step).await;
    let PublicationOutcome::Sent {
        objects,
        present_bytes,
        location,
        ..
    } = &sent.outcome
    else {
        panic!("{sent:?}");
    };
    for copy in objects {
        match first_copies.get(&copy.name) {
            Some(first) => {
                assert!(!copy.new, "{} is present", copy.name);
                assert_eq!(copy.copy, first.copy);
            }
            None => assert!(copy.new, "{} is new", copy.name),
        }
    }
    let reused: u64 = objects.iter().filter(|c| !c.new).map(|c| c.size).sum();
    assert!(reused > 0 && *present_bytes >= reused);
    read_back(&bed.origin, location, &second).await;
}

#[tokio::test]
async fn a_cut_over_a_registered_chain_references_its_layers() {
    let bed = bed();
    let checkpoint = Checkpoint::new(&bed.root.path().join("node"));
    // The template's registered chain: its layer is not this publication's to store.
    let stop = agentrun_publication::Stop::new();
    let template = agentrun_publication::disk::DiskEncoder {
        store: bed.publisher.store(),
        compression: Compression::Lz4,
        tenant: checkpoint.artifact.tenant(),
        producer: "agentrun-test 1",
        stop: &stop,
    }
    .flat(&checkpoint.base, None)
    .unwrap();
    let registered = template.document.lowers[0].name;
    let referenced = bed.root.path().join("template-chain.json");
    fs::write(&referenced, template.document.bytes()).unwrap();
    let mut order = checkpoint.encode_order(Compression::Lz4);
    order.disk = Some(DiskPlan::Cut(CutDisk {
        file: "drive-0.img".to_owned(),
        checkpoints: checkpoint.deltas.clone(),
        referenced,
        compression: Compression::Lz4,
    }));
    let (_, sent) = publish(&bed, PublicationStep::Encode(Box::new(order))).await;
    let PublicationOutcome::Sent {
        location, objects, ..
    } = &sent.outcome
    else {
        panic!("{sent:?}");
    };
    assert!(objects.iter().all(|c| c.name != registered));

    let location = DurableLocation::parse(location).unwrap();
    let stored = fetch(&bed.origin, &location.root().key()).await;
    let root = PublicationRoot::decode(&stored).unwrap().into_root();
    let chain = root.rootfs_chain.as_ref().unwrap();
    assert_eq!(chain.objects.len(), 2);
    assert!(root.copy_of(&registered).is_none());
    let mut objects: BTreeMap<ObjectName, Vec<u8>> = BTreeMap::new();
    for entry in &root.copies {
        objects.insert(
            entry.name,
            fetch(&bed.origin, &PhysicalCopy::from(*entry).key()).await,
        );
    }
    // The registered layer comes from the template's own store.
    objects.insert(
        registered,
        fs::read(bed.publisher.store().object_path(&registered)).unwrap(),
    );
    let get = |name: &ObjectName| objects.get(name).cloned().unwrap();
    let document = DiskChainDocument::decode(&get(&ObjectName::Content(ObjectDigest::from_bytes(
        *chain.document.as_bytes(),
    ))))
    .unwrap();
    assert_eq!(document.lowers.len(), 3);
    assert_eq!(
        document.subject.as_bytes(),
        template.document.identity().as_bytes()
    );
    assert_eq!(read_disk(&document, &get), checkpoint.disk_bytes());
}

#[tokio::test]
async fn a_checkpoint_over_a_chain_only_the_node_holds_is_whole_at_the_origin() {
    let bed = bed();
    let checkpoint = Checkpoint::new(&bed.root.path().join("node"));
    // The chain a served disk stood on: a peer's export, which no origin was ever sent.
    let stop = agentrun_publication::Stop::new();
    let served = agentrun_publication::disk::DiskEncoder {
        store: bed.publisher.store(),
        compression: Compression::Lz4,
        tenant: checkpoint.artifact.tenant(),
        producer: "agentrun-test 1",
        stop: &stop,
    }
    .flat(&checkpoint.base, None)
    .unwrap();
    let document = bed.root.path().join("served-chain.json");
    fs::write(&document, served.document.bytes()).unwrap();
    let mut order = checkpoint.encode_order(Compression::Lz4);
    order.disk = Some(DiskPlan::Local(LocalDisk {
        file: "drive-0.img".to_owned(),
        base: DiskBase::Chain(document),
        deltas: checkpoint.deltas.clone(),
        compression: Compression::Lz4,
        content_names: true,
        recorded: None,
    }));
    let (_, sent) = publish(&bed, PublicationStep::Encode(Box::new(order))).await;
    let PublicationOutcome::Sent {
        location, objects, ..
    } = &sent.outcome
    else {
        panic!("{sent:?}");
    };
    let below = served.document.lowers[0].name;
    assert!(objects.iter().any(|copy| copy.name == below && copy.new));
    read_back(&bed.origin, location, &checkpoint).await;
}
