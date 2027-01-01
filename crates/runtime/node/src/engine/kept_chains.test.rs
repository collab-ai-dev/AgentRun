#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_artifact_format::{
    ChainObject, Generation, GenerationBitmap, GenerationData, PAGE_SIZE, Region, VmmIdentity,
};
use agentrun_identity::ArtifactId;

use super::*;

/// The text of a chain of one empty generation of `pages` pages, and the chain's identity.
fn chain(pages: u64) -> (ChainIdentity, Vec<u8>) {
    let object = |text: &[u8], size: u64| ChainObject {
        media_type: "application/octet-stream".to_owned(),
        name: ObjectName::Content(ObjectDigest::of_bytes(text)),
        size,
    };
    let bitmap = GenerationBitmap::encoded_len(pages);
    let frozen = MemoryChainDocument {
        minimum_reader_major: 2,
        subject: ArtifactId::new_v7(false, crate::testing::tenant()),
        regions: vec![Region {
            guest_base: 0,
            len: pages * PAGE_SIZE,
        }],
        vmm: VmmIdentity {
            backend: "firecracker".into(),
            snapshot_format: "v1".into(),
            cpu_template: "none".into(),
        },
        generations: vec![Generation {
            owned: object(b"owned", bitmap),
            zero: object(b"zero", bitmap),
            data: GenerationData::Empty,
            owned_pages: pages,
            zero_pages: pages,
        }],
        state: object(b"state", 5),
        max_generation_depth: 8,
        producer: "test".into(),
        prefetch: Vec::new(),
    }
    .freeze()
    .unwrap();
    (frozen.identity(), frozen.bytes().to_vec())
}

fn name_of(chain: ChainIdentity) -> String {
    ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes())).to_string()
}

#[test]
fn a_document_is_decoded_once_and_answered_only_while_a_directory_holds_it() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dirs = [first.path().to_path_buf(), second.path().to_path_buf()];
    let kept = KeptChains::default();
    let (id, text) = chain(16);
    assert!(kept.read(&dirs, id).is_none());

    let path = dirs[1].join(name_of(id));
    std::fs::write(&path, &text).unwrap();
    let read = kept.read(&dirs, id).unwrap();
    assert_eq!(read.manifest.as_bytes(), text);
    assert_eq!(read.document.total_pages(), 16);
    assert!(Arc::ptr_eq(&read, &kept.read(&dirs, id).unwrap()));

    // One that went is not held, and one that came back is.
    std::fs::remove_file(&path).unwrap();
    assert!(kept.read(&dirs, id).is_none());
    std::fs::write(dirs[0].join(name_of(id)), &text).unwrap();
    assert!(Arc::ptr_eq(&read, &kept.read(&dirs, id).unwrap()));
}

#[test]
fn a_file_of_another_chain_or_of_none_is_not_the_document() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = [dir.path().to_path_buf()];
    let kept = KeptChains::default();
    let ((id, _), (_, other)) = (chain(16), chain(32));
    let path = dirs[0].join(name_of(id));
    std::fs::write(&path, &other).unwrap();
    assert!(kept.read(&dirs, id).is_none());
    std::fs::write(&path, b"{}").unwrap();
    assert!(kept.read(&dirs, id).is_none());
}

#[test]
fn the_oldest_documents_go_first() {
    let dir = tempfile::tempdir().unwrap();
    let dirs = [dir.path().to_path_buf()];
    let kept = KeptChains::default();
    let chains: Vec<_> = (0..=MOST as u64).map(|n| chain(n + 1)).collect();
    for (id, text) in &chains {
        std::fs::write(dirs[0].join(name_of(*id)), text).unwrap();
        kept.read(&dirs, *id).unwrap();
    }
    let state = kept.0.lock();
    assert_eq!((state.chains.len(), state.order.len()), (MOST, MOST));
    assert!(!state.chains.contains_key(&chains[0].0));
    let bytes: usize = state.chains.values().map(|c| c.manifest.len()).sum();
    assert_eq!(state.bytes, bytes);
}
