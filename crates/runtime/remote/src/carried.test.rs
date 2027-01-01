use agentrun_artifact_format::{
    AgentVersion, ArtifactKind, Blob, ChainRef, ChainedFile, Closure, CopyEntry, Manifest,
    SizedObject,
};
use agentrun_identity::{ArtifactId, ChainIdentity, CopyId};

use super::*;

const PAGES: &[u8] = b"the pages, which no root carries";
const BITMAP: &[u8] = b"which pages the generation owns";
const INDEX: &[u8] = b"where its frames lie";
const STATE: &[u8] = b"the devices' state";
const CHAIN: &[u8] = b"the chain document";

fn sized(bytes: &[u8]) -> SizedObject {
    SizedObject {
        name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
        size: bytes.len() as u64,
    }
}

/// A stored root that carries, under the bitmap's name, `bitmap`.
fn stored(bitmap: &[u8]) -> Vec<u8> {
    let artifact_id = ArtifactId::parse("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    let manifest = Manifest {
        artifact_id,
        kind: ArtifactKind::Snapshot,
        parent: None,
        blobs: vec![Blob {
            name: "memory/state".into(),
            digest: ObjectDigest::of_bytes(STATE),
            size: STATE.len() as u64,
            media_type: "application/octet-stream".into(),
        }],
    }
    .freeze()
    .unwrap();
    let objects = vec![sized(PAGES), sized(BITMAP), sized(INDEX)];
    let mut copies: Vec<CopyEntry> = [CHAIN, PAGES, BITMAP, INDEX, STATE]
        .iter()
        .map(|bytes| CopyEntry {
            name: sized(bytes).name,
            copy: CopyId::new_v7(),
        })
        .collect();
    copies.sort_by_key(|copy| copy.name);
    let root = PublicationRoot {
        artifact_id,
        manifest,
        template: "t0a1b2c3/python@3".into(),
        agent_version: AgentVersion { major: 1, minor: 2 },
        closure: Closure::Directory {
            manifest: "manifest.json".into(),
            memory_image: Some(ChainedFile {
                name: "memory.bin".into(),
                size: 1 << 29,
            }),
            rootfs: None,
        },
        memory_chain: Some(ChainRef {
            document: ChainIdentity::of_bytes(CHAIN),
            objects,
        }),
        rootfs_chain: None,
        rootfs_base: None,
        tools: None,
        toolkits: None,
        image_reads: None,
        bundle: vec![sized(CHAIN), sized(STATE), sized(BITMAP), sized(INDEX)],
        copies,
    };
    root.encode(&[CHAIN, STATE, bitmap, INDEX]).unwrap()
}

/// The files of the store in `dir`, without what is staged.
fn files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().unwrap().is_file())
        .map(|entry| {
            let bytes = std::fs::read(entry.path()).unwrap();
            (entry.file_name().into_string().unwrap(), bytes)
        })
        .collect();
    found.sort();
    found
}

fn named(objects: &[&[u8]]) -> Vec<(String, Vec<u8>)> {
    let mut named: Vec<_> = (objects.iter())
        .map(|bytes| (sized(bytes).name.to_string(), bytes.to_vec()))
        .collect();
    named.sort();
    named
}

#[test]
fn what_a_root_carries_of_its_memory_is_kept_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreDirs::new(vec![dir.path().to_path_buf()], 90);
    let root = stored(BITMAP);
    assert_eq!(keep(&store, &root), 2);
    // Neither the documents nor the closure's files, which the control process takes.
    assert_eq!(files(dir.path()), named(&[BITMAP, INDEX]));
    assert_eq!(keep(&store, &root), 0);
    assert_eq!(keep(&store, b"no root"), 0);
}

/// Peers and restores trust a file by its name.
#[test]
fn bytes_that_are_not_the_object_a_root_names_are_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreDirs::new(vec![dir.path().to_path_buf()], 90);
    let wrong = vec![b'x'; BITMAP.len()];
    assert_eq!(keep(&store, &stored(&wrong)), 1);
    assert_eq!(files(dir.path()), named(&[INDEX]));
}

/// A fill that was cut left a part of the object: the rest comes from the root.
#[test]
fn a_part_that_an_ended_writer_left_does_not_stand_in_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let store = StoreDirs::new(vec![dir.path().to_path_buf()], 90);
    let staging = dir.path().join(STAGING_DIR);
    std::fs::create_dir(&staging).unwrap();
    std::fs::write(staging.join(sized(BITMAP).name.to_string()), &BITMAP[..5]).unwrap();
    assert_eq!(keep(&store, &stored(BITMAP)), 2);
    assert_eq!(files(dir.path()), named(&[BITMAP, INDEX]));
}
