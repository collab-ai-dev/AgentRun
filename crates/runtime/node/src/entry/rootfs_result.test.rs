#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::fs;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_error::Disposition;
use agentrun_identity::SandboxId;
use agentrun_node_store::OperationPhase;

use super::{CutResult, object_key};
use crate::entry::maintenance::tests::{
    Origin, captured, cut_phase, ext4_base, head, held, write_root,
};
use crate::entry::rootfs_cut::phase;
use crate::testing::{FakeNode, mutation};
use crate::{EngineError, Mutation};

/// A node whose objects have a guard of one second, with a running sandbox on a base of its own.
fn node() -> (FakeNode, SandboxId) {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.orphan_age_guard = Duration::from_secs(1);
    });
    let id = node.create();
    ext4_base(&node, id);
    (node, id)
}

fn origin(node: &FakeNode) -> Origin {
    Origin::new(&node.dir.path().join("origin"))
}

/// A checkpoint of the root after a write of `block`.
fn checkpoint(node: &FakeNode, id: SandboxId, block: u64) -> Mutation {
    write_root(node, id, block, 1);
    let made = mutation();
    node.engine().checkpoint_rootfs(id, made).unwrap();
    made
}

fn result(node: &FakeNode, made: &Mutation) -> CutResult {
    captured(node, made.operation_id).capture.result.unwrap()
}

fn has_head(node: &FakeNode, id: SandboxId) -> bool {
    let head = node
        .engine()
        .store()
        .node()
        .read(|view| view.rootfs_head(&id));
    head.unwrap().is_some()
}

/// The objects of `result` that the node's store holds whole.
fn stands(node: &FakeNode, result: &CutResult) -> usize {
    let store = super::super::maintenance::publication_store(&node.settings).unwrap();
    let whole = |object: &&super::ResultObject| {
        store.holds(&ObjectName::parse(&object.name).unwrap(), object.size)
    };
    result.objects.iter().filter(whole).count()
}

#[test]
fn a_checkpoint_outlives_its_sandbox_and_is_stored() {
    let (node, id) = node();
    let made = checkpoint(&node, id, 300);
    let engine = node.engine();
    engine.kill(id, mutation()).unwrap();

    let report = engine.maintain(None);
    assert_eq!((report.exported, report.lost), (1, 0), "{report:?}");
    assert_eq!(cut_phase(&node, made.operation_id), phase::ENCODED);
    assert!(!held(&node, made.operation_id).exists());
    // It is no sandbox's current disk.
    assert!(!has_head(&node, id));
    let encoded = result(&node, &made);
    assert!(encoded.no_head.is_some());
    assert_eq!(
        encoded.objects.len(),
        3,
        "the base, the delta, the document"
    );
    let told = engine
        .rootfs_disposition(made.operation_id)
        .unwrap()
        .unwrap();
    assert_eq!(told.phase, OperationPhase::Sealed);
    assert_eq!(told.disposition, Disposition::Applied);

    // Nobody else names its objects: they stay as long as the origin does not have them.
    for _ in 0..3 {
        node.clock.advance(5_000);
        assert_eq!(engine.maintain(None).retired, 0);
    }
    assert_eq!(stands(&node, &encoded), 3);

    let origin = origin(&node);
    let report = engine.maintain(Some(&origin));
    assert_eq!(report.stored, 1, "{report:?}");
    assert_eq!(cut_phase(&node, made.operation_id), phase::SEALED);
    let stored = result(&node, &made);
    assert_eq!(stored.document, None);
    assert_eq!(origin.keys.lock().last(), stored.location.as_ref());
    let told = engine
        .rootfs_disposition(made.operation_id)
        .unwrap()
        .unwrap();
    assert_eq!(told.phase, OperationPhase::Applied);
    // The replay answers from the row, though the sandbox is gone.
    let again = engine.checkpoint_rootfs(id, made).unwrap();
    assert_eq!(again.installs_revision, 1);

    // The node holds what the origin has no longer than another candidate, and the row no longer
    // than an ended operation.
    node.clock.advance(5_000);
    let report = engine.maintain(Some(&origin));
    assert_eq!((report.stored, report.retired), (0, 3), "{report:?}");
    let forgotten = |cutoff| {
        engine.forget_ended_cuts(cutoff);
        engine
            .rootfs_disposition(made.operation_id)
            .unwrap()
            .is_none()
    };
    assert!(!forgotten(0));
    assert!(forgotten(i64::MAX));
}

#[test]
fn a_result_becomes_the_head_of_its_own_execution_alone() {
    let (node, id) = node();
    let first = checkpoint(&node, id, 300);
    let second = checkpoint(&node, id, 301);
    let engine = node.engine();
    let pause = crate::PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: true,
        hook_timeout_ms: None,
        archived: false,
    };
    engine.pause(id, pause).unwrap();
    engine.resume(id, mutation()).unwrap();
    let report = engine.maintain(None);
    assert_eq!((report.exported, report.lost), (2, 0), "{report:?}");
    for made in [&first, &second] {
        assert!(result(&node, made).no_head.is_some());
    }
    assert!(!has_head(&node, id), "the disk of an earlier execution");
}

#[test]
fn an_upload_that_stops_goes_on_under_the_copies_on_record() {
    let (node, id) = node();
    let made = checkpoint(&node, id, 300);
    let origin = origin(&node);
    *origin.takes.lock() = Some(1);
    let report = node.engine().maintain(Some(&origin));
    assert_eq!((report.exported, report.stored), (1, 0), "{report:?}");
    assert_eq!(cut_phase(&node, made.operation_id), phase::ENCODED);
    let cut_short = result(&node, &made);
    let ends: Vec<bool> = cut_short
        .objects
        .iter()
        .map(|object| object.stored)
        .collect();
    assert_eq!(ends, [true, false, false]);

    *origin.takes.lock() = None;
    let report = node.engine().maintain(Some(&origin));
    assert_eq!(report.stored, 1, "{report:?}");
    let keys = origin.keys.lock().clone();
    let recorded: Vec<String> = (cut_short.objects.iter())
        .map(|object| object_key(&object.name, object.copy.as_ref().unwrap()))
        .collect();
    assert_eq!(
        keys, recorded,
        "each object once, under the copy chosen first"
    );
    // The head names the same copies.
    let published = head(&node, id).1.published.unwrap();
    assert_eq!(published.location, *keys.last().unwrap());
    assert_eq!(published.copies.len(), 3);
}

#[test]
fn an_origin_that_is_down_holds_no_delta_and_refuses_no_checkpoint() {
    let (node, id) = node();
    let origin = origin(&node);
    *origin.takes.lock() = Some(0);
    let bound = node.settings.rootfs.max_pending_cuts;
    let mut all = Vec::new();
    for n in 0..=u64::from(bound) {
        all.push(checkpoint(&node, id, 300 + n));
        let report = node.engine().maintain(Some(&origin));
        assert_eq!((report.exported, report.stored), (1, 0), "{report:?}");
        assert!(!held(&node, all.last().unwrap().operation_id).exists());
    }
    *origin.takes.lock() = None;
    let report = node.engine().maintain(Some(&origin));
    assert_eq!(report.stored, all.len(), "{report:?}");
    // What two of them name is sent once.
    let keys = origin.keys.lock().clone();
    let objects: BTreeSet<&str> = keys
        .iter()
        .map(|key| key.rsplit_once('.').unwrap().0)
        .collect();
    assert_eq!(keys.len(), objects.len(), "{keys:?}");
    let last = result(&node, all.last().unwrap());
    assert_eq!(
        head(&node, id).1.published.unwrap().location,
        last.location.unwrap()
    );
}

#[test]
fn the_cuts_of_a_sandbox_go_in_their_order() {
    let (node, id) = node();
    let first = checkpoint(&node, id, 300);
    let second = checkpoint(&node, id, 301);
    // Nothing fits: the second does not go before the first.
    node.disk.set(1 << 30, (1 << 30) * 15 / 100);
    let report = node.engine().maintain(None);
    assert_eq!((report.exported, report.waiting), (0, 2), "{report:?}");
    node.disk.set(1 << 30, 1 << 29);
    let report = node.engine().maintain(None);
    assert_eq!((report.exported, report.waiting), (2, 0), "{report:?}");
    assert_eq!(result(&node, &first).no_head, None);
    assert_eq!(result(&node, &second).no_head, None);
    assert_eq!(head(&node, id).0, 2);
}

#[test]
fn a_cut_whose_hold_is_damaged_is_lost_and_stands_in_no_other_s_way() {
    let (node, id) = node();
    let first = checkpoint(&node, id, 300);
    let second = checkpoint(&node, id, 301);
    let newest = captured(&node, first.operation_id).capture.head.unwrap();
    fs::remove_file(held(&node, first.operation_id).join(newest)).unwrap();
    let engine = node.engine();
    let report = engine.maintain(None);
    assert_eq!((report.exported, report.lost), (1, 1), "{report:?}");
    assert_eq!(cut_phase(&node, first.operation_id), phase::LOST);
    assert!(!held(&node, first.operation_id).exists());
    assert_eq!(head(&node, id).0, 2);
    assert_eq!(result(&node, &second).no_head, None);
    // It was accepted, and it failed since; the reason is told.
    let told = engine.rootfs_disposition(first.operation_id).unwrap();
    let told = told.unwrap();
    assert_eq!(told.phase, OperationPhase::Failed);
    assert_eq!(told.disposition, Disposition::Applied);
    assert!(told.reason.is_some());
}

#[test]
fn a_hold_that_cannot_be_read_now_is_not_given_up() {
    use std::os::unix::fs::PermissionsExt as _;
    let (node, id) = node();
    let made = checkpoint(&node, id, 300);
    let hold = held(&node, made.operation_id);
    let closed = |mode| fs::set_permissions(&hold, fs::Permissions::from_mode(mode)).unwrap();
    closed(0o000);
    let is_read_anyway = fs::read_dir(&hold).is_ok();
    let report = node.engine().maintain(None);
    closed(0o700);
    // No mode stops root.
    if !is_read_anyway {
        assert_eq!((report.waiting, report.lost), (1, 0), "{report:?}");
        assert_eq!(cut_phase(&node, made.operation_id), phase::CAPTURED);
    }
    node.engine().maintain(None);
    assert_eq!(cut_phase(&node, made.operation_id), phase::ENCODED);
}

#[test]
fn a_result_whose_object_is_gone_is_lost() {
    let (node, id) = node();
    let made = checkpoint(&node, id, 300);
    node.engine().maintain(None);
    let store = super::super::maintenance::publication_store(&node.settings).unwrap();
    let name = ObjectName::parse(&result(&node, &made).objects[1].name).unwrap();
    fs::remove_file(store.object_path(&name)).unwrap();
    let report = node.engine().maintain(Some(&origin(&node)));
    assert_eq!((report.stored, report.lost), (0, 1), "{report:?}");
    assert_eq!(cut_phase(&node, made.operation_id), phase::LOST);
}

#[test]
fn the_head_of_a_sandbox_that_is_gone_goes_with_its_objects() {
    let (node, id) = node();
    checkpoint(&node, id, 300);
    let origin = origin(&node);
    node.engine().maintain(Some(&origin));
    assert!(has_head(&node, id));
    node.engine().kill(id, mutation()).unwrap();
    node.engine().maintain(Some(&origin));
    assert!(!has_head(&node, id));
    node.clock.advance(5_000);
    let report = node.engine().maintain(Some(&origin));
    assert_eq!(report.retired, 3, "{report:?}");
}

#[test]
fn a_replay_of_a_checkpoint_that_was_not_accepted_is_still_refused() {
    let (node, id) = node();
    node.guest.script.lock().no_freeze.push(id);
    let made = mutation();
    node.engine().checkpoint_rootfs(id, made).unwrap_err();
    let told = node.engine().rootfs_disposition(made.operation_id).unwrap();
    assert_eq!(told.unwrap().disposition, Disposition::NotApplied);
    let again = node.engine().checkpoint_rootfs(id, made).unwrap_err();
    assert!(matches!(again, EngineError::InvalidRequest { .. }));
}
