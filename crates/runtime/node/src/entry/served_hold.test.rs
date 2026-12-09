use std::path::Path;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::{
    BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, ObjectName, RootRole,
};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_node_channel::records::backing::Grant;
use agentrun_publication::store::PublicationStore;

use super::*;
use crate::subsystems::{ServedChain, ServedDisk};
use crate::testing::{FakeNode, tenant};

/// The bytes of the one layer of the served disk's chain.
const LAYER: u64 = 1 << 16;

/// A memory chain of 16 zero pages but one, encoded into a store standing for the origin: its
/// document's text, and the store.
fn origin_memory(origin: &Path, artifact: ArtifactId) -> (String, PublicationStore) {
    let image = origin.join("memory");
    let file = std::fs::File::create(&image).unwrap();
    file.set_len(16 * 4096).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&file, &[0x5A; 4096], 3 * 4096).unwrap();
    let state = origin.join("state");
    std::fs::write(&state, b"vm state").unwrap();
    let store = PublicationStore::open(&origin.join("published")).unwrap();
    let encoded = agentrun_publication::memory::encode_seed(
        &store,
        &agentrun_publication::memory::SeedInput {
            image: &image,
            state: &state,
            regions: &[agentrun_artifact_format::Region {
                guest_base: 0,
                len: 16 * 4096,
            }],
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: "simulated".to_owned(),
                snapshot_format: "sim-v1".to_owned(),
                cpu_template: "T0".to_owned(),
            },
            compression: Default::default(),
            subject: artifact,
            producer: "test",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    (
        String::from_utf8(encoded.document.bytes().to_vec()).unwrap(),
        store,
    )
}

/// A disk chain of one layer whose object `layer` holds: its document's text.
fn disk_document(layer: &Path) -> String {
    std::fs::write(layer, vec![0x11; LAYER as usize]).unwrap();
    let name = ObjectName::Content(ObjectDigest::of_bytes(&[0x11; LAYER as usize]));
    let document = DiskChainDocument {
        minimum_reader_major: 2,
        subject: ObjectDigest::of_bytes(b"image"),
        logical_block_size: 4096,
        virtual_size: 1 << 30,
        filesystem: FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        },
        root: RootRole::Disk,
        bootstrap: vec![BootstrapExtent {
            object: name,
            extent: Extent {
                offset: 0,
                length: 4096,
            },
            bytes: None,
        }],
        lowers: vec![DiskLayer {
            media_type: "application/vnd.oci.image.layer.v1.tar".into(),
            name,
            encoded_size: LAYER,
            payload: Extent {
                offset: 512,
                length: LAYER - 1024,
            },
            layer_size: 1 << 30,
            index: Extent {
                offset: 4096,
                length: 16,
            },
            index_entries: 1,
        }],
        writable_upper_alignment: 4096,
        max_layer_depth: 64,
        producer: "test".into(),
        prefetch: Vec::new(),
    }
    .freeze()
    .unwrap();
    String::from_utf8(document.bytes().to_vec()).unwrap()
}

/// A closure that serves memory and drive 1 from an origin the fake remote reads, the memory's
/// data object granted a copy of its own: the closure, and the node's publication store.
fn served(node: &FakeNode, origin: &Path) -> (ServedClosure, PublicationStore) {
    let artifact = ArtifactId::new_v7(false, tenant());
    let (memory, origin_store) = origin_memory(origin, artifact);
    let disk = disk_document(&origin.join("layer"));
    let copy = agentrun_identity::CopyId::new_v7();
    let memory_document = MemoryChainDocument::decode(memory.as_bytes()).unwrap();
    let objects = agentrun_publication::memory::document_objects(memory_document.document());
    let granted = objects[0].name;
    let grants = vec![Grant {
        blob: granted.to_string(),
        copy,
    }];
    // The origin holds each object under the key a fetch names it by.
    for object in objects {
        let key = crate::entry::remote::granted_key(&grants, object.name);
        node.remote
            .objects
            .lock()
            .insert(key, origin_store.object_path(&object.name));
    }
    let disk_frozen = DiskChainDocument::decode(disk.as_bytes()).unwrap();
    let layer = disk_frozen.document().lowers[0].name;
    node.remote
        .objects
        .lock()
        .insert(layer.to_string(), origin.join("layer"));
    let closure = ServedClosure {
        source: ObjectDigest::of_bytes(b"manifest").to_string(),
        artifact: None,
        grants,
        memory: Some(ServedChain {
            document: ObjectDigest::from_bytes(*memory_document.identity().as_bytes()),
            manifest: memory,
        }),
        disks: vec![ServedDisk {
            drive: 1,
            chain: ServedChain {
                document: ObjectDigest::from_bytes(*disk_frozen.identity().as_bytes()),
                manifest: disk,
            },
        }],
        images: Vec::new(),
        image_reads: None,
    };
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    (closure, store)
}

#[test]
fn a_served_closure_s_chains_are_fetched_whole_by_their_grants_and_held_after() {
    let node = FakeNode::new();
    let origin = tempfile::tempdir().unwrap();
    let (closure, store) = served(&node, origin.path());
    let core = &node.engine().core;
    let held = hold_served(core, &closure, tenant(), u64::MAX).unwrap();
    let chain = held.memory.unwrap();
    assert_eq!(
        *chain.as_bytes(),
        *closure.memory.as_ref().unwrap().document.as_bytes()
    );
    assert!(agentrun_publication::memory::holds_whole(&store, chain, 0).unwrap());
    // The disk's document is in the store, and the layer it names beside it.
    let document = held.disk(1).unwrap();
    let decoded = DiskChainDocument::decode(&std::fs::read(document).unwrap()).unwrap();
    let layer = &decoded.document().lowers[0];
    assert!(store.holds(&layer.name, layer.encoded_size));
    assert!(held.disk(2).is_none());
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    // Held, it fetches nothing again, and leaves no fetch directory behind.
    hold_served(core, &closure, tenant(), u64::MAX).unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    let fetching = store.root().join(FETCHING);
    assert!(
        std::fs::read_dir(&fetching).map_or(true, |mut dir| dir.next().is_none()),
        "{fetching:?}"
    );
}

#[test]
fn a_closure_whose_objects_cannot_be_fetched_or_whose_record_lies_is_not_held() {
    let node = FakeNode::new();
    let origin = tempfile::tempdir().unwrap();
    let (closure, _) = served(&node, origin.path());
    let core = &node.engine().core;
    // The record names one document and holds another.
    let mut lying = closure.clone();
    if let Some(memory) = lying.memory.as_mut() {
        memory.document = ObjectDigest::of_bytes(b"another chain");
    }
    let error = hold_served(core, &lying, tenant(), u64::MAX).unwrap_err();
    assert!(
        matches!(error, EngineError::ArtifactUnavailable { .. }),
        "{error:?}"
    );
    // The origin lost the disk's layer.
    node.remote.objects.lock().retain(|key, _| {
        !closure.disks[0]
            .chain
            .manifest
            .contains(key.strip_prefix("sha256:").unwrap_or(key.as_str()))
    });
    let error = hold_served(core, &closure, tenant(), u64::MAX).unwrap_err();
    assert!(matches!(error, EngineError::Subsystem { .. }), "{error:?}");
}
