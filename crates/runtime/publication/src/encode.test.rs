use std::collections::BTreeSet;
use std::fs;

use agentrun_artifact_format::{DiskChainDocument, MemoryChainDocument};

use super::*;
use crate::FailureClass;
use crate::error::PublicationError;
use crate::record::{Compression, MemoryPlan};
use crate::testkit::{Checkpoint, from_store, read_disk, read_memory};

const PRODUCER: &str = "agentrun-test 1";

fn store_of(root: &Path) -> PublicationStore {
    PublicationStore::open(&root.join("published")).unwrap()
}

fn object_files(store: &PublicationStore) -> BTreeSet<String> {
    fs::read_dir(store.objects())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect()
}

#[test]
fn an_encode_names_every_blob_and_both_chains() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let order = checkpoint.encode_order(Compression::Lz4);
    let encoded = encode(&store, &order, PRODUCER, &Stop::new()).unwrap();

    let manifest = encoded.frozen_manifest().unwrap();
    assert_eq!(manifest.digest(), encoded.manifest_digest);
    let names: Vec<&str> = manifest.blobs.iter().map(|b| b.name.as_str()).collect();
    // The chained files are not blobs; the rest are, sorted by name.
    assert_eq!(
        names,
        ["config/network-policy", "manifest.json", "vmstate.bin"]
    );
    assert_eq!(encoded.memory_image.as_ref().unwrap().name, "memory.bin");
    assert_eq!(encoded.rootfs.as_ref().unwrap().name, "drive-0.img");

    // The checkpoint manifest is stored as its canonical bytes.
    let canonical = fs::read(store.object_path(&encoded.manifest_object)).unwrap();
    let text = String::from_utf8(canonical).unwrap();
    assert!(text.contains("\"$ARTIFACT/vmstate.bin\""), "{text}");
    assert!(!text.contains("node_local"), "{text}");
    assert!(
        !text.contains(&checkpoint.dir.display().to_string()),
        "{text}"
    );

    let fetch = from_store(&store);
    let memory = encoded.memory_chain.as_ref().unwrap();
    let document = MemoryChainDocument::decode(&fetch(&memory.document.name)).unwrap();
    assert_eq!(read_memory(&document, &fetch), checkpoint.memory_bytes());
    let disk = encoded.rootfs_chain.as_ref().unwrap();
    let document = DiskChainDocument::decode(&fetch(&disk.document.name)).unwrap();
    assert_eq!(read_disk(&document, &fetch), checkpoint.disk_bytes());

    let content = encoded.content();
    assert_eq!(content.manifest_digest, encoded.manifest_digest);
    assert_eq!(content.memory_chain, memory.identity());
    assert_eq!(content.rootfs_chain, disk.identity());
    assert_eq!(content.objects as usize, encoded.objects().len());
    assert!(
        encoded
            .objects()
            .iter()
            .all(|o| store.holds(&o.name, o.size))
    );
}

#[test]
fn a_retried_encode_answers_what_the_first_made() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let order = checkpoint.encode_order(Compression::Lz4);
    let first = encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
    let objects = object_files(&store);
    // The checkpoint is reclaimed: the retry never reads the source.
    fs::remove_dir_all(&checkpoint.dir).unwrap();
    let again = encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
    assert_eq!(again, first);
    assert_eq!(object_files(&store), objects);
}

#[test]
fn an_encode_cut_short_after_its_layout_names_the_same_objects_again() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let order = checkpoint.encode_order(Compression::Lz4);
    let first = encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
    let objects = object_files(&store);
    // A crash lost the record: the step runs again over the laid-out closure.
    fs::remove_file(store.encoded_path(&checkpoint.artifact)).unwrap();
    fs::remove_dir_all(&checkpoint.dir).unwrap();
    let again = encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
    assert_eq!(again, first);
    assert_eq!(object_files(&store), objects);
}

#[test]
fn a_closure_file_that_grew_ends_the_job() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let memory = fs::OpenOptions::new()
        .write(true)
        .open(checkpoint.dir.join("memory.bin"))
        .unwrap();
    memory
        .set_len(memory.metadata().unwrap().len() + 4096)
        .unwrap();
    let error = encode(
        &store,
        &checkpoint.encode_order(Compression::Lz4),
        PRODUCER,
        &Stop::new(),
    )
    .unwrap_err();
    assert_eq!(error.class(), FailureClass::Terminal, "{error}");
    assert!(!store.closure_dir(&checkpoint.artifact).exists());
}

#[test]
fn a_plan_that_disagrees_with_the_row_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let chain = ChainIdentity::from_bytes([7; 32]);

    let mut sealed_elsewhere = checkpoint.encode_order(Compression::Lz4);
    sealed_elsewhere.memory = Some(MemoryPlan::Sealed {
        file: "memory.bin".to_owned(),
        chain,
        referenced: Vec::new(),
    });
    let mut encode_over_chain = checkpoint.encode_order(Compression::Lz4);
    if let Some(row) = &mut encode_over_chain.artifact {
        row.memory_chain = Some(chain);
    }
    let mut unknown_file = checkpoint.encode_order(Compression::Lz4);
    if let Some(DiskPlan::Local(local)) = &mut unknown_file.disk {
        local.file = "drive-9.img".to_owned();
    }
    let mut manifest_as_disk = checkpoint.encode_order(Compression::Lz4);
    if let Some(DiskPlan::Local(local)) = &mut manifest_as_disk.disk {
        local.file = "manifest.json".to_owned();
    }
    for order in [
        sealed_elsewhere,
        encode_over_chain,
        unknown_file,
        manifest_as_disk,
    ] {
        let error = encode(&store, &order, PRODUCER, &Stop::new()).unwrap_err();
        assert_eq!(error.class(), FailureClass::Blocked, "{error}");
        assert!(!store.closure_dir(&checkpoint.artifact).exists());
    }
}

#[test]
fn a_written_drive_with_no_plan_of_its_own_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let order = |disk: Option<DiskPlan>, written: &[u32]| {
        let mut order = checkpoint.encode_order(Compression::Lz4);
        order.disk = disk;
        order.written_drives = written.to_vec();
        order
    };
    let planned = || Some(checkpoint.disk_plan(Compression::Lz4));
    // No plan, a blob, a plan of another drive, and two drives of which one has a plan.
    for order in [
        order(None, &[0]),
        order(Some(DiskPlan::Blob), &[0]),
        order(planned(), &[1]),
        order(planned(), &[0, 1]),
    ] {
        let error = encode(&store, &order, PRODUCER, &Stop::new()).unwrap_err();
        assert_eq!(error.class(), FailureClass::Blocked, "{error}");
        assert!(!store.closure_dir(&checkpoint.artifact).exists());
    }
    // A drive that nobody wrote to may go as a chain or as its file.
    encode(&store, &order(planned(), &[]), PRODUCER, &Stop::new()).unwrap();
}

#[test]
fn an_artifact_the_node_no_longer_holds_is_terminal() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let mut order = checkpoint.encode_order(Compression::Lz4);
    order.artifact = None;
    let error = encode(&store, &order, PRODUCER, &Stop::new()).unwrap_err();
    assert!(
        matches!(error, crate::PublicationError::ArtifactGone { .. }),
        "{error}"
    );
    assert_eq!(error.class(), FailureClass::Terminal);
}

#[test]
fn blob_plans_publish_the_files_as_blobs() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let mut order = checkpoint.encode_order(Compression::Lz4);
    order.memory = Some(MemoryPlan::Blob);
    order.disk = Some(DiskPlan::Blob);
    order.written_drives.clear();
    let encoded = encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
    let manifest = encoded.frozen_manifest().unwrap();
    assert_eq!(manifest.blobs.len(), 5);
    assert!(encoded.memory_chain.is_none() && encoded.rootfs_chain.is_none());
    assert!(encoded.memory_image.is_none() && encoded.rootfs.is_none());
    let Closure::Directory {
        memory_image,
        rootfs,
        ..
    } = encoded.closure()
    else {
        panic!("not a directory");
    };
    assert!(memory_image.is_none() && rootfs.is_none());
}

#[test]
fn a_sealed_plan_names_the_chain_the_control_process_encoded() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    // The control process encodes the memory into the store and names it on the row.
    let seeded = encode(
        &store,
        &checkpoint.encode_order(Compression::Lz4),
        PRODUCER,
        &Stop::new(),
    )
    .unwrap();
    let chain = seeded.memory_chain.as_ref().unwrap().identity().unwrap();
    store.release(&checkpoint.artifact).unwrap();
    let mut order = checkpoint.encode_order(Compression::Lz4);
    order.operation_id = crate::testkit::operation();
    order.memory = Some(MemoryPlan::Sealed {
        file: "memory.bin".to_owned(),
        chain,
        referenced: Vec::new(),
    });
    if let Some(row) = &mut order.artifact {
        row.memory_chain = Some(chain);
    }
    let encoded = encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
    assert_eq!(
        encoded.memory_chain.as_ref().unwrap().identity(),
        Some(chain)
    );
    assert_eq!(encoded.manifest_digest, seeded.manifest_digest);
}

#[test]
fn an_encode_that_meets_a_reclaim_of_the_store_waits_for_it() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let order = checkpoint.encode_order(Compression::Lz4);
    let reclaiming = store.reclaiming().unwrap().unwrap();
    let ended = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            assert!(object_files(&store).is_empty(), "nothing is written yet");
            ended.store(true, std::sync::atomic::Ordering::SeqCst);
            drop(reclaiming);
        });
        encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
        assert!(ended.load(std::sync::atomic::Ordering::SeqCst));
    });
}

#[test]
fn an_encode_stopped_while_it_waits_for_a_reclaim_ends_at_once() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let order = checkpoint.encode_order(Compression::Lz4);
    let _reclaiming = store.reclaiming().unwrap().unwrap();
    let stop = Stop::new();
    stop.stop();
    let error = encode(&store, &order, PRODUCER, &stop).unwrap_err();
    assert!(matches!(error, PublicationError::Stopped { .. }), "{error}");
    assert!(object_files(&store).is_empty());
}

#[test]
fn an_encode_whose_reclaim_does_not_end_fails_retryably_and_writes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let checkpoint = Checkpoint::new(root.path());
    let store = store_of(root.path());
    let order = checkpoint.encode_order(Compression::Lz4);
    let reclaiming = store.reclaiming().unwrap().unwrap();
    let wait = Duration::from_millis(20);
    let error = encode_within(&store, &order, PRODUCER, &Stop::new(), wait).unwrap_err();
    assert_eq!(error.class(), FailureClass::Retryable, "{error}");
    assert!(object_files(&store).is_empty());
    drop(reclaiming);
    encode(&store, &order, PRODUCER, &Stop::new()).unwrap();
    // An encoder holds the lock shared: another may too, a reclaim may not.
    let encoding = store.encoding().unwrap().unwrap();
    assert!(store.encoding().unwrap().is_some());
    assert!(store.reclaiming().unwrap().is_none());
    drop(encoding);
    assert!(store.reclaiming().unwrap().is_some());
}
