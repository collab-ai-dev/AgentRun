#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_artifact_format::{
    AgentVersion, ArtifactKind, Blob, ChainRef, ChainedFile, Closure, CopyEntry, Manifest,
    ObjectName, PublicationRoot, SizedObject,
};
use agentrun_error::{BoxError, ErrorExt};
use agentrun_identity::{ArtifactId, ChainIdentity, CopyId, ObjectDigest, Uuid};
use agentrun_node_store::NodeState;
use parking_lot::Mutex;

use super::{Kept, PublicationReads, PublishedCheckpoint, PublishedReader, drive_of};
use crate::subsystems::RootRead;
use crate::testing::{FakeNode, sandbox, tenant};

/// A remote process that answers one stored root and a set of documents.
#[derive(Debug, Default)]
struct FakeReads {
    root: Mutex<Vec<u8>>,
    documents: Mutex<Vec<(String, Vec<u8>)>>,
    roots_read: AtomicU64,
    documents_read: AtomicU64,
    seeds: Mutex<Vec<agentrun_node_channel::records::peer::PeerSeed>>,
}

impl PublicationReads for FakeReads {
    fn seed_peers(
        &self,
        seed: &agentrun_node_channel::records::peer::PeerSeed,
    ) -> Result<(), BoxError> {
        self.seeds.lock().push(seed.clone());
        Ok(())
    }

    fn read_root(&self, _read: RootRead<'_>) -> Result<Vec<u8>, BoxError> {
        self.roots_read.fetch_add(1, Ordering::SeqCst);
        Ok(self.root.lock().clone())
    }

    fn fetch_document(&self, key: &str, _deadline_unix_ms: u64) -> Result<Vec<u8>, BoxError> {
        self.documents_read.fetch_add(1, Ordering::SeqCst);
        self.documents
            .lock()
            .iter()
            .find(|(held, _)| held == key)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| BoxError::new(crate::EngineError::invalid(format!("no {key}"))))
    }
}

fn copy() -> CopyId {
    CopyId::from_uuid(Uuid::now_v7())
}

fn blob(name: &str, bytes: &[u8]) -> Blob {
    Blob {
        name: name.to_owned(),
        digest: ObjectDigest::of_bytes(bytes),
        size: bytes.len() as u64,
        media_type: "application/octet-stream".to_owned(),
    }
}

/// A root of `artifact` whose closure is `files`, carrying the files named in `carry`, with a
/// copy bound for every blob.
fn root_of(
    artifact: ArtifactId,
    files: &[(&str, &[u8])],
    carry: &[&str],
    rootfs: Option<(ChainedFile, &[u8])>,
) -> (PublicationRoot, Vec<u8>) {
    let manifest = Manifest {
        artifact_id: artifact,
        kind: ArtifactKind::Snapshot,
        parent: None,
        blobs: files
            .iter()
            .map(|(name, bytes)| blob(name, bytes))
            .collect(),
    }
    .freeze()
    .unwrap();
    let mut copies: Vec<CopyEntry> = files
        .iter()
        .map(|(_, bytes)| CopyEntry {
            name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
            copy: copy(),
        })
        .collect();
    let rootfs_chain = rootfs.as_ref().map(|(_, document)| {
        let identity = ChainIdentity::of_bytes(document);
        copies.push(CopyEntry {
            name: ObjectName::Content(ObjectDigest::from_bytes(*identity.as_bytes())),
            copy: copy(),
        });
        ChainRef {
            document: identity,
            objects: Vec::new(),
        }
    });
    copies.sort_by_key(|entry| entry.name);
    copies.dedup_by_key(|entry| entry.name);
    let mut bundle = Vec::new();
    let mut carried: Vec<&[u8]> = Vec::new();
    for (name, bytes) in files {
        if carry.contains(name) {
            bundle.push(SizedObject {
                name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
                size: bytes.len() as u64,
            });
            carried.push(bytes);
        }
    }
    let root = PublicationRoot {
        artifact_id: artifact,
        manifest,
        template: "base".to_owned(),
        agent_version: AgentVersion { major: 1, minor: 0 },
        closure: Closure::Directory {
            manifest: files[0].0.to_owned(),
            memory_image: None,
            rootfs: rootfs.as_ref().map(|(file, _)| file.clone()),
        },
        memory_chain: None,
        rootfs_chain,
        rootfs_base: None,
        tools: None,
        toolkits: None,
        image_reads: None,
        bundle,
        copies,
    };
    let stored = root.encode(&carried).unwrap();
    (root, stored)
}

fn asked(artifact: ArtifactId, root: &PublicationRoot) -> PublishedCheckpoint<'static> {
    PublishedCheckpoint {
        artifact,
        manifest: root.manifest_digest(),
        location: "origin://drill/roots/sha256:00.01",
        reader: tenant(),
        sandbox: sandbox(),
        rootfs_chain: None,
        memory_chain: None,
        cpu_template: "T2",
        memory_base: None,
        size: None,
        disk_mib: Some(64),
        deadline_unix_ms: u64::MAX,
        holders: &[],
        held_root: None,
    }
}

fn reader_of(stored: Vec<u8>) -> (Arc<FakeReads>, PublishedReader) {
    let reads = Arc::new(FakeReads::default());
    *reads.root.lock() = stored;
    let reader = PublishedReader::new(Arc::clone(&reads) as Arc<dyn PublicationReads>);
    (reads, reader)
}

#[test]
fn a_root_makes_its_files_carried_or_read_by_their_copies_and_is_read_once() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[
        ("manifest.json", br#"{"state":"$ARTIFACT/vm.state"}"#),
        ("vm.state", b"state bytes"),
        ("memory.img", &[7u8; 4096]),
    ];
    let (root, stored) = root_of(artifact, files, &["manifest.json", "vm.state"], None);
    let (reads, reader) = reader_of(stored);
    let (checkpoint, disks) = reader.checkpoint(&asked(artifact, &root)).unwrap();
    assert!(disks.is_empty());
    assert_eq!(checkpoint.artifact_id, artifact);
    assert_eq!(checkpoint.manifest_file.as_deref(), Some("manifest.json"));
    assert_eq!(checkpoint.template.as_deref(), Some("base"));
    assert_eq!(checkpoint.agent_wire, 1);
    assert_eq!(checkpoint.cpu_template, "T2");
    assert_eq!(checkpoint.disk_mib, 64);
    let mut carried: Vec<_> = checkpoint.carried.iter().map(|f| f.name.as_str()).collect();
    carried.sort_unstable();
    assert_eq!(carried, ["manifest.json", "vm.state"]);
    assert_eq!(checkpoint.files.len(), 1);
    let fetched = &checkpoint.files[0];
    assert_eq!(fetched.name, "memory.img");
    assert_eq!(fetched.size, 4096);
    let name = ObjectName::Content(ObjectDigest::of_bytes(&[7u8; 4096]));
    let bound = root.copy_of(&name).unwrap();
    assert_eq!(fetched.digest, format!("objects/{name}.{bound}"));

    // The root is kept: a second restore of the checkpoint reads none.
    reader.checkpoint(&asked(artifact, &root)).unwrap();
    assert_eq!(reads.roots_read.load(Ordering::SeqCst), 1);
    assert_eq!(reader.kept().0, 1);
}

#[test]
fn the_network_policy_of_a_closure_is_read_with_its_root() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let policy: &[u8] = b"policy bytes";
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}"), ("network-policy", policy)];
    let (root, stored) = root_of(artifact, files, &["manifest.json", "network-policy"], None);
    let (reads, reader) = reader_of(stored);
    let asked = asked(artifact, &root);
    let read = reader.network_policy(&asked).unwrap();
    assert_eq!(read.as_deref(), Some(policy));
    // The restore that follows reads the root no more.
    let (checkpoint, _) = reader.checkpoint(&asked).unwrap();
    let mut named = checkpoint.carried.iter();
    assert!(named.any(|file| file.name == "network-policy" && file.bytes == policy));
    assert_eq!(reads.roots_read.load(Ordering::SeqCst), 1);
    assert_eq!(reads.documents_read.load(Ordering::SeqCst), 0);

    // A root that had no room for it names its copy, whose bytes are checked.
    let (root, stored) = root_of(artifact, files, &["manifest.json"], None);
    let (reads, reader) = reader_of(stored);
    let asked = self::asked(artifact, &root);
    let name = ObjectName::Content(ObjectDigest::of_bytes(policy));
    let key = format!("objects/{name}.{}", root.copy_of(&name).unwrap());
    *reads.documents.lock() = vec![(key.clone(), policy.to_vec())];
    let read = reader.network_policy(&asked).unwrap();
    assert_eq!(read.as_deref(), Some(policy));
    *reads.documents.lock() = vec![(key, b"other bytes!".to_vec())];
    reader.network_policy(&asked).unwrap_err();

    // A closure that carries none says so.
    let (root, stored) = root_of(artifact, &files[..1], &["manifest.json"], None);
    let (_, reader) = reader_of(stored);
    let asked = self::asked(artifact, &root);
    assert_eq!(reader.network_policy(&asked).unwrap(), None);
}

#[test]
fn a_root_that_binds_another_artifact_or_manifest_is_refused() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let other = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (root, stored) = root_of(other, files, &[], None);
    let (_, reader) = reader_of(stored);
    let error = reader.checkpoint(&asked(artifact, &root)).unwrap_err();
    assert_eq!(
        error.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::ArtifactUnavailable)
    );

    let (root, stored) = root_of(artifact, files, &[], None);
    let (_, reader) = reader_of(stored);
    let mut wrong = asked(artifact, &root);
    wrong.manifest = agentrun_identity::ContentDigest::of_bytes(b"another manifest");
    assert!(reader.checkpoint(&wrong).is_err());
}

/// A root that carries the checkpoint's toolkits hands them to the start, which takes the
/// checkpoint's toolkit mounts, export path and exports; a root without them hands none, and
/// toolkits that do not read as a start's refuse the root.
#[test]
fn a_root_s_toolkits_are_the_checkpoint_s() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (root, stored) = root_of(artifact, files, &[], None);
    let (_, reader) = reader_of(stored);
    let (checkpoint, _) = reader.checkpoint(&asked(artifact, &root)).unwrap();
    assert_eq!(checkpoint.toolkits, None);

    let digest = format!("sha256:{}", "ab".repeat(32));
    let text = format!(
        concat!(
            r#"{{"mounts":[{{"toolkit":"tk-tools","digest":"{d}","size_bytes":10,"#,
            r#""path":"/opt/tools","mode":"ro","index":0}}],"export_path":"/exports","#,
            r#""exports":[{{"toolkit":"tk-data","name":"data","digest":"{d}","size_bytes":7,"index":1}}]}}"#
        ),
        d = digest
    );
    let (mut root, _) = root_of(artifact, files, &[], None);
    root.toolkits = Some(agentrun_artifact_format::RawJson::parse(&text).unwrap());
    let (_, reader) = reader_of(root.encode(&[]).unwrap());
    let (checkpoint, _) = reader.checkpoint(&asked(artifact, &root)).unwrap();
    let toolkits = checkpoint.toolkits.unwrap();
    assert_eq!(toolkits.mounts.len(), 1);
    assert_eq!(toolkits.mounts[0].toolkit, "tk-tools");
    assert_eq!(toolkits.export_path.as_deref(), Some("/exports"));
    assert_eq!(toolkits.exports.len(), 1);
    assert_eq!(toolkits.exports[0].index, 1);

    let (mut root, _) = root_of(artifact, files, &[], None);
    root.toolkits = Some(agentrun_artifact_format::RawJson::parse(r#"{"mounts":7}"#).unwrap());
    let (_, reader) = reader_of(root.encode(&[]).unwrap());
    let error = reader.checkpoint(&asked(artifact, &root)).unwrap_err();
    assert_eq!(
        error.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::ArtifactUnavailable)
    );
}

#[test]
fn a_root_that_names_another_disk_chain_than_the_descriptor_is_refused() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (root, stored) = root_of(artifact, files, &[], None);
    let (_, reader) = reader_of(stored);
    let mut wrong = asked(artifact, &root);
    wrong.rootfs_chain = Some(ObjectDigest::of_bytes(b"a chain"));
    assert!(reader.checkpoint(&wrong).is_err());
}

/// A memory chain seeded from a small image: its document's canonical bytes.
fn memory_document(artifact: ArtifactId) -> Vec<u8> {
    use agentrun_artifact_format::{Region, VmmIdentity};
    use agentrun_publication::memory::{SeedInput, encode_seed};
    use agentrun_publication::store::PublicationStore;
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("memory.bin");
    let state = dir.path().join("vmstate.bin");
    std::fs::write(&image, vec![7u8; 4 * 4096]).unwrap();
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
    encoded.document.bytes().to_vec()
}

#[test]
fn memory_stored_as_a_chain_is_served_and_its_file_is_a_hole() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (mut root, _) = root_of(artifact, files, &[], None);
    let document = memory_document(artifact);
    let identity = ChainIdentity::of_bytes(&document);
    let document_name = ObjectName::Content(ObjectDigest::from_bytes(*identity.as_bytes()));
    root.closure = Closure::Directory {
        manifest: "manifest.json".to_owned(),
        memory_image: Some(ChainedFile {
            name: "memory.img".to_owned(),
            size: 4 * 4096,
        }),
        rootfs: None,
    };
    root.memory_chain = Some(ChainRef {
        document: identity,
        objects: Vec::new(),
    });
    root.copies.push(CopyEntry {
        name: document_name,
        copy: copy(),
    });
    root.copies.sort_by_key(|entry| entry.name);
    root.bundle.push(SizedObject {
        name: document_name,
        size: document.len() as u64,
    });
    let stored = root.encode(&[&document]).unwrap();
    let (reads, reader) = reader_of(stored);
    let (checkpoint, disks) = reader.checkpoint(&asked(artifact, &root)).unwrap();
    assert!(disks.is_empty());
    // The root carries the document: nothing more is fetched.
    assert_eq!(reads.documents_read.load(Ordering::SeqCst), 0);
    assert_eq!(checkpoint.holes, vec![("memory.img".to_owned(), 4 * 4096)]);
    let served = checkpoint.served.unwrap();
    assert_eq!(served.source, root.manifest_digest().to_string());
    let memory = served.memory.unwrap();
    assert_eq!(memory.manifest.as_bytes(), document.as_slice());
    assert_eq!(
        memory.document,
        ObjectDigest::from_bytes(*identity.as_bytes())
    );
    // Every copy the root binds is granted, the document's among them.
    assert_eq!(served.grants.len(), root.copies.len());
    assert!(
        served
            .grants
            .iter()
            .any(|grant| grant.blob == document_name.to_string())
    );
}

#[test]
fn a_chained_memory_file_with_no_chain_is_unavailable() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (mut root, _) = root_of(artifact, files, &[], None);
    root.closure = Closure::Directory {
        manifest: "manifest.json".to_owned(),
        memory_image: Some(ChainedFile {
            name: "memory.img".to_owned(),
            size: 1 << 20,
        }),
        rootfs: None,
    };
    let stored = root.encode(&[]).unwrap();
    let (_, reader) = reader_of(stored);
    let error = reader.checkpoint(&asked(artifact, &root)).unwrap_err();
    assert_eq!(
        error.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::ArtifactUnavailable)
    );
}

/// A root of `artifact` whose memory is the chain `document`, which it carries.
fn root_over_memory(artifact: ArtifactId, document: &[u8]) -> (PublicationRoot, Vec<u8>) {
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (mut root, _) = root_of(artifact, files, &[], None);
    let identity = ChainIdentity::of_bytes(document);
    let name = ObjectName::Content(ObjectDigest::from_bytes(*identity.as_bytes()));
    root.closure = Closure::Directory {
        manifest: "manifest.json".to_owned(),
        memory_image: Some(ChainedFile {
            name: "memory.img".to_owned(),
            size: 4 * 4096,
        }),
        rootfs: None,
    };
    root.memory_chain = Some(ChainRef {
        document: identity,
        objects: Vec::new(),
    });
    root.copies.push(CopyEntry { name, copy: copy() });
    root.copies.sort_by_key(|entry| entry.name);
    root.bundle.push(SizedObject {
        name,
        size: document.len() as u64,
    });
    let stored = root.encode(&[document]).unwrap();
    (root, stored)
}

/// A document is named by its bytes: one that breaks a rule does on every node, and one of a
/// later version may be read by a node of a later build.
#[test]
fn a_document_that_breaks_a_rule_is_no_outage() {
    use agentrun_error::{InternalCode, StatusCode};
    let artifact = ArtifactId::new_v7(false, tenant());
    let document = memory_document(artifact);
    let text = std::str::from_utf8(&document).unwrap();
    let code_of = |text: &str| {
        let (root, stored) = root_over_memory(artifact, text.as_bytes());
        let (_, reader) = reader_of(stored);
        let error = reader.checkpoint(&asked(artifact, &root)).unwrap_err();
        assert!(!error.is_retryable() || error.status_code() != code(InternalCode::Unsupported));
        error.status_code()
    };
    fn code(code: InternalCode) -> StatusCode {
        StatusCode::Internal(code)
    }
    let broken = text.replace("\"page_size\":4096", "\"page_size\":8192");
    assert_ne!(broken, text);
    assert_eq!(code_of(&broken), code(InternalCode::Unsupported));
    let later = text.replacen("\"major\":2", "\"major\":3", 1);
    assert_ne!(later, text);
    assert_eq!(code_of(&later), code(InternalCode::NodeInfeasible));
}

#[test]
fn no_guest_is_restored_from_the_chain_of_a_handoffs_round() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let document =
        agentrun_artifact_format::MemoryChainDocument::decode(&memory_document(artifact)).unwrap();
    let mut round = document.document().clone();
    round.vmm = agentrun_artifact_format::VmmIdentity::rounds();
    round.state.size = 0;
    let round = round.freeze().unwrap();
    let (root, stored) = root_over_memory(artifact, round.bytes());
    let (_, reader) = reader_of(stored);
    let error = reader.checkpoint(&asked(artifact, &root)).unwrap_err();
    assert_eq!(
        error.status_code(),
        agentrun_error::StatusCode::Internal(agentrun_error::InternalCode::Unsupported)
    );
    assert!(error.to_string().contains("a handoff's round"), "{error}");
}

#[test]
fn a_chained_disk_takes_its_document_from_the_bundle_or_fetches_it_by_its_copy() {
    let node = FakeNode::new();
    let (disk, _) = node.publish_chain(4 << 20, 0, false);
    let document = disk.document.clone();
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let file = ChainedFile {
        name: "drive-0.img".to_owned(),
        size: 4 << 20,
    };
    let (root, stored) = root_of(artifact, files, &[], Some((file, &document)));
    let (reads, reader) = reader_of(stored);
    let name = ObjectName::Content(ObjectDigest::of_bytes(&document));
    let key = format!("objects/{name}.{}", root.copy_of(&name).unwrap());
    reads.documents.lock().push((key, document.clone()));
    let (checkpoint, disks) = reader.checkpoint(&asked(artifact, &root)).unwrap();
    assert_eq!(disks.len(), 1);
    assert_eq!(disks[0].drive, 0);
    assert_eq!(disks[0].document, document);
    assert!(disks[0].base.is_none());
    assert_eq!(reads.documents_read.load(Ordering::SeqCst), 1);
    // The chained file is laid out from the chain, never fetched as a blob.
    assert!(checkpoint.files.iter().all(|f| f.name != "drive-0.img"));

    // A document that is not its name is refused.
    reads.documents.lock().clear();
    let other = PublishedReader::new(Arc::clone(&reads) as Arc<dyn PublicationReads>);
    let key = format!("objects/{name}.{}", root.copy_of(&name).unwrap());
    reads
        .documents
        .lock()
        .push((key, b"not the chain".to_vec()));
    assert!(other.checkpoint(&asked(artifact, &root)).is_err());
}

#[test]
fn a_drive_is_named_by_its_image_file() {
    let file = |name: &str| ChainedFile {
        name: name.to_owned(),
        size: 1,
    };
    assert_eq!(drive_of(&file("drive-0.img")), Some(0));
    assert_eq!(drive_of(&file("drive-12.img")), Some(12));
    assert_eq!(drive_of(&file("drive-01.img")), None);
    assert_eq!(drive_of(&file("drive-.img")), None);
    assert_eq!(drive_of(&file("disk-0.img")), None);
}

#[test]
fn kept_roots_stay_within_their_bytes_oldest_out() {
    let mut kept = Kept::default();
    kept.keep("a", Arc::from(vec![0u8; 40]), 100);
    kept.keep("b", Arc::from(vec![0u8; 40]), 100);
    kept.keep("c", Arc::from(vec![0u8; 40]), 100);
    assert!(kept.get("a").is_none());
    assert!(kept.get("b").is_some());
    assert!(kept.get("c").is_some());
    assert_eq!(kept.bytes, 80);
    // A root larger than the whole bound is not kept.
    kept.keep("d", Arc::from(vec![0u8; 101]), 100);
    assert!(kept.get("d").is_none());
}

#[test]
fn a_published_checkpoint_restores_through_the_reader() {
    let node = FakeNode::new();
    let published = node.publish_remote();
    // The closure's files as blobs, each at the copy key the root binds.
    let mut contents = Vec::new();
    for file in &published.files {
        let path = node
            .remote
            .objects
            .lock()
            .get(&file.digest)
            .cloned()
            .unwrap();
        contents.push((file.name.clone(), std::fs::read(&path).unwrap(), path));
    }
    contents.sort_by(|a, b| a.0.cmp(&b.0));
    let files: Vec<(&str, &[u8])> = contents
        .iter()
        .map(|(name, bytes, _)| (name.as_str(), bytes.as_slice()))
        .collect();
    let artifact = published.artifact_id;
    let (root, stored) = root_of(artifact, &files, &[], None);
    for (name, bytes, path) in &contents {
        let object = ObjectName::Content(ObjectDigest::of_bytes(bytes));
        let key = format!("objects/{object}.{}", root.copy_of(&object).unwrap());
        node.remote.objects.lock().insert(key, path.clone());
        let _ = name;
    }
    let (_, reader) = reader_of(stored);
    let id = sandbox();
    let mut wanted = asked(artifact, &root);
    wanted.sandbox = id;
    let (remote, disks) = reader.checkpoint(&wanted).unwrap();
    let created = node
        .engine()
        .create_from_published(node.remote_request(id, &remote), remote, disks)
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let record = node.engine().checkpoint_record(&artifact).unwrap();
    // The closure's own description gave the record its shape.
    assert_eq!(record.size, published.size);
    assert_eq!(record.boot_shape, published.boot_shape);
    assert_eq!(record.sandbox_id, id);
}

#[test]
fn holders_are_seeded_before_the_root_is_read() {
    use agentrun_node_channel::records::peer::SeedPeer;
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (root, stored) = root_of(artifact, files, &[], None);
    let (reads, reader) = reader_of(stored);
    let holders = vec![SeedPeer {
        endpoint: "ab".repeat(32),
        node_instance: "node-a/0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3".to_owned(),
        direct_addresses: vec!["10.0.0.1:7443".parse().unwrap()],
    }];
    let mut asked = asked(artifact, &root);
    let named = ObjectDigest::of_bytes(b"the root");
    let location = format!("origin://drill/roots/{named}.0190f1e2d3c47a5b8c6d7e8f90a1b2c3");
    asked.location = &location;
    asked.holders = &holders;
    asked.memory_chain = None;
    reader.checkpoint(&asked).unwrap();
    let seeds = reads.seeds.lock().clone();
    assert_eq!(seeds.len(), 1);
    assert_eq!(seeds[0].peers, holders);
    // The root is read first, so its digest comes first.
    let manifest = ObjectDigest::from_bytes(*root.manifest_digest().as_bytes());
    assert_eq!(seeds[0].digests, [named, manifest]);
    // A capture that holds its root names it itself.
    let held = ObjectDigest::of_bytes(b"the root that is held");
    asked.held_root = Some(held);
    let seed = super::seed_of(&asked, 1_000).unwrap();
    assert_eq!(seed.digests, [held, manifest]);
    // A descriptor that names no holder seeds nothing.
    let (reads, reader) = reader_of(root.encode(&[]).unwrap());
    reader.checkpoint(&asked_plain(artifact, &root)).unwrap();
    assert!(reads.seeds.lock().is_empty());
}

fn asked_plain(artifact: ArtifactId, root: &PublicationRoot) -> PublishedCheckpoint<'static> {
    asked(artifact, root)
}

#[test]
fn a_root_only_peers_hold_is_read_where_the_hold_imported_it() {
    let node = FakeNode::new();
    let (disk, _) = node.publish_chain(4 << 20, 0, false);
    let document = disk.document.clone();
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}"), ("memory.img", &[7u8; 4096])];
    let file = ChainedFile {
        name: "drive-0.img".to_owned(),
        size: 4 << 20,
    };
    let (root, stored) = root_of(artifact, files, &["manifest.json"], Some((file, &document)));
    let name = agentrun_artifact_format::root_name(&stored);
    let published = tempfile::tempdir().unwrap();
    let (reads, reader) = reader_of(Vec::new());
    let reader = reader.with_store(published.path().to_path_buf());
    let mut held = asked(artifact, &root);
    held.location = "";
    held.held_root = Some(name);

    // Nothing imported: unavailable, and no origin is asked.
    assert!(reader.checkpoint(&held).is_err());
    assert_eq!(reads.roots_read.load(Ordering::SeqCst), 0);

    // The import's root and document, as the hold installs them.
    let roots = published.path().join("roots");
    std::fs::create_dir_all(&roots).unwrap();
    std::fs::write(roots.join(name.to_string()), &stored).unwrap();
    let objects = published.path().join("objects");
    std::fs::create_dir_all(&objects).unwrap();
    let document_name = ObjectName::Content(ObjectDigest::of_bytes(&document));
    std::fs::write(objects.join(document_name.to_string()), &document).unwrap();
    let (checkpoint, disks) = reader.checkpoint(&held).unwrap();
    assert_eq!(checkpoint.artifact_id, artifact);
    assert_eq!(disks.len(), 1);
    assert_eq!(disks[0].document, document);
    assert_eq!(checkpoint.files.len(), 1);
    assert_eq!(reads.roots_read.load(Ordering::SeqCst), 0);
    assert_eq!(reads.documents_read.load(Ordering::SeqCst), 0);

    // An imported root that is not its name is refused.
    std::fs::write(roots.join(name.to_string()), b"another root").unwrap();
    assert!(reader.checkpoint(&held).is_err());
}

/// A restart of the control process asks the origin for no root it read before.
#[test]
fn a_root_read_before_a_restart_is_read_from_its_file() {
    let artifact = ArtifactId::new_v7(false, tenant());
    let files: &[(&str, &[u8])] = &[("manifest.json", b"{}")];
    let (root, stored) = root_of(artifact, files, &[], None);
    let name = agentrun_artifact_format::root_name(&stored);
    let location = format!("origin://drill/roots/{name}.01");
    let published = tempfile::tempdir().unwrap();
    let restart = || {
        let (reads, reader) = reader_of(stored.clone());
        (reads, reader.with_store(published.path().to_path_buf()))
    };
    for read in [1, 0] {
        let (reads, reader) = restart();
        let mut asked = asked(artifact, &root);
        asked.location = &location;
        reader.checkpoint(&asked).unwrap();
        assert_eq!(reads.roots_read.load(Ordering::SeqCst), read);
    }
}
