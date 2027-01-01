#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_artifact_format::{DiskChainDocument, ObjectName};
use agentrun_error::BoxError;
use agentrun_identity::{ObjectDigest, OperationId, SandboxId};
use parking_lot::Mutex;

use super::{HeadRecord, HeadStore, compaction_due, compaction_window, decode_head};
use crate::entry::rootfs_cut::{HeldBase, RootfsRow, hold_name, phase};
use crate::subsystems::chain_documents::CHAIN_DOCUMENTS;
use crate::testing::{FakeNode, mutation, sandbox};

/// A registered template the node does not hold until it pulls it.
const PULLED: &str = "t0a1b2c3/pulled:1";

/// An origin in a directory.
pub(crate) struct Origin {
    pub(crate) dir: PathBuf,
    /// The key of each upload that ended, in their order.
    pub(crate) keys: Mutex<Vec<String>>,
    /// The uploads that it takes before it goes down; none where it stays up.
    pub(crate) takes: Mutex<Option<usize>>,
}

impl Origin {
    pub(crate) fn new(dir: &Path) -> Self {
        fs::create_dir_all(dir.join("objects")).unwrap();
        Origin {
            dir: dir.to_path_buf(),
            keys: Mutex::new(Vec::new()),
            takes: Mutex::new(None),
        }
    }
}

impl HeadStore for Origin {
    fn store(&self, key: &str, path: &Path, size: u64, _bound: Duration) -> Result<(), BoxError> {
        assert_eq!(fs::metadata(path).unwrap().len(), size);
        if let Some(takes) = self.takes.lock().as_mut() {
            *takes = (takes.checked_sub(1))
                .ok_or_else(|| BoxError::new(crate::EngineError::invalid("the origin is down")))?;
        }
        fs::copy(path, self.dir.join(key)).unwrap();
        self.keys.lock().push(key.to_owned());
        Ok(())
    }
}

/// Lays the sandbox's root base out as an ext4 image of 1 GiB with a little data, before its
/// first cut.
pub(crate) fn ext4_base(node: &FakeNode, sandbox: SandboxId) {
    let (backend, _) = node.engine().core.live.filed(&sandbox).unwrap();
    let dir = node
        .settings
        .system_dir
        .join("fake-deltas")
        .join(backend.to_string());
    fs::create_dir_all(&dir).unwrap();
    let file = fs::File::create(dir.join("base.img")).unwrap();
    file.set_len(1 << 30).unwrap();
    let mut superblock = [0u8; 1024];
    superblock[0x18..0x1C].copy_from_slice(&2u32.to_le_bytes());
    superblock[0x38..0x3A].copy_from_slice(&0xEF53u16.to_le_bytes());
    file.write_all_at(&superblock, 1024).unwrap();
    file.write_all_at(&[7u8; 4096], 1 << 20).unwrap();
}

/// Writes a block of `byte` at block `block` of the sandbox's root, as its guest would: the drive
/// over the base is laid out first where no cut laid it out yet.
pub(crate) fn write_root(node: &FakeNode, sandbox: SandboxId, block: u64, byte: u8) {
    let (backend, _) = node.engine().core.live.filed(&sandbox).unwrap();
    let dir = node
        .settings
        .system_dir
        .join("fake-deltas")
        .join(backend.to_string());
    let drive = agentrun_chains::Drive::new(
        agentrun_chains::VmDir::at(&dir),
        0,
        &dir.join("drive-0.link"),
    );
    if fs::symlink_metadata(drive.link()).is_err() {
        drive
            .create(
                agentrun_chains::BaseSource::File(&dir.join("base.img")),
                1 << 30,
                agentrun_chains::WriterOptions::default(),
            )
            .unwrap();
    }
    // The fake driver indexes no chain; the engine stands on the index of the writer's parent.
    agentrun_chains::ensure_parent_index(&drive).unwrap();
    let mut engine =
        agentrun_cow::CowEngine::open(drive.link(), agentrun_cow::EngineOptions::default())
            .unwrap();
    engine.write(block * 4096, &[byte; 4096]).unwrap();
    engine.flush().unwrap();
}

pub(crate) fn cut_phase(node: &FakeNode, operation: agentrun_identity::OperationId) -> String {
    let stored = node
        .engine()
        .store()
        .node()
        .read(|view| view.rootfs_cut(&operation))
        .unwrap()
        .unwrap();
    RootfsRow::decode(&stored).unwrap().phase
}

/// Installs a head over the disk chain `document`, no layer of which is its own.
pub(crate) fn install_head(node: &FakeNode, document: &[u8]) {
    let id = node.create();
    let record = HeadRecord {
        operation_id: mutation().operation_id.to_string(),
        document: String::from_utf8(document.to_vec()).unwrap(),
        objects: Vec::new(),
        published: None,
    };
    let core = &node.engine().core;
    let execution = core.row(&id).unwrap().record.execution_id.unwrap();
    let row = record.row(id, execution, 1).unwrap();
    core.store
        .node()
        .write(agentrun_node_store::WriterUse::DiskRecords, |txn| {
            txn.insert_rootfs_head(&row)
        })
        .unwrap();
}

pub(crate) fn head(node: &FakeNode, sandbox: SandboxId) -> (u64, HeadRecord) {
    let row = node
        .engine()
        .store()
        .node()
        .read(|view| view.rootfs_head(&sandbox))
        .unwrap()
        .unwrap();
    (row.revision, decode_head(&row).unwrap())
}

#[test]
fn a_pass_exports_a_capture_installs_its_head_releases_its_hold_and_publishes() {
    let node = FakeNode::new();
    let id = node.create();
    ext4_base(&node, id);
    write_root(&node, id, 300, 1);
    let first = mutation();
    node.engine().checkpoint_rootfs(id, first).unwrap();
    let origin = Origin::new(&node.dir.path().join("origin"));

    let report = node.engine().maintain(Some(&origin));
    assert_eq!(report.exported, 1, "{report:?}");
    assert_eq!(report.released, 1, "{report:?}");
    assert_eq!(report.stored, 1, "{report:?}");
    assert_eq!(cut_phase(&node, first.operation_id), phase::SEALED);
    let hold = node
        .settings
        .data_dir
        .join("deltas")
        .join("holds")
        .join(hold_name(first.operation_id));
    assert!(!hold.exists(), "the hold goes once the head is installed");

    // The head: revision 1, its document and every object it owns, the document last; the
    // origin holds each under a copy of its own, the document stored last.
    let (revision, record) = head(&node, id);
    assert_eq!(revision, 1);
    let document = record.document().unwrap();
    assert_eq!(
        document.lowers.len(),
        2,
        "the base image and the sealed delta"
    );
    assert_eq!(record.objects.len(), 3);
    let published = record.published.clone().unwrap();
    assert_eq!(published.revision, 1);
    assert_eq!(published.copies.len(), 3);
    let keys = origin.keys.lock().clone();
    assert_eq!(keys.len(), 3);
    assert_eq!(keys.last(), Some(&published.location));
    assert!(origin.dir.join(&published.location).is_file());

    // A pass with nothing due stores nothing again.
    let report = node.engine().maintain(Some(&origin));
    assert_eq!((report.stored, report.published), (0, 0));
    assert_eq!(origin.keys.lock().len(), 3);
    // The replay of the capture still answers from its row.
    assert_eq!(
        node.engine()
            .checkpoint_rootfs(id, first)
            .unwrap()
            .installs_revision,
        1
    );
}

#[test]
fn heads_install_in_reserved_revision_order() {
    let node = FakeNode::new();
    let id = node.create();
    ext4_base(&node, id);
    let first = mutation();
    let second = mutation();
    write_root(&node, id, 300, 1);
    node.engine().checkpoint_rootfs(id, first).unwrap();
    write_root(&node, id, 301, 2);
    node.engine().checkpoint_rootfs(id, second).unwrap();
    let report = node.engine().maintain(None);
    assert_eq!(report.exported, 2, "{report:?}");
    let (revision, record) = head(&node, id);
    assert_eq!(revision, 2);
    assert_eq!(record.operation_id, second.operation_id.to_string());
    assert_eq!(record.document().unwrap().lowers.len(), 3);
    assert!(record.published.is_none(), "no origin stores it");
    // Each capture is whole: the second names every local delta above the base.
    assert_eq!(cut_phase(&node, first.operation_id), phase::ENCODED);
    assert_eq!(cut_phase(&node, second.operation_id), phase::ENCODED);
}

#[test]
fn objects_nothing_names_are_retired_after_the_guard() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.orphan_age_guard = Duration::from_secs(1);
    });
    let id = node.create();
    ext4_base(&node, id);
    write_root(&node, id, 300, 1);
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
    node.engine().maintain(None);
    let (_, record) = head(&node, id);
    let store = node.engine().publication_store().unwrap();
    // An object of the tenant that no head names.
    let tenant = record
        .objects
        .iter()
        .find_map(|object| match ObjectName::parse(&object.name) {
            Ok(ObjectName::Assigned(name)) => Some(name.tenant()),
            _ => None,
        })
        .unwrap();
    let orphan = ObjectName::Assigned(agentrun_identity::AssignedName::new_v7(tenant));
    store.write_object(&orphan, b"orphan").unwrap();
    super::record_candidates(
        &node.engine().core,
        id,
        mutation().operation_id,
        std::iter::once(orphan.to_string()),
    )
    .unwrap();
    node.clock.advance(5_000);
    let report = node.engine().maintain(None);
    assert_eq!(report.retired, 1, "{report:?}");
    assert!(!store.object_path(&orphan).exists());
    // What the head names stays.
    for object in &record.objects {
        let name = ObjectName::parse(&object.name).unwrap();
        assert!(store.holds(&name, object.size), "{}", object.name);
    }
    let left = node
        .engine()
        .store()
        .node()
        .read(|view| view.rootfs_objects_before(i64::MAX, 100))
        .unwrap();
    assert!(left.is_empty(), "every candidate is settled: {left:?}");
}

#[test]
fn a_chain_is_due_near_its_ceiling_and_its_window_stops_at_what_the_store_lacks() {
    assert!(!compaction_due(55, 64));
    assert!(compaction_due(56, 64));
    assert!(
        compaction_due(56, 200),
        "the portable ceiling bounds a deeper qualification"
    );
    assert!(compaction_due(3, 10));

    let node = FakeNode::new();
    let id = node.create();
    ext4_base(&node, id);
    write_root(&node, id, 300, 1);
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
    write_root(&node, id, 301, 2);
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
    node.engine().maintain(None);
    let (_, record) = head(&node, id);
    let document = record.document().unwrap();
    assert_eq!(document.lowers.len(), 3);
    assert_eq!(compaction_window(&document, |_, _| true), Some(0..3));
    let newest = document.lowers[2].name;
    let base = document.lowers[0].name;
    assert_eq!(
        compaction_window(&document, |name, _| *name != base),
        Some(1..3)
    );
    assert_eq!(
        compaction_window(&document, |name, _| *name != newest),
        None
    );
}

#[test]
fn an_export_the_maintenance_ledger_has_no_room_for_waits_for_the_next_pass() {
    let node = FakeNode::new();
    let id = node.create();
    ext4_base(&node, id);
    write_root(&node, id, 300, 1);
    let first = mutation();
    node.engine().checkpoint_rootfs(id, first).unwrap();
    // 85 % used: nothing more fits under `evict_above`.
    node.disk.set(1 << 30, (1 << 30) * 15 / 100);
    let report = node.engine().maintain(None);
    assert_eq!((report.exported, report.waiting), (0, 1), "{report:?}");
    assert_eq!(cut_phase(&node, first.operation_id), phase::CAPTURED);
    node.disk.set(1 << 30, 1 << 29);
    let report = node.engine().maintain(None);
    assert_eq!(report.exported, 1, "{report:?}");
    assert!(node.engine().core.ledger.idle());
}

#[test]
fn objects_are_retired_only_while_the_maintenance_ledger_is_idle() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.orphan_age_guard = Duration::from_secs(1);
    });
    let id = node.create();
    ext4_base(&node, id);
    write_root(&node, id, 300, 1);
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
    node.engine().maintain(None);
    let (_, record) = head(&node, id);
    let store = node.engine().publication_store().unwrap();
    let tenant = record
        .objects
        .iter()
        .find_map(|object| match ObjectName::parse(&object.name) {
            Ok(ObjectName::Assigned(name)) => Some(name.tenant()),
            _ => None,
        })
        .unwrap();
    let orphan = ObjectName::Assigned(agentrun_identity::AssignedName::new_v7(tenant));
    store.write_object(&orphan, b"orphan").unwrap();
    super::record_candidates(
        &node.engine().core,
        id,
        mutation().operation_id,
        std::iter::once(orphan.to_string()),
    )
    .unwrap();
    node.clock.advance(5_000);
    let engine = node.engine();
    let running = engine
        .core
        .ledger
        .background(&store.objects(), &crate::ledger::Need::default())
        .unwrap();
    assert_eq!(engine.maintain(None).retired, 0);
    assert!(store.object_path(&orphan).exists());
    drop(running);
    assert_eq!(engine.maintain(None).retired, 1);
    assert!(!store.object_path(&orphan).exists());
}

// ---------------------------------------------------------------- the store's owners

/// A node whose candidates are old enough a second after they are recorded.
fn guarded_node() -> FakeNode {
    FakeNode::with(Default::default(), |settings| {
        settings.orphan_age_guard = Duration::from_secs(1);
    })
}

fn content(name: &ObjectName) -> ObjectDigest {
    match name {
        ObjectName::Content(digest) => *digest,
        ObjectName::Assigned(_) => panic!("{name} is not named by its content"),
    }
}

#[test]
fn a_content_named_candidate_no_owner_names_is_retired_and_forgotten() {
    let node = guarded_node();
    let engine = node.engine();
    let core = &engine.core;
    let store = engine.publication_store().unwrap();
    let loose = ObjectDigest::from_bytes([1; 32]);
    let named = ObjectDigest::from_bytes([2; 32]);
    for digest in [loose, named] {
        store
            .write_object(&ObjectName::Content(digest), b"bytes")
            .unwrap();
    }
    // An import's kept entry names one; the held index holds both.
    crate::entry::held::keep_entry(
        &crate::entry::held::imports_dir(&node.settings.data_dir).join("m.entry"),
        ObjectDigest::from_bytes([8; 32]),
        &[named],
    );
    core.held
        .learn(ObjectDigest::from_bytes([9; 32]), [loose], None);
    super::record_candidates(
        core,
        sandbox(),
        mutation().operation_id,
        [loose, named]
            .map(|digest| ObjectName::Content(digest).to_string())
            .into_iter(),
    )
    .unwrap();
    node.clock.advance(5_000);

    assert_eq!(engine.maintain(None).retired, 1);
    assert!(!store.object_path(&ObjectName::Content(loose)).exists());
    assert!(store.object_path(&ObjectName::Content(named)).exists());
    assert!(
        engine.held_manifests().is_empty(),
        "the entry of what went is dropped"
    );
    let left = core
        .store
        .node()
        .read(|view| view.rootfs_objects_before(i64::MAX, 100))
        .unwrap();
    assert!(left.is_empty(), "every candidate is settled: {left:?}");
}

#[test]
fn an_aged_entry_of_the_encode_cache_leaves_its_object_to_retirement() {
    let node = guarded_node();
    let engine = node.engine();
    let store = engine.publication_store().unwrap();
    let images = tempfile::tempdir().unwrap();
    let layer = |fill: u8| {
        let image = images.path().join(format!("image-{fill}"));
        fs::write(&image, vec![fill; 8192]).unwrap();
        agentrun_publication::disk::image_layer(
            &store,
            &image,
            Default::default(),
            &agentrun_publication::Stop::new(),
        )
        .unwrap()
    };
    let (aged, young) = (layer(7), layer(9));
    let entries = agentrun_publication::disk::cache_entries(&store).unwrap();
    assert_eq!(entries.len(), 2);
    let entry = entries
        .iter()
        .find(|entry| entry.name.as_ref() == Some(&aged.name))
        .unwrap();
    fs::File::options()
        .write(true)
        .open(&entry.path)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - 2 * super::CACHE_KEPT)
        .unwrap();
    engine.core.held.learn(
        ObjectDigest::from_bytes([3; 32]),
        [content(&aged.name)],
        None,
    );

    // The aged entry goes and records its object, which the guard keeps for now.
    assert_eq!(engine.maintain(None).retired, 0);
    let entries = agentrun_publication::disk::cache_entries(&store).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name.as_ref(), Some(&young.name));
    assert!(store.holds(&aged.name, aged.encoded_size));

    node.clock.advance(5_000);
    assert_eq!(engine.sweep().retired, 1, "the sweep retires it too");
    assert!(!store.holds(&aged.name, aged.encoded_size));
    assert!(store.holds(&young.name, young.encoded_size));
    assert!(engine.held_manifests().is_empty());
}

#[test]
fn a_layer_whose_encode_ended_before_anything_named_it_is_retired() {
    let node = guarded_node();
    let engine = node.engine();
    let store = engine.publication_store().unwrap();
    let images = tempfile::tempdir().unwrap();
    let image = images.path().join("image");
    fs::write(&image, vec![5; 8192]).unwrap();
    let encode = || {
        agentrun_publication::disk::image_layer(
            &store,
            &image,
            Default::default(),
            &agentrun_publication::Stop::new(),
        )
    };
    // The process ends between the layer's name and its index entry: no entry can be written.
    let index = store.objects().join(".delta-layers");
    fs::write(&index, b"").unwrap();
    encode().unwrap_err();
    fs::remove_file(&index).unwrap();
    let left = store.new_layers().unwrap();
    assert_eq!(left.len(), 1);
    assert!(store.object_path(&left[0]).exists());

    // The pass that finds it records it, and the guard keeps it for a take in the meantime.
    assert_eq!(engine.maintain(None).retired, 0);
    assert!(store.new_layers().unwrap().is_empty());
    assert!(store.object_path(&left[0]).exists());
    node.clock.advance(5_000);
    assert_eq!(engine.maintain(None).retired, 1);
    assert!(!store.object_path(&left[0]).exists());

    // A layer that its index names leaves no note.
    let layer = encode().unwrap();
    assert!(store.new_layers().unwrap().is_empty());
    assert!(store.holds(&layer.name, layer.encoded_size));
}

#[test]
fn a_retirement_with_nothing_to_take_does_not_hold_the_store() {
    let node = guarded_node();
    let engine = node.engine();
    let store = engine.publication_store().unwrap();
    let cutoff = || engine.core.now_ms() - 1_000;
    assert!(!engine.retirement_is_due(&store, cutoff()).unwrap());
    let loose = ObjectName::Content(ObjectDigest::from_bytes([1; 32]));
    store.write_object(&loose, b"bytes").unwrap();
    super::record_candidates(
        &engine.core,
        sandbox(),
        mutation().operation_id,
        std::iter::once(loose.to_string()),
    )
    .unwrap();
    assert!(
        !engine.retirement_is_due(&store, cutoff()).unwrap(),
        "the guard keeps a young candidate"
    );
    node.clock.advance(5_000);
    assert!(engine.retirement_is_due(&store, cutoff()).unwrap());
    assert_eq!(engine.maintain(None).retired, 1);
    assert!(!engine.retirement_is_due(&store, cutoff()).unwrap());
}

#[test]
fn retirement_and_the_encoders_put_each_other_off() {
    let node = guarded_node();
    let engine = node.engine();
    let store = engine.publication_store().unwrap();
    let loose = ObjectName::Content(ObjectDigest::from_bytes([1; 32]));
    store.write_object(&loose, b"bytes").unwrap();
    super::record_candidates(
        &engine.core,
        sandbox(),
        mutation().operation_id,
        std::iter::once(loose.to_string()),
    )
    .unwrap();
    node.clock.advance(5_000);

    let encoding = store.encoding().unwrap().unwrap();
    assert!(store.reclaiming().unwrap().is_none());
    assert_eq!(
        engine.maintain(None).retired,
        0,
        "an encoder holds the store"
    );
    assert!(store.object_path(&loose).exists());
    let waited = || {
        let waiting = engine.core.retirement.waiting.lock();
        waiting
            .as_ref()
            .map(|waiting| engine.core.now_ms() - waiting.since_ms)
    };
    assert_eq!(waited(), Some(0));
    node.clock.advance(20_000);
    engine.maintain(None);
    assert_eq!(waited(), Some(20_000), "it waits since the first pass");
    drop(encoding);

    let reclaiming = store.reclaiming().unwrap().unwrap();
    assert!(store.encoding().unwrap().is_none());
    drop(reclaiming);
    assert_eq!(engine.maintain(None).retired, 1);
    assert_eq!(waited(), None);
}

// ---------------------------------------------------------------- roots over a told chain

/// Writes a block of `byte` at block `block` of the root drive `drive` of the sandbox's run, as
/// its guest would through the drive's engine.
fn write_laid_out(node: &FakeNode, sandbox: SandboxId, drive: u32, block: u64, byte: u8) {
    let dir = node.run_dir_of(sandbox);
    let drive = agentrun_chains::Drive::new(
        agentrun_chains::VmDir::at(&dir),
        drive,
        &dir.join(format!("d{drive}")),
    );
    agentrun_chains::ensure_parent_index(&drive).unwrap();
    let mut engine =
        agentrun_cow::CowEngine::open(drive.link(), agentrun_cow::EngineOptions::default())
            .unwrap();
    engine.write(block * 4096, &[byte; 4096]).unwrap();
    engine.flush().unwrap();
}

/// Writes a block of `byte` at block `block` of the current writer of the root drive `drive` of
/// the sandbox's run without reading its base, as an engine records a whole-block write: the
/// payload, then the block's byte of the map. A served device's base opens on Linux alone.
fn write_writer(node: &FakeNode, sandbox: SandboxId, drive: u32, block: u64, byte: u8) {
    write_block(node, sandbox, drive, block, &[byte; 4096]);
}

/// [`write_writer`] of the block `bytes`.
pub(crate) fn write_block(
    node: &FakeNode,
    sandbox: SandboxId,
    drive: u32,
    block: u64,
    bytes: &[u8; 4096],
) {
    let link = node.run_dir_of(sandbox).join(format!("d{drive}"));
    let path = fs::canonicalize(link).unwrap();
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    let io = agentrun_cow::PositionalIo::new(file.try_clone().unwrap());
    let layout = agentrun_cow::file::read_header(&io).unwrap().layout();
    file.write_all_at(bytes, layout.block_offset(block))
        .unwrap();
    file.write_all_at(
        &[agentrun_cow::delta::Ownership::Data.as_byte()],
        layout.map_offset() + block,
    )
    .unwrap();
}

pub(crate) fn captured(node: &FakeNode, operation: OperationId) -> RootfsRow {
    let stored = node
        .engine()
        .store()
        .node()
        .read(|view| view.rootfs_cut(&operation))
        .unwrap()
        .unwrap();
    RootfsRow::decode(&stored).unwrap()
}

pub(crate) fn held(node: &FakeNode, operation: OperationId) -> PathBuf {
    node.settings
        .data_dir
        .join("deltas")
        .join("holds")
        .join(hold_name(operation))
}

/// Checks that the head of `sandbox` stands on the chain `base` (its lowers, then one layer of
/// the sandbox's own) and owns only that layer and its document, which `origin` stored alone.
fn assert_head_over(node: &FakeNode, sandbox: SandboxId, base: &[u8], origin: &Origin) {
    let base = DiskChainDocument::decode(base).unwrap();
    let (revision, record) = head(node, sandbox);
    assert_eq!(revision, 1);
    let document = record.document().unwrap();
    assert_eq!(document.lowers.len(), base.lowers.len() + 1);
    assert_eq!(
        document.lowers[..base.lowers.len()],
        base.lowers[..],
        "the head references the chain's layers"
    );
    assert_eq!(
        document.subject,
        ObjectDigest::from_bytes(*base.identity().as_bytes())
    );
    assert_eq!(document.filesystem, base.filesystem);
    // The head owns the sandbox's layer and its document; no layer of the chain is its own.
    assert_eq!(record.objects.len(), 2, "{:?}", record.objects);
    let keys = origin.keys.lock().clone();
    for lower in &base.lowers {
        let name = lower.name.to_string();
        assert!(
            !record.objects.iter().any(|object| object.name == name),
            "{name}"
        );
        assert!(
            !keys.iter().any(|key| key.contains(&name)),
            "{name} is not uploaded again"
        );
    }
    let own = document.lowers.last().unwrap().name.to_string();
    assert_eq!(record.objects[0].name, own);
    assert_eq!(keys.len(), 2, "the sandbox's layer and the document");
}

#[test]
fn a_capture_over_a_pulled_template_references_its_layers_and_uploads_only_its_own() {
    let node = FakeNode::local();
    let (drive, size) = node.template_drive();
    let (disk, _) = node.publish_chain(size, drive, false);
    let pull = node.template_pull(
        PULLED,
        "origin-1",
        crate::TemplateDisk::Chain {
            document: disk.document.clone(),
        },
    );
    let id = sandbox();
    node.engine()
        .create_pulling(node.template_request(id, PULLED), pull)
        .unwrap();
    write_laid_out(&node, id, drive, 300, 1);
    let first = mutation();
    node.engine().checkpoint_rootfs(id, first).unwrap();

    // The hold keeps the template's chain document in place of its image.
    let row = captured(&node, first.operation_id);
    let Some(HeldBase::Chain { document, .. }) = &row.capture.base else {
        panic!("a chain base: {:?}", row.capture.base);
    };
    let hold = held(&node, first.operation_id);
    assert_eq!(fs::read(hold.join(document)).unwrap(), disk.document);
    let names: Vec<String> = fs::read_dir(&hold)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|name| name.ends_with(".base")),
        "the image is not held: {names:?}"
    );

    let origin = Origin::new(&node.dir.path().join("origin"));
    let report = node.engine().maintain(Some(&origin));
    assert_eq!(report.exported, 1, "{report:?}");
    assert_eq!(report.stored, 1, "{report:?}");
    assert_head_over(&node, id, &disk.document, &origin);
    assert!(!hold.exists(), "the hold goes once the head is installed");
}

/// A disk over a template whose layers the node knows no copy of at its durable origin does not name
/// them: no other node would read them. It holds the template's image, and the head has its content.
#[test]
fn a_capture_over_a_template_of_no_known_copy_holds_its_image() {
    let node = FakeNode::local_with(|settings| {
        settings.durable_origin = Some("origin-1".to_owned());
    });
    let (drive, size) = node.template_drive();
    let (disk, _) = node.publish_chain(size, drive, false);
    let document = disk.document.clone();
    let pull = node.template_pull(PULLED, "origin-1", crate::TemplateDisk::Chain { document });
    let id = sandbox();
    node.engine()
        .create_pulling(node.template_request(id, PULLED), pull)
        .unwrap();
    write_laid_out(&node, id, drive, 300, 1);
    let first = mutation();
    node.engine().checkpoint_rootfs(id, first).unwrap();
    let row = captured(&node, first.operation_id);
    assert!(
        matches!(&row.capture.base, Some(HeldBase::File { .. })),
        "{:?}",
        row.capture.base
    );
}

#[test]
fn a_root_served_from_a_device_is_captured_over_the_chain_it_serves() {
    let node = FakeNode::served();
    let (id, drive, document) = node.restore_served_root();
    // The descriptor names the assembly of the chain the device serves.
    let descriptor = fs::read(
        node.run_dir_of(id)
            .join(agentrun_chains::device_descriptor_name(drive)),
    )
    .unwrap();
    let descriptor = agentrun_cow::DeviceDescriptor::decode(&descriptor).unwrap();
    assert_eq!(
        &descriptor.content,
        DiskChainDocument::decode(&document)
            .unwrap()
            .assembly_digest()
            .as_bytes()
    );
    write_writer(&node, id, drive, 300, 1);
    let first = mutation();
    node.engine().checkpoint_rootfs(id, first).unwrap();
    assert!(node.host.calls().contains(&"cut_root"));

    // The hold keeps the chain's document and the device's record: no lease of the device.
    let row = captured(&node, first.operation_id);
    let Some(HeldBase::Chain { document: name, .. }) = &row.capture.base else {
        panic!("a chain base: {:?}", row.capture.base);
    };
    let hold = held(&node, first.operation_id);
    assert_eq!(fs::read(hold.join(name)).unwrap(), document);
    let record = fs::read(hold.join(agentrun_chains::device_descriptor_name(drive))).unwrap();
    let record = agentrun_cow::DeviceRecord::decode(&record).unwrap();
    assert_eq!(record.content, descriptor.content);

    let origin = Origin::new(&node.dir.path().join("origin"));
    let report = node.engine().maintain(Some(&origin));
    assert_eq!(report.exported, 1, "{report:?}");
    assert_eq!(report.stored, 1, "{report:?}");
    assert_head_over(&node, id, &document, &origin);
}

#[test]
fn a_served_root_whose_chain_the_node_was_not_told_is_refused_untouched() {
    let node = FakeNode::served();
    let (id, _, _) = node.restore_served_root();
    fs::remove_dir_all(node.settings.data_dir.join(CHAIN_DOCUMENTS)).unwrap();
    let attempt = mutation();
    let error = node.engine().checkpoint_rootfs(id, attempt).unwrap_err();
    assert!(
        matches!(error, crate::EngineError::Unsupported { .. }),
        "{error:?}"
    );
    assert!(!node.host.calls().contains(&"cut_root"));
    assert!(node.guest.script.lock().freezes.is_empty());
    let planned = node
        .engine()
        .store()
        .node()
        .read(|view| view.rootfs_cut(&attempt.operation_id))
        .unwrap();
    assert!(planned.is_none(), "no capture is planned");
}

#[test]
fn an_aged_entry_whose_layer_an_owner_names_serves_the_next_publication() {
    let node = guarded_node();
    let engine = node.engine();
    let store = engine.publication_store().unwrap();
    let images = tempfile::tempdir().unwrap();
    let image = images.path().join("image");
    fs::write(&image, vec![6; 8192]).unwrap();
    let layer = agentrun_publication::disk::image_layer(
        &store,
        &image,
        Default::default(),
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    crate::entry::held::keep_entry(
        &crate::entry::held::imports_dir(&node.settings.data_dir).join("m.entry"),
        ObjectDigest::from_bytes([8; 32]),
        &[content(&layer.name)],
    );
    let entries = || agentrun_publication::disk::cache_entries(&store).unwrap();
    let aged = std::time::SystemTime::now() - 2 * super::CACHE_KEPT;
    fs::File::options()
        .write(true)
        .open(&entries()[0].path)
        .unwrap()
        .set_modified(aged)
        .unwrap();
    assert_eq!(engine.maintain(None).retired, 0);
    // It stands, as one used now: no pass looks at its owners again before its hour is over.
    let kept = entries();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].used > aged + super::CACHE_KEPT);
    node.clock.advance(5_000);
    assert_eq!(engine.maintain(None).retired, 0);
    assert!(store.holds(&layer.name, layer.encoded_size));
}

#[test]
fn what_a_dead_encode_left_half_made_goes_after_a_day() {
    let node = guarded_node();
    let engine = node.engine();
    let store = engine.publication_store().unwrap();
    let left = |name: &str, age: Duration| {
        let path = store.objects().join(".staging").join(name);
        fs::write(&path, b"half").unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - age)
            .unwrap();
        path
    };
    let old = left("memory.1.partial", super::HALF_MADE_KEPT);
    let young = left("memory.2.partial", super::HALF_MADE_KEPT / 24);
    engine.maintain(None);
    assert!(!old.exists());
    assert!(young.exists());
}
