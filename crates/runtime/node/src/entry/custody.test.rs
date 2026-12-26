#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, OperationId};
use agentrun_node_channel::records::peer::{IMPORT_CANCELLED, ImportLimits, NamedPeer, PeerImport};
use agentrun_node_store::NodeState;

use super::*;
use crate::testing::{FakeNode, mutation, sandbox};

fn object(n: u8) -> ObjectDigest {
    ObjectDigest::from_bytes([n; 32])
}

fn content(n: u8) -> String {
    ObjectName::Content(object(n)).to_string()
}

fn imports_root(node: &FakeNode) -> PathBuf {
    node.settings.peer_imports.clone().unwrap()
}

/// A node that keeps its imports under `imports/` and whose peer brings objects 1 and 2.
fn importing_node() -> FakeNode {
    let node = FakeNode::local_with(|settings| {
        settings.peer_imports = Some(settings.data_dir.join("imports"));
    });
    *node.remote.import_into.lock() = node.settings.peer_imports.clone();
    *node.remote.import_objects.lock() = Some(BTreeMap::from([
        (content(1), b"one".to_vec()),
        (content(2), b"two".to_vec()),
    ]));
    node
}

fn import_of(node: &FakeNode, artifact: ArtifactId) -> PeerImport {
    PeerImport {
        attempt: OperationId::new_create(),
        holder: node.engine().core.import_holder(),
        artifact,
        manifest: ContentDigest::from_bytes([9; 32]),
        root: object(7),
        source: NamedPeer {
            endpoint: "ab".repeat(32),
            instance: "peer-1".to_owned(),
            addresses: vec!["127.0.0.1:7000".parse().unwrap()],
        },
        sole_source: false,
        limits: ImportLimits {
            objects: 16,
            bytes: 1 << 20,
            document_bytes: 1 << 20,
            depth: 4,
        },
        deadline_unix_millis: u64::MAX,
    }
}

fn row(node: &FakeNode, attempt: OperationId) -> (CustodyPhase, CustodyRecord, CustodyRow) {
    let row = node
        .engine()
        .core
        .store
        .node()
        .read(|view| view.custody(&attempt.to_string()))
        .unwrap()
        .unwrap();
    let record = row.body.decode(TABLE).unwrap();
    (CustodyPhase::parse(&row.phase).unwrap(), record, row)
}

fn published(node: &FakeNode) -> PathBuf {
    node.settings.data_dir.join("published")
}

fn checkpoint(node: &FakeNode) -> ArtifactId {
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    let paused = node
        .engine()
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    assert_eq!(paused.state(), NodeState::Paused);
    paused.checkpoint().unwrap()
}

#[test]
fn an_import_is_held_in_custody_and_released_deleted_when_no_checkpoint_adopts_it() {
    let node = importing_node();
    let engine = node.engine();
    let import = import_of(&node, ArtifactId::new_v7(false, sandbox().tenant()));
    engine.import_from_peer(&import).unwrap();

    let (phase, record, _) = row(&node, import.attempt);
    assert_eq!(phase, CustodyPhase::Held);
    let linked: BTreeSet<String> = record.linked.iter().cloned().collect();
    assert_eq!(
        linked,
        BTreeSet::from([
            format!("objects/{}", content(1)),
            format!("objects/{}", content(2)),
            format!("roots/{}", object(7)),
        ])
    );
    assert!(published(&node).join("objects").join(content(1)).is_file());
    assert!(
        published(&node)
            .join("roots")
            .join(object(7).to_string())
            .is_file()
    );
    let manifest = ObjectDigest::from_bytes([9; 32]);
    assert_eq!(engine.core.held.manifests(), vec![manifest]);

    // Young, it is left alone.
    node.clock.advance(300_000);
    assert_eq!(engine.reconcile_custody(), CustodyReport::default());

    // Past its bound, unadopted: what it alone linked goes, and the held index forgets it.
    node.clock.advance(301_000);
    let report = engine.reconcile_custody();
    assert_eq!(report.deleted, 1, "{report:?}");
    let (phase, record, row_now) = row(&node, import.attempt);
    assert_eq!(phase, CustodyPhase::Released);
    assert_eq!(record.settlement, Some(Settlement::Deleted));
    assert!(row_now.released_at_ms.is_some());
    assert!(!published(&node).join("objects").join(content(1)).exists());
    assert!(
        !published(&node)
            .join("roots")
            .join(object(7).to_string())
            .exists()
    );
    assert!(engine.core.held.manifests().is_empty());
    assert!(
        !crate::entry::held::imports_dir(&node.settings.data_dir)
            .join(format!("{manifest}.entry"))
            .exists()
    );
    assert!(!attempt_dir(&imports_root(&node), import.attempt).exists());

    // A released row is kept for the terminal retention, then dropped.
    assert_eq!(engine.reconcile_custody(), CustodyReport::default());
    node.clock
        .advance(i64::try_from(node.settings.terminal_retention.as_millis()).unwrap() + 1);
    assert_eq!(engine.reconcile_custody().dropped, 1);
    assert!(
        engine
            .core
            .store
            .node()
            .read(|view| view.custody(&import.attempt.to_string()))
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_closure_an_import_holds_needs_no_second_import_while_it_is_kept() {
    let node = importing_node();
    let engine = node.engine();
    let import = import_of(&node, ArtifactId::new_v7(false, sandbox().tenant()));
    let holds = |artifact, manifest, root| engine.holds_import(&artifact, &manifest, &root);
    assert!(!holds(import.artifact, import.manifest, import.root).unwrap());
    engine.import_from_peer(&import).unwrap();

    assert!(holds(import.artifact, import.manifest, import.root).unwrap());
    // Another closure, another root and another artifact are not what it holds.
    let other = ArtifactId::new_v7(false, sandbox().tenant());
    assert!(!holds(other, import.manifest, import.root).unwrap());
    let manifest = ContentDigest::from_bytes([8; 32]);
    assert!(!holds(import.artifact, manifest, import.root).unwrap());
    assert!(!holds(import.artifact, import.manifest, object(6)).unwrap());

    // Near its bound the sweep may take it under the restore: it is imported again.
    node.clock.advance(301_000);
    assert!(!holds(import.artifact, import.manifest, import.root).unwrap());

    // An import that failed holds nothing.
    *node.remote.import_objects.lock() = None;
    let failed = import_of(&node, other);
    engine.import_from_peer(&failed).unwrap_err();
    assert!(!holds(other, failed.manifest, failed.root).unwrap());
}

#[test]
fn a_held_import_whose_checkpoint_has_a_row_is_adopted_and_keeps_its_files() {
    let node = importing_node();
    let engine = node.engine();
    let artifact = checkpoint(&node);
    let import = import_of(&node, artifact);
    engine.import_from_peer(&import).unwrap();

    let report = engine.reconcile_custody();
    assert_eq!(report.adopted, 1, "{report:?}");
    let (phase, record, _) = row(&node, import.attempt);
    assert_eq!(phase, CustodyPhase::Released);
    assert_eq!(
        record.settlement,
        Some(Settlement::Adopted { owner: artifact })
    );
    assert!(published(&node).join("objects").join(content(1)).is_file());
    assert_eq!(engine.core.held.manifests().len(), 1);
    assert!(!attempt_dir(&imports_root(&node), import.attempt).exists());
}

#[test]
fn a_failed_import_is_cancelled_and_released_abandoned_keeping_its_marker() {
    let node = importing_node();
    let engine = node.engine();
    *node.remote.import_objects.lock() = None;
    let import = import_of(&node, ArtifactId::new_v7(false, sandbox().tenant()));
    engine.import_from_peer(&import).unwrap_err();

    assert_eq!(*node.remote.import_cancels.lock(), vec![import.attempt]);
    let (phase, record, _) = row(&node, import.attempt);
    assert_eq!(phase, CustodyPhase::Released);
    assert_eq!(record.settlement, Some(Settlement::Abandoned));
    // The marker stays with the row, so no late request of the attempt runs.
    let dir = attempt_dir(&imports_root(&node), import.attempt);
    let left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, vec![std::ffi::OsString::from(IMPORT_CANCELLED)]);

    node.clock
        .advance(i64::try_from(node.settings.terminal_retention.as_millis()).unwrap() + 1);
    assert_eq!(engine.reconcile_custody().dropped, 1);
    assert!(!dir.exists());
}

#[test]
fn a_cancel_the_writer_refuses_is_the_sweeps_once_the_import_is_stale() {
    let node = importing_node();
    let engine = node.engine();
    *node.remote.import_objects.lock() = None;
    node.remote.cancels_busy.store(true, Ordering::SeqCst);
    let import = import_of(&node, ArtifactId::new_v7(false, sandbox().tenant()));
    engine.import_from_peer(&import).unwrap_err();
    assert_eq!(row(&node, import.attempt).0, CustodyPhase::Cancelling);

    node.clock.advance(600_000);
    assert_eq!(engine.reconcile_custody(), CustodyReport::default());

    node.clock
        .advance(i64::try_from(STALE_IMPORT.as_millis()).unwrap());
    let report = engine.reconcile_custody();
    assert_eq!(report.failed, 1, "the writer is still busy: {report:?}");
    assert_eq!(row(&node, import.attempt).0, CustodyPhase::Cancelling);

    node.remote.cancels_busy.store(false, Ordering::SeqCst);
    let report = engine.reconcile_custody();
    assert_eq!((report.cancelled, report.abandoned), (1, 1), "{report:?}");
    assert_eq!(row(&node, import.attempt).0, CustodyPhase::Released);
}

#[test]
fn a_row_of_another_incarnation_is_left_alone() {
    let node = importing_node();
    let engine = node.engine();
    let attempt = OperationId::new_create();
    let record = CustodyRecord {
        artifact: ArtifactId::new_v7(false, sandbox().tenant()),
        manifest: ContentDigest::from_bytes([9; 32]),
        root: object(7),
        holder: "node1/00000000-0000-0000-0000-000000000000".to_owned(),
        linked: Vec::new(),
        settlement: None,
    };
    engine
        .core
        .journal_custody(attempt, CustodyPhase::Held, &record)
        .unwrap();
    node.clock
        .advance(i64::try_from(STALE_IMPORT.as_millis()).unwrap() + 1);
    assert_eq!(engine.reconcile_custody(), CustodyReport::default());
    assert_eq!(row(&node, attempt).0, CustodyPhase::Held);
}

#[test]
fn a_release_waits_while_a_maintenance_job_runs() {
    let node = importing_node();
    let engine = node.engine();
    let import = import_of(&node, ArtifactId::new_v7(false, sandbox().tenant()));
    engine.import_from_peer(&import).unwrap();
    let (_, record, _) = row(&node, import.attempt);
    let charge = engine
        .core
        .ledger
        .background(&node.settings.data_dir, &crate::ledger::Need::default())
        .unwrap();
    let error = engine
        .core
        .release_custody(import.attempt, record.clone(), Settlement::Deleted)
        .unwrap_err();
    assert!(error.to_string().contains("maintenance job"), "{error}");
    assert_eq!(row(&node, import.attempt).0, CustodyPhase::Releasing);
    assert!(published(&node).join("objects").join(content(1)).is_file());
    drop(charge);
    engine
        .core
        .release_custody(import.attempt, record, Settlement::Deleted)
        .unwrap();
    assert!(!published(&node).join("objects").join(content(1)).exists());
}

// ---- the files a release takes

struct Store {
    _dir: tempfile::TempDir,
    published: PathBuf,
    attempts: PathBuf,
}

fn store() -> Store {
    let dir = tempfile::tempdir().unwrap();
    let published = dir.path().join("published");
    let attempts = dir.path().join("attempts");
    std::fs::create_dir_all(published.join("objects")).unwrap();
    std::fs::create_dir_all(published.join("roots")).unwrap();
    Store {
        published,
        attempts,
        _dir: dir,
    }
}

/// An attempt holding `objects` (by number) and a root `root`.
fn attempt(store: &Store, name: &str, objects: &[u8]) -> PathBuf {
    let dir = store.attempts.join(name);
    std::fs::create_dir_all(dir.join("objects")).unwrap();
    for n in objects {
        std::fs::write(dir.join("objects").join(content(*n)), [*n]).unwrap();
    }
    std::fs::write(dir.join("root"), b"root").unwrap();
    dir
}

fn install(store: &Store, dir: &Path, linked: &[String]) {
    for name in linked {
        let from = attempt_file(dir, name).unwrap();
        std::fs::hard_link(from, store.published.join(name)).unwrap();
    }
}

#[test]
fn what_an_install_would_link_is_only_what_the_store_lacks() {
    let store = store();
    let dir = attempt(&store, "a", &[1, 2]);
    std::fs::create_dir_all(dir.join("documents")).unwrap();
    std::fs::write(dir.join("documents").join(hex(&object(3))), b"doc").unwrap();
    std::fs::write(store.published.join("objects").join(content(2)), b"2").unwrap();
    let linked = to_link(&dir, &store.published, &object(7));
    assert_eq!(
        linked,
        vec![
            format!("objects/{}", content(1)),
            format!("objects/{}", content(3)),
            format!("roots/{}", object(7)),
        ]
    );
    // A chain document stands for its content name.
    assert_eq!(
        attempt_file(&dir, &format!("objects/{}", content(3))),
        Some(dir.join("documents").join(hex(&object(3))))
    );
}

#[test]
fn a_release_takes_only_its_own_inodes_and_passes_one_another_import_holds() {
    let store = store();
    let ours = attempt(&store, "a", &[1, 2, 3, 4]);
    let linked = to_link(&ours, &store.published, &object(7));
    install(&store, &ours, &linked);
    // Object 2 was replaced by another file; object 3 is a publication's; object 4 another
    // import holds as the same inode.
    let two = store.published.join("objects").join(content(2));
    std::fs::remove_file(&two).unwrap();
    std::fs::write(&two, b"another").unwrap();
    let mut kept = Owners::default();
    kept.extend([format!("objects/{}", content(3))]);
    let theirs = store.attempts.join("b");
    std::fs::create_dir_all(theirs.join("objects")).unwrap();
    std::fs::hard_link(
        ours.join("objects").join(content(4)),
        theirs.join("objects").join(content(4)),
    )
    .unwrap();
    let others = vec![OtherImport {
        attempt: "b".to_owned(),
        dir: theirs,
    }];
    // Object 1 is also in a hydration directory: removed here, not gone.
    let hydration = tempfile::tempdir().unwrap();
    std::fs::write(hydration.path().join(content(1)), [1]).unwrap();

    let taken = take_linked(
        &store.published,
        &ours,
        &linked,
        &kept,
        &others,
        &[hydration.path().to_path_buf()],
    );
    assert_eq!(
        taken.removed,
        vec![
            format!("objects/{}", content(1)),
            format!("roots/{}", object(7))
        ]
    );
    assert!(taken.gone.is_empty());
    assert_eq!(
        taken.passed,
        vec![("b".to_owned(), format!("objects/{}", content(4)))]
    );
    assert!(two.is_file());
    assert!(store.published.join("objects").join(content(3)).is_file());
    assert!(store.published.join("objects").join(content(4)).is_file());

    // With no hydration copy, a removed object is gone for good.
    let other = attempt(&store, "c", &[5]);
    let linked = to_link(&other, &store.published, &object(8));
    install(&store, &other, &linked);
    let taken = take_linked(
        &store.published,
        &other,
        &linked,
        &Owners::default(),
        &[],
        &[],
    );
    assert_eq!(taken.gone, vec![object(5)]);
}

#[test]
fn clearing_an_attempt_keeps_only_its_cancel_marker() {
    let store = store();
    let plain = attempt(&store, "a", &[1]);
    clear_attempt(&plain).unwrap();
    assert!(!plain.exists());
    clear_attempt(&plain).unwrap();

    let marked = attempt(&store, "b", &[1]);
    std::fs::write(marked.join(IMPORT_CANCELLED), b"").unwrap();
    clear_attempt(&marked).unwrap();
    let left: Vec<_> = std::fs::read_dir(&marked)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, vec![std::ffi::OsString::from(IMPORT_CANCELLED)]);
}

#[test]
fn a_phase_reads_back_from_its_text() {
    for phase in CustodyPhase::ALL {
        assert_eq!(CustodyPhase::parse(phase.as_str()), Some(phase));
    }
    assert_eq!(CustodyPhase::parse("lost"), None);
}
