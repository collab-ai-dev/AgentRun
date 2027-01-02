use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_domain::VersionRules;
use agentrun_error::{ErrorExt, HttpStatus};
use agentrun_identity::{SandboxId, SemanticDigest};
use agentrun_mounts::Declaration;
use agentrun_node_store::NodeState;

use super::*;
use crate::testing::{FakeNode, GuestStep, live_mounts, mounted, mutation, sandbox, scratch_disk};
use crate::{EngineError, PauseRequest};

const BLOCK: u64 = 4096;

pub(crate) fn versioned(name: &str) -> Declaration {
    let mut fields = scratch_disk(name).fields().clone();
    let agentrun_mounts::Source::Ephemeral(spec) = &mut fields.source else {
        unreachable!("a scratch disk")
    };
    spec.keeps_versions = true;
    Declaration::new(fields).unwrap()
}

/// A node whose scratch disks are real chains, and a running sandbox whose disk `work` keeps
/// versions by `rules`.
fn node_with(rules: Option<VersionRules>) -> (tempfile::TempDir, FakeNode, SandboxId) {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::local_with_mounts(adapter as _);
    let id = sandbox();
    let mut options = mounted(vec![versioned("work")]);
    options.disk_versions = rules.map(|rules| agentrun_domain::DiskVersionsSpec {
        root: false,
        root_from_version: None,
        rules,
    });
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    (dir, node, id)
}

fn running() -> (tempfile::TempDir, FakeNode, SandboxId) {
    node_with(None)
}

pub(crate) fn take(mutation: crate::Mutation) -> TakeVersion {
    TakeVersion {
        mutation,
        labels: BTreeMap::new(),
        keep: false,
        durable: false,
        expires_after_secs: None,
        root: false,
    }
}

/// Waits until every compaction that the calls so far asked for is over. A turn holds its store,
/// and for moments the lock of the sandbox: a pass that asks for either once goes past it.
pub(crate) fn wait_for_compactions(node: &FakeNode) {
    let until = Instant::now() + Duration::from_secs(60);
    while !node.engine().core.compactions.rests() {
        assert!(Instant::now() < until, "the compactions do not end");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The guest writes one block of `byte` at `block` of its data disk.
pub(crate) fn guest_writes(node: &FakeNode, id: SandboxId, block: u64, byte: u8) {
    guest_writes_to(node, id, Disk::Data, block, byte);
}

/// The guest writes one block of `byte` at `block` of its disk `disk`.
fn guest_writes_to(node: &FakeNode, id: SandboxId, disk: Disk, block: u64, byte: u8) {
    let core = &node.engine().core;
    let disk = core.running_disk_of(id, disk).unwrap();
    // A VMM's engine has the files below its writer open; one that is opened here for a write
    // looks them up by the index of the writer's parent, while no compaction exchanges them.
    let _lock = core.lock(id, Access::Mutate).unwrap();
    agentrun_chains::capture::ensure_parent_index(&disk.drive).unwrap();
    let mut engine =
        agentrun_cow::CowEngine::open(disk.drive.link(), agentrun_cow::EngineOptions::default())
            .unwrap();
    engine
        .write(block * BLOCK, &vec![byte; BLOCK as usize])
        .unwrap();
}

/// The first byte of `block` as the version `version` reads it.
pub(crate) fn version_reads(node: &FakeNode, version: &VersionView, block: u64) -> u8 {
    version_reads_of(node, version, Disk::Data, block)
}

/// The first byte of `block` of the disk `disk` as the version `version` reads it.
fn version_reads_of(node: &FakeNode, version: &VersionView, disk: Disk, block: u64) -> u8 {
    let store = node.engine().store_of_version(version.id).unwrap();
    let store = store.lock();
    let head = &store.version(version.id).unwrap().cuts[&disk].head;
    let chain = agentrun_chains::DiskChain::from_head(store.dir().path(), head).unwrap();
    let base = store.dir().file(&disk.base_name());
    let reader = agentrun_chains::ChainReader::open(&chain, &base).unwrap();
    let mut bytes = vec![0u8; BLOCK as usize];
    reader.read(block * BLOCK, &mut bytes).unwrap();
    bytes[0]
}

fn write_backs(node: &FakeNode) -> usize {
    node.guest.script.lock().write_backs.len()
}

fn open_rows(node: &FakeNode, id: SandboxId) -> usize {
    let core = &node.engine().core;
    (core.store.shard_for(&id).journal().in_flight().unwrap())
        .iter()
        .filter(|entry| entry.record.sandbox_id == id)
        .count()
}

pub(crate) fn pause() -> PauseRequest {
    PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    }
}

#[test]
fn a_version_holds_what_the_guest_wrote_before_it_and_nothing_after() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    guest_writes(&node, id, 3, 7);
    let first = engine.take_disk_version(id, take(mutation())).unwrap();
    assert_eq!(first.sequence, 0);
    assert_eq!(first.durability, "local");
    assert_eq!(first.data_disk_bytes, Some(1 << 30));
    assert_eq!(first.root_disk_bytes, None);
    assert_eq!(first.id.sandbox(), id);
    // The guest was asked for the disk by its mount's name, once, and runs on.
    assert_eq!(write_backs(&node), 1);
    assert_eq!(node.guest.script.lock().write_backs[0].2, "work");
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    assert_eq!(open_rows(&node, id), 0);

    guest_writes(&node, id, 3, 9);
    let second = engine.take_disk_version(id, take(mutation())).unwrap();
    assert_eq!(second.sequence, 1);
    assert_ne!(second.id, first.id);
    assert_eq!(version_reads(&node, &first, 3), 7);
    assert_eq!(version_reads(&node, &second, 3), 9);
    // The guest's disk is the newest content, over both cuts.
    guest_writes(&node, id, 3, 11);
    assert_eq!(version_reads(&node, &second, 3), 9);

    let page = engine.disk_versions(id, None, 100).unwrap();
    let listed: Vec<_> = page.versions.iter().map(|version| version.id).collect();
    assert_eq!(listed, [first.id, second.id]);
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.rules, VersionRules::default());
}

#[test]
fn the_same_key_answers_the_same_version_and_another_request_under_it_is_a_conflict() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    let key = mutation();
    let first = engine.take_disk_version(id, take(key)).unwrap();
    // A write in between: the repeat cuts nothing and asks the guest nothing.
    guest_writes(&node, id, 1, 5);
    let again = engine.take_disk_version(id, take(key)).unwrap();
    assert_eq!(again, first);
    assert_eq!(write_backs(&node), 1);
    assert_eq!(
        engine.disk_versions(id, None, 100).unwrap().versions.len(),
        1
    );

    // The same key with one more label: a conflict, and nothing was cut.
    let mut other = take(key);
    other.labels.insert("step".to_owned(), "2".to_owned());
    other.mutation.digest = SemanticDigest::of_bytes(b"another request");
    let error = engine.take_disk_version(id, other).unwrap_err();
    assert!(
        matches!(error, EngineError::IdempotencyConflict { .. }),
        "{error:?}"
    );
    assert_eq!(write_backs(&node), 1);
    assert_eq!(
        engine.disk_versions(id, None, 100).unwrap().versions.len(),
        1
    );

    // The answer was lost and the sandbox ended: the key still answers the version.
    engine.kill(id, mutation()).unwrap();
    assert_eq!(engine.take_disk_version(id, take(key)).unwrap(), first);
}

#[test]
fn a_guest_that_is_late_or_refuses_leaves_nothing_cut_and_the_key_free() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    let key = mutation();
    let cuts = |node: &FakeNode| {
        (node.host.calls().iter())
            .filter(|call| **call == "cut_disks")
            .count()
    };
    // Too slow: 503, the same key again.
    node.guest
        .script
        .lock()
        .write_back_answers
        .push_back("late");
    let late = engine.take_disk_version(id, take(key)).unwrap_err();
    assert!(late.is_retryable(), "{late:?}");
    assert_eq!(late.http_status(), HttpStatus::SERVICE_UNAVAILABLE);
    // The guest refuses, or its agent is too old: a retry cures neither.
    for answer in ["refused", "old"] {
        node.guest
            .script
            .lock()
            .write_back_answers
            .push_back(answer);
        let refused = engine.take_disk_version(id, take(mutation())).unwrap_err();
        assert!(!refused.is_retryable(), "{refused:?}");
        assert_eq!(refused.http_status(), HttpStatus::CONFLICT, "{refused}");
    }
    assert_eq!(cuts(&node), 0);
    assert_eq!(open_rows(&node, id), 0);
    assert!(
        engine
            .disk_versions(id, None, 100)
            .unwrap()
            .versions
            .is_empty()
    );
    // The key of the late take is free: the same key takes the version now.
    let taken = engine.take_disk_version(id, take(key)).unwrap();
    assert_eq!(taken.sequence, 0);
    assert_eq!(cuts(&node), 1);
}

#[test]
fn a_sandbox_that_changed_while_its_guest_wrote_back_is_not_cut() {
    let (_dir, node, id) = running();
    let engine = node.engine().clone();
    // A pause in the middle of the write-back: the VM that answered is not the one to cut.
    let pausing = engine.clone();
    node.guest.script.lock().during_write_back = Some(GuestStep(Arc::new(move || {
        pausing.pause(id, pause()).unwrap();
    })));
    let error = engine.take_disk_version(id, take(mutation())).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::CONFLICT, "{error}");
    node.guest.script.lock().during_write_back = None;
    assert_eq!(open_rows(&node, id), 0);
    // While it is paused a take is a conflict, and the list works.
    let paused = engine.take_disk_version(id, take(mutation())).unwrap_err();
    assert_eq!(paused.http_status(), HttpStatus::CONFLICT, "{paused}");
    assert!(paused.to_string().contains("paused"), "{paused}");
    assert!(
        engine
            .disk_versions(id, None, 100)
            .unwrap()
            .versions
            .is_empty()
    );

    // Another take of the same sandbox while one runs is refused at once.
    let (_dir, node, id) = running();
    let engine = node.engine().clone();
    let second = engine.clone();
    let refused = Arc::new(parking_lot::Mutex::new(None));
    let seen = Arc::clone(&refused);
    node.guest.script.lock().during_write_back = Some(GuestStep(Arc::new(move || {
        *seen.lock() = second.take_disk_version(id, take(mutation())).err();
    })));
    engine.take_disk_version(id, take(mutation())).unwrap();
    let refused = refused.lock().take().unwrap();
    assert!(refused.is_retryable(), "{refused:?}");
    assert!(
        refused.to_string().contains("take this one again"),
        "{refused}"
    );
    assert_eq!(engine.take_turns().running(), 0);
}

#[test]
fn a_sandbox_without_such_a_disk_keeps_no_versions() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::local_with_mounts(adapter as _);
    let id = sandbox();
    node.engine()
        .create_with_options(node.boot_request(id), mounted(vec![scratch_disk("cache")]))
        .unwrap();
    let error = node
        .engine()
        .take_disk_version(id, take(mutation()))
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::CONFLICT, "{error}");
    assert!(!error.is_retryable());
    assert_eq!(write_backs(&node), 0);
    // Its list is an empty page.
    let page = node.engine().disk_versions(id, None, 100).unwrap();
    assert!(page.versions.is_empty());
    // A sandbox that is not here is another answer than a version that is not here.
    let absent = node
        .engine()
        .take_disk_version(sandbox(), take(mutation()))
        .unwrap_err();
    assert_eq!(absent.http_status(), HttpStatus::NOT_FOUND, "{absent}");
    assert!(matches!(absent, EngineError::NotFound { .. }), "{absent:?}");
}

#[test]
fn a_list_goes_on_by_the_sequence_number_through_deletes_and_takes() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    let mut taken = Vec::new();
    for _ in 0..7 {
        taken.push(engine.take_disk_version(id, take(mutation())).unwrap());
    }
    let first = engine.disk_versions(id, None, 3).unwrap();
    assert_eq!(first.versions.len(), 3);
    assert_eq!(first.next_cursor, Some(2));
    // Between the pages: the version that the cursor names goes, one after it goes, and one
    // is taken.
    engine
        .delete_disk_version(id, taken[2].id, mutation())
        .unwrap();
    engine
        .delete_disk_version(id, taken[4].id, mutation())
        .unwrap();
    let eighth = engine.take_disk_version(id, take(mutation())).unwrap();
    assert_eq!(eighth.sequence, 7);
    let second = engine.disk_versions(id, first.next_cursor, 3).unwrap();
    let sequences: Vec<u64> = second.versions.iter().map(|v| v.sequence).collect();
    assert_eq!(sequences, [3, 5, 6]);
    let third = engine.disk_versions(id, second.next_cursor, 3).unwrap();
    let sequences: Vec<u64> = third.versions.iter().map(|v| v.sequence).collect();
    assert_eq!(sequences, [7]);
    assert_eq!(third.next_cursor, None);
    // A page that ends with the last version names no next one.
    let exact = engine.disk_versions(id, Some(5), 2).unwrap();
    assert_eq!(exact.versions.len(), 2);
    assert_eq!(exact.next_cursor, None);
}

#[test]
fn an_amend_adds_labels_and_a_delete_drops_whatever_holds() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    let mut first = take(mutation());
    first.labels.insert("step".to_owned(), "1".to_owned());
    first.keep = true;
    let version = engine.take_disk_version(id, first).unwrap();
    assert!(version.keep);

    let amend = |labels: &[(&str, &str)], keep, expires_after_secs| AmendVersion {
        mutation: mutation(),
        labels: labels
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        keep,
        durable: None,
        expires_after_secs,
    };
    // Labels are added, and the same amend under one key gives one new time.
    let change = amend(&[("who", "agent")], None, Some(60));
    let amended = engine
        .amend_disk_version(id, version.id, change.clone())
        .unwrap();
    assert_eq!(amended.labels.len(), 2);
    assert_eq!(amended.labels["step"], "1");
    let end = amended.expires_at_ms.unwrap();
    node.clock.advance(5_000);
    let again = engine.amend_disk_version(id, version.id, change).unwrap();
    assert_eq!(again.expires_at_ms, Some(end));
    // 0 takes the time away; absent changes nothing.
    let kept = engine
        .amend_disk_version(id, version.id, amend(&[], Some(false), None))
        .unwrap();
    assert_eq!(kept.expires_at_ms, Some(end));
    assert!(!kept.keep);
    let cleared = engine
        .amend_disk_version(id, version.id, amend(&[], None, Some(0)))
        .unwrap();
    assert_eq!(cleared.expires_at_ms, None);
    // The bound of the labels is on the union.
    let many: Vec<(String, String)> = (0..15).map(|i| (format!("l{i}"), "v".to_owned())).collect();
    let many: Vec<(&str, &str)> = many.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
    let error = engine
        .amend_disk_version(id, version.id, amend(&many, None, None))
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");
    // durable: false is no way to end a durable version.
    let mut undo = amend(&[], None, None);
    undo.durable = Some(false);
    let error = engine.amend_disk_version(id, version.id, undo).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");

    // A delete drops a kept version, answers it as it was last, and answers its key again.
    let kept = engine
        .amend_disk_version(id, version.id, amend(&[], Some(true), None))
        .unwrap();
    let key = mutation();
    let deleted = engine.delete_disk_version(id, version.id, key).unwrap();
    assert_eq!(deleted, kept);
    assert_eq!(
        engine.delete_disk_version(id, version.id, key).unwrap(),
        kept
    );
    assert!(
        engine
            .disk_versions(id, None, 100)
            .unwrap()
            .versions
            .is_empty()
    );
    // After it the version is not there, for every call and with a code of its own.
    for error in [
        engine
            .delete_disk_version(id, version.id, mutation())
            .unwrap_err(),
        engine
            .amend_disk_version(id, version.id, amend(&[], Some(true), None))
            .unwrap_err(),
    ] {
        assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");
        assert!(
            matches!(
                error,
                EngineError::DiskVersions {
                    code: agentrun_error::InternalCode::DiskVersionNotFound,
                    ..
                }
            ),
            "{error:?}"
        );
    }
    // The version of another sandbox is not found under this one.
    let (_other_dir, other_node, other) = node_with(None);
    let theirs = other_node
        .engine()
        .take_disk_version(other, take(mutation()))
        .unwrap();
    let error = engine
        .delete_disk_version(id, theirs.id, mutation())
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");
}

#[test]
fn a_version_past_its_end_is_not_there_and_the_sweep_drops_it() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    let mut ends = take(mutation());
    ends.expires_after_secs = Some(30);
    ends.keep = true;
    let ending = engine.take_disk_version(id, ends).unwrap();
    let stays = engine.take_disk_version(id, take(mutation())).unwrap();
    node.clock.advance(30_000);
    // From its end time on it is not there, before any sweep, and keep does not save it.
    let listed = engine.disk_versions(id, None, 100).unwrap();
    assert_eq!(listed.versions.len(), 1);
    assert_eq!(listed.versions[0].id, stays.id);
    let late = AmendVersion {
        mutation: mutation(),
        labels: BTreeMap::new(),
        keep: None,
        durable: None,
        expires_after_secs: Some(600),
    };
    let error = engine.amend_disk_version(id, ending.id, late).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");
    engine.sweep_disk_versions();
    let store = engine.store_of_version(stays.id).unwrap();
    assert_eq!(store.lock().versions().len(), 1);
    // The number of the dropped version is not given again.
    drop(store);
    let next = engine.take_disk_version(id, take(mutation())).unwrap();
    assert_eq!(next.sequence, 2);
}

#[test]
fn new_rules_replace_the_old_ones_whole_and_their_space_is_admitted() {
    let (_dir, node, id) = node_with(Some(VersionRules {
        keep_last_count: Some(5),
        keep_last_secs: None,
        max_bytes: None,
    }));
    let engine = node.engine();
    for block in 0..4 {
        guest_writes(&node, id, block, 1);
        engine.take_disk_version(id, take(mutation())).unwrap();
    }
    let charged =
        |node: &FakeNode| crate::scratch_mib_of(&node.engine().core.row(&id).unwrap().record);
    // The disk of a GiB and, with no space named, a GiB for its versions.
    assert_eq!(charged(&node), 2 << 10);

    // A smaller count drops at once, after the answer.
    let two = VersionRules {
        keep_last_count: Some(2),
        keep_last_secs: None,
        max_bytes: Some(64 << 20),
    };
    let key = mutation();
    let page = engine.set_disk_version_rules(id, key, two, None).unwrap();
    assert_eq!(page.rules, two);
    engine.compact_store(id).unwrap();
    let listed = engine.disk_versions(id, None, 100).unwrap();
    let sequences: Vec<u64> = listed.versions.iter().map(|v| v.sequence).collect();
    assert_eq!(sequences, [2, 3]);
    assert_eq!(listed.rules, two);
    assert_eq!(charged(&node), (1 << 10) + 64);
    // The same key answers the same page and changes nothing.
    assert_eq!(
        engine.set_disk_version_rules(id, key, two, None).unwrap(),
        page
    );

    // A rule that is left out is gone, and the space left out is the default again.
    let none = VersionRules::default();
    engine
        .set_disk_version_rules(id, mutation(), none, None)
        .unwrap();
    assert_eq!(engine.disk_versions(id, None, 1).unwrap().rules, none);
    assert_eq!(charged(&node), 2 << 10);

    // Refused: a rule of 0, a space above the deployment's bound, and one above the node's
    // room. Each leaves the old rules and the old charge.
    let refused = |rules: VersionRules, bound: Option<u64>| {
        let error = engine
            .set_disk_version_rules(id, mutation(), rules, bound)
            .unwrap_err();
        assert_eq!(engine.disk_versions(id, None, 1).unwrap().rules, none);
        assert_eq!(charged(&node), 2 << 10);
        error
    };
    let zero = refused(
        VersionRules {
            keep_last_secs: Some(0),
            ..none
        },
        None,
    );
    assert_eq!(zero.http_status(), HttpStatus::BAD_REQUEST, "{zero}");
    let large = VersionRules {
        max_bytes: Some(3 << 30),
        ..none
    };
    let above = refused(large, Some(3 << 30));
    assert_eq!(above.http_status(), HttpStatus::BAD_REQUEST, "{above}");
    let huge = refused(
        VersionRules {
            max_bytes: Some(1 << 50),
            ..none
        },
        None,
    );
    assert!(huge.is_retryable(), "{huge:?}");
    assert_eq!(
        huge.http_status(),
        HttpStatus::SERVICE_UNAVAILABLE,
        "{huge}"
    );
    // Under the bound it is taken.
    engine
        .set_disk_version_rules(id, mutation(), large, Some(4 << 30))
        .unwrap();
    assert_eq!(charged(&node), 4 << 10);
    // The rules of a paused sandbox change too.
    engine.pause(id, pause()).unwrap();
    engine
        .set_disk_version_rules(id, mutation(), none, None)
        .unwrap();
    assert_eq!(engine.disk_versions(id, None, 1).unwrap().rules, none);
}

#[test]
fn the_versions_of_an_ended_sandbox_go_at_the_sweep() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    let version = engine.take_disk_version(id, take(mutation())).unwrap();
    let directory = engine
        .core
        .store_root(id)
        .unwrap()
        .path()
        .join("versions")
        .join(id.to_string());
    assert!(directory.is_dir());
    engine.sweep_disk_versions();
    assert!(directory.is_dir(), "a running sandbox keeps its versions");
    engine.kill(id, mutation()).unwrap();
    wait_for_compactions(&node);
    engine.sweep_disk_versions();
    assert!(!directory.exists());
    assert_eq!(engine.core.stores.open_count(), 0);
    let error = engine
        .delete_disk_version(id, version.id, mutation())
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");
}

/// A node, and a running sandbox whose disk `work` keeps versions, and its root too where
/// `root` says so.
pub(crate) fn node_with_root(root: bool) -> (tempfile::TempDir, FakeNode, SandboxId) {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::local_with_mounts(adapter as _);
    let id = sandbox();
    let mut options = mounted(vec![versioned("work")]);
    options.disk_versions = Some(both(root, None));
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    (dir, node, id)
}

fn both(root: bool, from: Option<DiskVersionId>) -> agentrun_domain::DiskVersionsSpec {
    agentrun_domain::DiskVersionsSpec {
        root,
        root_from_version: from,
        rules: VersionRules::default(),
    }
}

#[test]
fn a_row_says_what_its_sandbox_keeps_versions_of() {
    let kept = |node: &FakeNode, id: SandboxId| {
        let row = node.engine().core.row(&id).unwrap();
        // The row's mounts name no data disk: they are the live mounts alone.
        assert!(crate::entry::row_live_mounts(&row).is_none());
        let kept = crate::entry::row_kept_versions(&row).unwrap();
        (kept.data_disk, kept.root)
    };
    let (_dir, node, id) = running();
    assert_eq!(kept(&node, id), (true, false));
    let (_dir, node, id) = node_with_root(true);
    assert_eq!(kept(&node, id), (true, true));
    let alone = sandbox();
    let mut options = mounted(Vec::new());
    options.disk_versions = Some(both(true, None));
    node.engine()
        .create_with_options(node.boot_request(alone), options)
        .unwrap();
    assert_eq!(kept(&node, alone), (false, true));
    let plain = sandbox();
    node.engine().create(node.boot_request(plain)).unwrap();
    assert_eq!(kept(&node, plain), (false, false));
}

#[test]
fn one_version_holds_both_disks_and_a_clone_begins_with_both() {
    let (_dir, node, source) = node_with_root(true);
    let engine = node.engine();
    guest_writes_to(&node, source, Disk::Root, 2, 5);
    guest_writes_to(&node, source, Disk::Data, 2, 6);
    let mut asked = take(mutation());
    asked.root = true;
    let version = engine.take_disk_version(source, asked).unwrap();
    assert!(version.data_disk_bytes.is_some() && version.root_disk_bytes.is_some());
    let amend = AmendVersion {
        mutation: mutation(),
        labels: BTreeMap::new(),
        keep: None,
        durable: Some(true),
        expires_after_secs: None,
    };
    let error = engine
        .amend_disk_version(source, version.id, amend)
        .unwrap_err();
    assert!(error.to_string().contains("never durable"), "{error}");
    // What the source writes after the version is in neither disk of it.
    guest_writes_to(&node, source, Disk::Root, 2, 7);
    guest_writes_to(&node, source, Disk::Data, 2, 8);
    let reads = |version: &VersionView, block: u64| {
        [Disk::Root, Disk::Data].map(|disk| version_reads_of(&node, version, disk, block))
    };
    assert_eq!(reads(&version, 2), [5, 6]);

    let clone = sandbox();
    let mut options = mounted(vec![from_version(version.id, 1)]);
    options.disk_versions = Some(both(true, Some(version.id)));
    engine
        .create_with_options(node.boot_request(clone), options)
        .unwrap();
    guest_writes_to(&node, clone, Disk::Root, 3, 9);
    guest_writes_to(&node, clone, Disk::Data, 3, 10);
    let mut asked = take(mutation());
    asked.root = true;
    let of_clone = engine.take_disk_version(clone, asked).unwrap();
    assert_eq!(reads(&of_clone, 2), [5, 6]);
    assert_eq!(reads(&of_clone, 3), [9, 10]);

    // What the guest wrote over the images of its own template is a broken file system over
    // another's, or over another version of it.
    let core = &engine.core;
    let mut template = core
        .assembly
        .resolve_template(crate::testing::TEMPLATE)
        .unwrap();
    core.check_root_origin(clone, version.id, &template)
        .unwrap();
    for identity in [Some(serde_json::json!({ "root": "sha256:other" })), None] {
        template.identity = identity;
        let error = core
            .check_root_origin(clone, version.id, &template)
            .unwrap_err();
        assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");
        assert!(error.to_string().contains("another template"), "{error}");
    }
}

#[test]
fn a_guest_that_a_cut_of_two_disks_left_stopped_runs_again_at_the_next_start() {
    // Two disks of one moment hold a stop of the vCPUs, so a process that died inside the cut
    // left the guest stopped. A sandbox of one disk is never stopped for a cut.
    for (root, expected) in [(true, 1), (false, 0)] {
        let (_dir, mut node, id) = node_with_root(root);
        let before = node.host.calls().len();
        node.restart();
        let asked = node.host.calls().split_off(before);
        let resumed = asked.iter().filter(|call| **call == "unsuspend").count();
        assert_eq!(resumed, expected, "root {root}: {asked:?}");
        let row = node.engine().get(id).unwrap();
        assert_eq!(row.state(), NodeState::Running);
    }
}

#[test]
fn a_row_that_a_dead_process_left_open_is_settled_by_what_the_store_has() {
    let (_dir, mut node, id) = running();
    let recorded = node
        .engine()
        .take_disk_version(id, take(mutation()))
        .unwrap();
    // One process died after its record and before it closed its row; another one before
    // its record.
    let open = |version: DiskVersionId| {
        let key = mutation();
        let request = OperationRequest::DiskVersion {
            version: Some(version),
        };
        let draft = begin(key.operation_id, id, &request, Some(key.digest)).unwrap();
        node.engine()
            .core
            .journal(WriterUse::Step, &draft, None)
            .unwrap();
        key
    };
    let after = open(recorded.id);
    let before = open(DiskVersionId::new(id, Uuid::now_v7()));
    assert_eq!(open_rows(&node, id), 2);
    let taken = AtomicU64::new(0);
    node.restart();
    taken.fetch_add(1, Ordering::Relaxed);
    // Two open rows of one sandbox, and it is not quarantined: it runs.
    assert_eq!(open_rows(&node, id), 0);
    let engine = node.engine();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
    // The key of the recorded one answers it; the key of the other takes a new version, with
    // a new ID.
    assert_eq!(engine.take_disk_version(id, take(after)).unwrap(), recorded);
    let fresh = engine.take_disk_version(id, take(before)).unwrap();
    assert_ne!(fresh.id, recorded.id);
    assert_eq!(fresh.sequence, 1);
    assert_eq!(
        engine.disk_versions(id, None, 100).unwrap().versions.len(),
        2
    );
}

/// A mount `work` that begins as `version`, of `gib` GiB.
pub(crate) fn from_version(version: DiskVersionId, gib: u64) -> Declaration {
    let mut fields = scratch_disk("work").fields().clone();
    let agentrun_mounts::Source::Ephemeral(spec) = &mut fields.source else {
        unreachable!("a scratch disk")
    };
    spec.from_version = Some(version);
    spec.size_bytes = gib << 30;
    Declaration::new(fields).unwrap()
}

/// Starts `id` with a data disk that begins as `version`.
fn clone_as(node: &FakeNode, id: SandboxId, version: DiskVersionId, gib: u64) -> Result<()> {
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![from_version(version, gib)]),
        )
        .map(|_| ())
}

fn clone_of(node: &FakeNode, version: DiskVersionId) -> SandboxId {
    let id = sandbox();
    clone_as(node, id, version, 1).unwrap();
    id
}

/// How many names the holds and the run directories of the node have.
pub(crate) fn holds_and_runs(node: &FakeNode) -> (usize, usize) {
    let count = |dir: std::path::PathBuf| std::fs::read_dir(dir).map_or(0, |names| names.count());
    let core = &node.engine().core;
    (core.shards.roots())
        .map(|root| (count(root.holds()), count(root.vms())))
        .fold((0, 0), |sum, root| (sum.0 + root.0, sum.1 + root.1))
}

/// The inode of the index that the data disk of `id` opens the chain below its writer by.
fn index_inode(node: &FakeNode, id: SandboxId) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let running = node.engine().core.running_disk_of(id, Disk::Data).unwrap();
    let head = running.drive.chain().unwrap().head().unwrap().name.clone();
    let index = agentrun_chains::names::index_name(&head);
    std::fs::metadata(running.drive.vm().path().join(index))
        .unwrap()
        .ino()
}

/// Waits until the thread that a take started has built the index of the data disk of `id`.
fn wait_for_index(node: &FakeNode, id: SandboxId) {
    let until = Instant::now() + Duration::from_secs(60);
    while !index_is_there(node, id, Disk::Data) {
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_newest_version_starts_with_the_index_of_the_disk_that_runs() {
    let (_dir, node, source) = running();
    guest_writes(&node, source, 3, 7);
    let version = (node.engine().take_disk_version(source, take(mutation()))).unwrap();
    wait_for_index(&node, source);
    let clones = [clone_of(&node, version.id), clone_of(&node, version.id)];
    for clone in clones {
        assert_eq!(index_inode(&node, clone), index_inode(&node, source));
        guest_writes(&node, clone, 4, 8);
        let of_clone = (node.engine().take_disk_version(clone, take(mutation()))).unwrap();
        assert_eq!(version_reads(&node, &of_clone, 3), 7);
    }
}

#[test]
fn starts_of_one_version_at_once_build_one_index() {
    let (_dir, node, source) = running();
    guest_writes(&node, source, 3, 7);
    let older = (node.engine().take_disk_version(source, take(mutation()))).unwrap();
    // The disk that runs stands on more files than the older version has.
    guest_writes(&node, source, 3, 9);
    node.engine()
        .take_disk_version(source, take(mutation()))
        .unwrap();
    wait_for_index(&node, source);
    let clones = [sandbox(), sandbox(), sandbox(), sandbox()];
    let together = std::sync::Barrier::new(clones.len());
    std::thread::scope(|scope| {
        for clone in clones {
            let (engine, request) = (node.engine().clone(), node.boot_request(clone));
            let (together, older) = (&together, older.id);
            scope.spawn(move || {
                together.wait();
                engine
                    .create_with_options(request, mounted(vec![from_version(older, 1)]))
                    .unwrap();
            });
        }
    });
    let first = index_inode(&node, clones[0]);
    assert_ne!(first, index_inode(&node, source));
    for clone in clones {
        assert_eq!(index_inode(&node, clone), first);
        guest_writes(&node, clone, 4, 8);
        let of_clone = (node.engine().take_disk_version(clone, take(mutation()))).unwrap();
        assert_eq!(version_reads(&node, &of_clone, 3), 7);
    }
}

#[test]
fn clones_of_a_version_write_for_themselves_and_read_on_when_the_source_is_gone() {
    let (_dir, node, source) = running();
    let engine = node.engine();
    guest_writes(&node, source, 3, 7);
    let origin = engine.take_disk_version(source, take(mutation())).unwrap();
    // What the source writes after the version is no part of a clone.
    guest_writes(&node, source, 3, 9);
    let holds = holds_and_runs(&node).0;

    let clones = [
        clone_of(&node, origin.id),
        clone_of(&node, origin.id),
        clone_of(&node, origin.id),
    ];
    assert_eq!(holds_and_runs(&node).0, holds, "a hold goes with its start");
    let mut of_clones = Vec::new();
    for (clone, byte) in clones.iter().zip([21u8, 22, 23]) {
        guest_writes(&node, *clone, 5, byte);
        let version = engine.take_disk_version(*clone, take(mutation())).unwrap();
        assert_eq!(version.id.sandbox(), *clone);
        assert_eq!(version_reads(&node, &version, 3), 7);
        assert_eq!(version_reads(&node, &version, 5), byte);
        // A clone keeps versions itself, and its store knows what it began with.
        assert!(
            engine
                .store_of_version(version.id)
                .unwrap()
                .lock()
                .is_clone()
        );
        of_clones.push(version);
    }
    assert_eq!(version_reads(&node, &origin, 5), 0);

    // A clone of a clone's version.
    let second = clone_of(&node, of_clones[0].id);
    guest_writes(&node, second, 6, 31);
    let of_second = engine.take_disk_version(second, take(mutation())).unwrap();
    assert_eq!(version_reads(&node, &of_second, 3), 7);
    assert_eq!(version_reads(&node, &of_second, 5), 21);
    assert_eq!(version_reads(&node, &of_second, 6), 31);
    assert_eq!(version_reads(&node, &of_clones[0], 6), 0);

    // The source ends and its store goes: every clone reads on, and takes its next version.
    engine.kill(source, mutation()).unwrap();
    wait_for_compactions(&node);
    engine.sweep_disk_versions();
    assert!(engine.core.store_root(source).is_none());
    for (clone, version) in clones.iter().zip(&of_clones) {
        assert_eq!(version_reads(&node, version, 3), 7);
        guest_writes(&node, *clone, 7, 41);
        let next = engine.take_disk_version(*clone, take(mutation())).unwrap();
        assert_eq!(version_reads(&node, &next, 3), 7);
        assert_eq!(version_reads(&node, &next, 7), 41);
    }
    // A version of a sandbox that ended starts nothing.
    let error = clone_as(&node, sandbox(), origin.id, 1).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");
}

#[test]
fn a_start_from_a_version_that_it_may_not_have_leaves_no_row_no_hold_and_no_directory() {
    let (_dir, node, source) = running();
    let engine = node.engine();
    // The base has data, as one with a file system has: an image of holes is the same one
    // whenever it was made.
    let disk = engine.core.running_disk_of(source, Disk::Data).unwrap();
    let base = disk.drive.vm().path().join("versioned.base");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    std::fs::set_permissions(&base, mode).unwrap();
    let base = std::fs::File::options().write(true).open(&base).unwrap();
    std::os::unix::fs::FileExt::write_all_at(&base, &[1u8; BLOCK as usize], 0).unwrap();
    drop(base);
    let mut ends = take(mutation());
    ends.expires_after_secs = Some(30);
    let ending = engine.take_disk_version(source, ends).unwrap();
    let gone = engine.take_disk_version(source, take(mutation())).unwrap();
    let version = engine.take_disk_version(source, take(mutation())).unwrap();
    let before = holds_and_runs(&node);
    let refused = |id: SandboxId, version: DiskVersionId, gib: u64| {
        let error = clone_as(&node, id, version, gib).unwrap_err();
        assert!(engine.get(id).is_err(), "a refused start leaves no row");
        assert_eq!(holds_and_runs(&node), before);
        error
    };

    // Another size, and the answer names the right one.
    let error = refused(sandbox(), version.id, 2);
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");
    assert!(error.to_string().contains("of 1 GiB"), "{error}");

    // Another tenant's version is not there.
    let other = agentrun_identity::TenantId::from_value(7_654_321).unwrap();
    let foreign = SandboxId::from_uuid(
        other,
        agentrun_identity::Uuid::now_v7(),
        agentrun_identity::NodeTag::from_value(42).unwrap(),
    );
    let error = refused(foreign, version.id, 1);
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");

    // A version past its end starts nothing, also before the sweep dropped it.
    node.clock.advance(30_000);
    let error = refused(sandbox(), ending.id, 1);
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");

    // A version that was deleted.
    engine
        .delete_disk_version(source, gone.id, mutation())
        .unwrap();
    let error = refused(sandbox(), gone.id, 1);
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");

    // The base of the disk was made again since: the version reads another one.
    let base = {
        let store = engine.store_of_version(version.id).unwrap();
        let store = store.lock();
        store.dir().file("data.base")
    };
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(3);
    (std::fs::File::open(&base).unwrap())
        .set_modified(later)
        .unwrap();
    let error = refused(sandbox(), version.id, 1);
    assert_eq!(error.http_status(), HttpStatus::CONFLICT, "{error}");
    assert!(error.to_string().contains("made again"), "{error}");
}

/// The sealed files below the writer of `disk` of the running VM of `id`.
fn files_of(node: &FakeNode, id: SandboxId, disk: Disk) -> usize {
    let running = node.engine().core.running_disk_of(id, disk).unwrap();
    running.drive.chain().unwrap().sealed().len()
}

#[test]
fn both_disks_of_a_running_guest_stand_on_the_folds_of_their_versions() {
    let (_dir, node, id) = node_with_root(true);
    let engine = node.engine();
    for n in 0..40u8 {
        let block = u64::from(n % 8);
        guest_writes_to(&node, id, Disk::Root, block, n);
        guest_writes_to(&node, id, Disk::Data, block, n);
        let mut asked = take(mutation());
        asked.root = true;
        engine
            .take_disk_version(id, asked)
            .unwrap_or_else(|error| panic!("take {n}: {error:?}"));
        engine.compact_store(id).unwrap();
        for disk in Disk::ALL {
            let files = files_of(&node, id, disk);
            let most = agentrun_chains::versions::MOST_FILES;
            assert!(files <= most, "take {n}: {files} files, {disk:?}");
        }
    }
    let page = engine.disk_versions(id, None, 100).unwrap();
    assert_eq!(page.versions.len(), 40);
}

/// Whether the next cut of `disk` finds the index of the chain below its writer.
fn index_is_there(node: &FakeNode, id: SandboxId, disk: Disk) -> bool {
    let running = node.engine().core.running_disk_of(id, disk).unwrap();
    let vm = running.drive.vm().path();
    // A fold that is placed meanwhile takes files away under the reader.
    (running.drive.chain())
        .and_then(|chain| DiskChain::from_head(vm, &chain.head().unwrap().name))
        .is_ok_and(|below| agentrun_chains::index::index_fits(&below))
}

#[test]
fn a_compaction_leaves_the_next_cut_no_index_to_build() {
    let (_dir, node, id) = node_with_root(true);
    let until = Instant::now() + Duration::from_secs(60);
    for n in 0..14 {
        for disk in Disk::ALL {
            guest_writes_to(&node, id, disk, n, 1);
        }
        let mut asked = take(mutation());
        asked.root = true;
        node.engine().take_disk_version(id, asked).unwrap();
        // The thread that the take started folds, and builds what a fold took away.
        for disk in Disk::ALL {
            while !index_is_there(&node, id, disk) {
                assert!(Instant::now() < until, "{disk:?} after take {n}");
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
    for disk in Disk::ALL {
        let folded = || {
            let running = node.engine().core.running_disk_of(id, disk).unwrap();
            (running.drive.chain()).is_ok_and(|chain| chain.sealed().len() <= 4)
        };
        while !folded() || !index_is_there(&node, id, disk) {
            assert!(Instant::now() < until, "{disk:?} at the end");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn takes_in_a_row_are_refused_for_nothing_but_folds_that_are_behind() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    // Twice what a chain has room for, and nobody waits for a fold.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    for n in 0..64u8 {
        guest_writes(&node, id, u64::from(n % 8), n);
        let key = mutation();
        while let Err(error) = engine.take_disk_version(id, take(key)) {
            let told = error.to_string();
            assert!(told.contains("being folded"), "take {n}: {told}");
            assert_eq!(error.http_status(), HttpStatus::SERVICE_UNAVAILABLE);
            assert!(std::time::Instant::now() < until, "take {n}: {told}");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    let page = engine.disk_versions(id, None, 100).unwrap();
    assert_eq!(page.versions.len(), 64);
}

#[test]
fn a_disk_with_as_many_files_as_it_can_have_is_refused_before_the_guest_is_asked() {
    let (_dir, node, id) = running();
    let engine = node.engine();
    // Cuts that no version recorded: they are the guest's own, and no fold goes into them.
    let index = engine.core.running_disk(id).unwrap().index;
    for n in 0..31 {
        let cut = DiskCutRequest {
            drive: index,
            sealed: format!("other-{n}.d{index}.cow"),
        };
        (engine.core.live)
            .with(&id, |live| {
                let operation = OperationId::new_create();
                engine.core.driver.cut_disks(operation, &live.vm, &[cut])
            })
            .unwrap()
            .unwrap();
    }
    assert_eq!(files_of(&node, id, Disk::Data), 31);
    let error = engine.take_disk_version(id, take(mutation())).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::CONFLICT, "{error}");
    assert!(
        error.to_string().contains("a pause and a resume"),
        "{error}"
    );
    assert_eq!(write_backs(&node), 0, "the guest was not asked");
}

#[test]
fn a_crash_at_every_point_of_a_take_leaves_the_version_or_nothing_of_it() {
    use crate::kp::{Point, hook};
    let asked = |mutation| {
        let mut asked = take(mutation);
        asked.root = true;
        asked
    };
    // A sandbox with one version, and its guest wrote on.
    let begun = || {
        let (dir, node, id) = node_with_root(true);
        guest_writes(&node, id, 0, 1);
        let first = (node.engine().take_disk_version(id, asked(mutation()))).unwrap();
        guest_writes(&node, id, 0, 2);
        (dir, node, id, first)
    };
    let points = {
        let (_dir, node, id, _) = begun();
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let record = std::rc::Rc::clone(&seen);
        hook::arm(move |point, _| {
            record.borrow_mut().push(point);
            false
        });
        (node.engine().take_disk_version(id, asked(mutation()))).unwrap();
        hook::disarm();
        seen.take()
    };
    for name in ["DV1", "DV2", "DV3"] {
        assert!(points.contains(&Point::Named(name)), "{name}: {points:?}");
    }
    for (index, point) in points.iter().enumerate() {
        let label = format!("crashed at point {index} ({point:?})");
        let (_dir, mut node, id, first) = begun();
        let key = mutation();
        let mut left = index;
        crate::testing::crash_when(
            move |_| {
                let here = left == 0;
                left = left.saturating_sub(1);
                here
            },
            || {
                let _ = node.engine().take_disk_version(id, asked(key));
            },
        );
        let recorded = points[..=index].contains(&Point::Named("DV3"));
        // The next start settles it, and the one after it finds nothing to do.
        for start in 1..=2 {
            node.restart();
            let label = format!("{label}, start {start}");
            let engine = node.engine();
            assert_eq!(open_rows(&node, id), 0, "{label}");
            let row = engine.get(id).unwrap();
            assert_eq!(row.state(), NodeState::Running, "{label}");
            let page = engine.disk_versions(id, None, 100).unwrap();
            assert_eq!(page.versions.len(), 1 + usize::from(recorded), "{label}");
        }
        guest_writes(&node, id, 0, 3);
        let engine = node.engine();
        // The key answers the version that was recorded, and takes one where none was.
        let second = engine.take_disk_version(id, asked(key)).unwrap();
        let third = engine.take_disk_version(id, asked(mutation())).unwrap();
        assert_eq!((second.sequence, third.sequence), (1, 2), "{label}");
        engine.compact_store(id).unwrap();
        let read = [&first, &second, &third].map(|version| version_reads(&node, version, 0));
        assert_eq!(read, [1, if recorded { 2 } else { 3 }, 3], "{label}");
    }
}
