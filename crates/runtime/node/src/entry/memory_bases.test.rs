use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{GenerationData, MemoryChainDocument, ObjectName};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_publication::{EncodedContent, PublicationOutcome};

use super::*;
use crate::testing::FakeNode;

const PAGE: u64 = 4096;
const PAGES: u64 = 64;

/// A guest's memory of [`PAGES`] pages at `name` beside the node's checkpoints: `written` of
/// them hold data.
fn image(node: &FakeNode, name: &str, written: &[u64]) -> PathBuf {
    let path = node.settings.data_dir.join(name);
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(PAGES * PAGE).unwrap();
    for page in written {
        file.write_all_at(&[7; PAGE as usize], page * PAGE).unwrap();
    }
    path
}

fn store(node: &FakeNode) -> PublicationStore {
    crate::entry::maintenance::publication_store(&node.settings).unwrap()
}

/// What the node answers for the base `image`, asked for a checkpoint of its own with a VMM state
/// of its own.
fn asked(node: &FakeNode, image: &Path) -> ChainIdentity {
    let subject = ArtifactId::new_v7(false, crate::testing::tenant());
    with_input(node, image, subject, |store, input| {
        chain_of(&node.engine().core, store, input).unwrap()
    })
}

fn with_input<T>(
    node: &FakeNode,
    image: &Path,
    subject: ArtifactId,
    then: impl FnOnce(&PublicationStore, &SeedInput<'_>) -> T,
) -> T {
    let state = node.settings.data_dir.join(format!("{subject}.state"));
    std::fs::write(&state, subject.to_string()).unwrap();
    let regions = [Region {
        guest_base: 0,
        len: PAGES * PAGE,
    }];
    let input = SeedInput {
        image,
        state: &state,
        regions: &regions,
        vmm: VmmIdentity {
            backend: "fake".to_owned(),
            snapshot_format: "fake-v1".to_owned(),
            cpu_template: "T2S".to_owned(),
        },
        compression: Compression::None,
        subject,
        producer: "agentrun-test 1",
    };
    then(&store(node), &input)
}

/// The document of `chain`, which the node's publication store holds.
pub(crate) fn document_of(node: &FakeNode, chain: ChainIdentity) -> MemoryChainDocument {
    let name = ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes()));
    let text = std::fs::read(store(node).object_path(&name)).unwrap();
    MemoryChainDocument::decode(&text).unwrap().into_parts().0
}

/// The object that holds the pages of `chain`'s newest generation.
pub(crate) fn data_of(node: &FakeNode, chain: ChainIdentity) -> String {
    let document = document_of(node, chain);
    match &document.generations.last().unwrap().data {
        GenerationData::Raw { object } => object.name.to_string(),
        other => panic!("{other:?}"),
    }
}

/// A base that the node keeps the chain of, and that no job and no checkpoint names: the object
/// of its pages.
pub(crate) fn based(node: &FakeNode) -> String {
    let chain = asked(node, &image(node, "based.memory", &[1, 2]));
    data_of(node, chain)
}

#[test]
fn a_base_is_encoded_once_for_the_checkpoints_over_it() {
    let node = FakeNode::new();
    let base = image(&node, "memory", &[1, 9]);
    let chain = asked(&node, &base);
    assert!(holds_whole(&store(&node), chain).unwrap());
    // The first checkpoint's chain, whose document names that checkpoint and its state.
    assert_eq!(asked(&node, &base), chain);
    let link = node.settings.data_dir.join("linked");
    std::fs::hard_link(&base, &link).unwrap();
    assert_eq!(asked(&node, &link), chain);

    // Another image has a chain of its own, also one that takes the first one's name.
    std::fs::remove_file(&base).unwrap();
    let other = asked(&node, &image(&node, "memory", &[1, 10]));
    assert_ne!(other, chain);
    assert_eq!(asked(&node, &link), chain);
}

#[test]
fn a_chain_whose_objects_are_gone_is_made_again() {
    let node = FakeNode::new();
    let base = image(&node, "memory", &[3]);
    let chain = asked(&node, &base);
    let object = store(&node)
        .root()
        .join("objects")
        .join(data_of(&node, chain));
    std::fs::remove_file(&object).unwrap();
    let again = asked(&node, &base);
    assert!(object.is_file());
    assert!(holds_whole(&store(&node), again).unwrap());
}

#[test]
fn a_chain_nobody_asks_for_is_let_go() {
    let bases = MemoryBases::default();
    let base = Base {
        device: 1,
        inode: 2,
        size: 3,
        written: (4, 5),
        regions: Vec::new(),
        vmm: VmmIdentity {
            backend: "fake".to_owned(),
            snapshot_format: "fake-v1".to_owned(),
            cpu_template: "T2S".to_owned(),
        },
        compression: Compression::Lz4,
    };
    let slot = bases.slot(base.clone());
    // One that is still encoded has no chain to hold.
    let flight = slot.flight.lock();
    let now = Instant::now();
    assert!(bases.chains_at(now).is_empty());
    let chain = ChainIdentity::of_bytes(b"chain");
    *slot.chain.lock() = Some(chain);
    assert_eq!(bases.chains_at(now), [chain]);
    drop(flight);
    let later = now + KEPT - Duration::from_secs(1);
    assert_eq!(bases.chains_at(later), [chain]);
    assert!(bases.chains_at(now + 2 * KEPT).is_empty());
    assert!(bases.slot(base).chain.lock().is_none());
}

/// A template's checkpoint that the node published has a chain over its image. The checkpoints of
/// the guests that started from it lie over that chain, which other nodes hold decoded.
#[test]
fn the_chain_of_the_checkpoint_whose_image_it_is_comes_before_an_encode() {
    let node = FakeNode::new();
    node.host.inject(crate::testing::FakeFault::WholeMemory);
    let engine = node.engine();
    let artifact = crate::entry::publish::tests::snapshot(&node);
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let own = image(&node, "own", &[5]);
    let laid = Path::new(&record.directory).join(crate::testing::MEMORY_FILE);
    std::fs::remove_file(&laid).unwrap();
    std::fs::hard_link(&own, &laid).unwrap();
    let published = with_input(&node, &own, artifact, |store, input| {
        encode_seed(store, input, &agentrun_publication::Stop::new())
            .unwrap()
            .identity()
    });
    node.publisher.state.lock().outcomes = vec![PublicationOutcome::Encoded {
        content: EncodedContent {
            manifest_digest: agentrun_identity::ContentDigest::of_bytes(b"m"),
            manifest: "{}".to_owned(),
            memory_chain: Some(published),
            rootfs_chain: None,
            objects: 1,
            bytes: 1,
        },
    }];
    let operation = agentrun_identity::OperationId::new_create();
    let order = crate::entry::publish::tests::order(artifact, operation);
    engine.ensure_publication(order).unwrap();
    engine.turn_publication(artifact).unwrap();
    assert_eq!(asked(&node, &own), published);
    // A copy of the same bytes is no file of that checkpoint: its seed names the same objects.
    let copy = asked(&node, &image(&node, "copy", &[5]));
    assert_ne!(copy, published);
    assert_eq!(data_of(&node, copy), data_of(&node, published));
}

/// Every guest of one size may start over one empty base, whose entry in the image catalog names
/// the chain it was first made for. Another guest's memory over that base is no page of it.
#[test]
fn an_image_of_a_chain_s_oldest_generation_is_not_taken_for_the_chain() {
    let node = FakeNode::new();
    let engine = node.engine();
    let of_a_guest = asked(&node, &image(&node, "guest", &[2, 4]));
    let document = document_of(&node, of_a_guest);
    assert_eq!(document.generations.len(), 2);
    assert!(engine.core.chain_document(of_a_guest).is_some());
    let names = GenerationNames::of_chain(&document);
    let flat = engine.flat_memory();
    flat.reconcile();
    flat.install_empty(of_a_guest, names[0].clone(), PAGES * PAGE)
        .unwrap();
    let empty = flat.offer(&names[..1]).unwrap().image;
    let chain = asked(&node, &empty);
    assert_ne!(chain, of_a_guest);
    assert_eq!(
        document_of(&node, chain).generations,
        document.generations[..1]
    );
}

#[test]
fn an_image_decoded_here_has_the_chain_it_was_decoded_from() {
    let node = FakeNode::new();
    let engine = node.engine();
    let guest = image(&node, "guest", &[2, 4]);
    let chain = asked(&node, &guest);
    let document = document_of(&node, chain);
    let flat = engine.flat_memory();
    flat.reconcile();
    let (id, staged) = flat.stage().unwrap();
    let decoded = staged.join(crate::flat::IMAGE_FILE);
    std::fs::copy(&guest, &decoded).unwrap();
    // A decode seals the image it made.
    let sealed = std::os::unix::fs::PermissionsExt::from_mode(0o444);
    std::fs::set_permissions(&decoded, sealed).unwrap();
    crate::flat::FlatEntry::describe(
        &staged,
        id,
        chain,
        GenerationNames::of_chain(&document),
        crate::flat::IMAGE_FILE,
        Vec::new(),
    )
    .unwrap()
    .write(&staged)
    .unwrap();
    flat.install(&staged).unwrap();
    let offered = flat.offer(&GenerationNames::of_chain(&document)).unwrap();
    assert_eq!(asked(&node, &offered.image), chain);
}
