#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;

use agentrun_error::Disposition;
use agentrun_identity::{OperationId, SemanticDigest};
use agentrun_node_store::{OperationPhase, WriterUse};

use super::{ROOTFS_CHECKPOINT, RootfsCapture, RootfsRow, hold_name, owner_dir, phase, put_row};
use crate::entry::Mutation;
use crate::error::EngineError;
use crate::testing::{FakeNode, mutation};

fn row(node: &FakeNode, operation: OperationId) -> RootfsRow {
    let stored = node
        .engine()
        .store()
        .node()
        .read(|view| view.rootfs_cut(&operation))
        .unwrap()
        .unwrap();
    RootfsRow::decode(&stored).unwrap()
}

fn hold(node: &FakeNode, operation: OperationId) -> std::path::PathBuf {
    node.settings
        .data_dir
        .join("deltas")
        .join("holds")
        .join(hold_name(operation))
}

/// A captured cut whose hold stands on the chain `document`.
pub(crate) fn captured_over(node: &FakeNode, document: &[u8]) {
    let id = node.create();
    let operation = mutation().operation_id;
    let (backend, generation) = node.engine().core.live.filed(&id).unwrap();
    let entry = node.engine().core.row(&id).unwrap();
    fs::create_dir_all(hold(node, operation)).unwrap();
    fs::write(hold(node, operation).join("base.json"), document).unwrap();
    let captured = RootfsRow {
        operation,
        sandbox: id,
        phase: phase::CAPTURED.to_owned(),
        capture: RootfsCapture {
            kind: ROOTFS_CHECKPOINT.to_owned(),
            tenant_id: entry.record.tenant_id.to_string(),
            execution_id: entry.record.execution_id.unwrap().to_string(),
            backend_id: backend.to_string(),
            generation: generation.0,
            digest: SemanticDigest::of_bytes(b"captured").to_string(),
            compression: "lz4".to_owned(),
            installs_revision: 1,
            guest_owed: false,
            hold: Some(hold_name(operation)),
            head: Some("head".to_owned()),
            base: Some(super::HeldBase::Chain {
                document: "base.json".to_owned(),
                assembly: "sha256:0123".to_owned(),
            }),
            blocks: 0,
            reason: None,
            result: None,
            changed_at_ms: 0,
        },
    };
    put_row(&node.engine().core, &captured).unwrap();
}

fn is_capacity(error: &EngineError) -> bool {
    error
        .refusal()
        .is_some_and(|refusal| refusal.code() == agentrun_launch::RefusalCode::CapacityUnavailable)
}

#[test]
fn a_capture_freezes_cuts_holds_and_reserves_the_next_revision() {
    let node = FakeNode::new();
    let id = node.create();
    let first = mutation();
    let accepted = node.engine().checkpoint_rootfs(id, first).unwrap();
    assert_eq!(accepted.installs_revision, 1);
    assert_eq!(accepted.operation, first.operation_id);

    // The guest froze, its vCPUs paused for the cut alone, then it ran and thawed.
    assert_eq!(
        node.guest.script.lock().freezes,
        vec![(id, true), (id, false)]
    );
    let calls = node.host.calls();
    let at = |name| calls.iter().position(|c| *c == name).unwrap();
    assert!(at("suspend") < at("cut_root") && at("cut_root") < at("unsuspend"));

    // The row is captured and names a hold that keeps the sealed delta and the base, owned by a
    // directory of the system directory.
    let captured = row(&node, first.operation_id);
    assert_eq!(captured.phase, phase::CAPTURED);
    assert!(!captured.capture.guest_owed);
    let dir = hold(&node, first.operation_id);
    let head = captured.capture.head.clone().unwrap();
    assert!(dir.join(&head).is_file());
    let Some(super::HeldBase::File { name }) = &captured.capture.base else {
        panic!("a file base: {:?}", captured.capture.base);
    };
    assert!(dir.join(name).is_file());
    assert!(owner_dir(&node.settings.system_dir, first.operation_id).is_dir());
    assert!(fs::metadata(dir.join(".owner")).is_ok());

    // The next capture of the run installs the next revision; a replay answers from the row.
    let second = node.engine().checkpoint_rootfs(id, mutation()).unwrap();
    assert_eq!(second.installs_revision, 2);
    let calls = node.host.calls().len();
    assert_eq!(
        node.engine().checkpoint_rootfs(id, first).unwrap(),
        accepted
    );
    assert_eq!(node.host.calls().len(), calls, "a replay cuts nothing");

    // Its disposition: sealed and applied, the export owed.
    let disposition = node
        .engine()
        .rootfs_disposition(first.operation_id)
        .unwrap()
        .unwrap();
    assert_eq!(disposition.sandbox, id);
    assert_eq!(disposition.phase, OperationPhase::Sealed);
    assert_eq!(disposition.disposition, Disposition::Applied);
}

/// A caller may choose its operations' IDs, and their order says nothing: the revision that each
/// cut reserves is what orders them.
#[test]
fn cuts_reserve_rising_revisions_whatever_the_order_of_their_operations() {
    let node = FakeNode::new();
    let id = node.create();
    let mut asked: Vec<Mutation> = (0..3).map(|_| mutation()).collect();
    asked.sort_by_key(|mutation| std::cmp::Reverse(mutation.operation_id));
    let core = &node.engine().core;
    let mut reserved = Vec::new();
    for mutation in &asked {
        let cut = node.engine().checkpoint_rootfs(id, *mutation).unwrap();
        reserved.push((cut.installs_revision, mutation.operation_id));
    }
    assert_eq!(
        reserved,
        [
            (1, asked[0].operation_id),
            (2, asked[1].operation_id),
            (3, asked[2].operation_id),
        ]
    );
    // The store gives them back by their IDs: the newest is the one of the highest revision.
    let rows = super::rows_of(core, id).unwrap();
    assert_eq!(rows.len(), 3);
    assert_ne!(rows.last().unwrap().operation, asked[2].operation_id);
    let newest = rows.iter().max_by_key(|row| row.capture.installs_revision);
    assert_eq!(newest.unwrap().operation, asked[2].operation_id);
}

#[test]
fn a_replay_of_another_request_is_invalid() {
    let node = FakeNode::new();
    let id = node.create();
    let first = mutation();
    node.engine().checkpoint_rootfs(id, first).unwrap();
    let other = Mutation {
        digest: SemanticDigest::of_bytes(b"another request"),
        ..first
    };
    assert!(matches!(
        node.engine().checkpoint_rootfs(id, other),
        Err(EngineError::InvalidRequest { .. })
    ));
}

#[test]
fn the_backlog_of_unfinished_captures_is_bounded() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.rootfs.max_pending_cuts = 2;
    });
    let id = node.create();
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
    let cuts = node
        .host
        .calls()
        .iter()
        .filter(|c| **c == "cut_root")
        .count();
    let error = node.engine().checkpoint_rootfs(id, mutation()).unwrap_err();
    assert!(is_capacity(&error), "{error:?}");
    assert_eq!(
        node.host
            .calls()
            .iter()
            .filter(|c| **c == "cut_root")
            .count(),
        cuts,
        "the guest is not touched"
    );
}

#[test]
fn a_guest_that_does_not_freeze_abandons_the_capture_for_good() {
    let node = FakeNode::new();
    let id = node.create();
    node.guest.script.lock().no_freeze.push(id);
    let first = mutation();
    let error = node.engine().checkpoint_rootfs(id, first).unwrap_err();
    assert!(
        matches!(error, EngineError::Unsupported { .. }),
        "{error:?}"
    );
    assert!(!node.host.calls().contains(&"cut_root"));
    assert_eq!(row(&node, first.operation_id).phase, phase::ABANDONED);
    assert!(!hold(&node, first.operation_id).exists());
    // A replay never repeats a cut whose outcome was not accepted.
    node.guest.script.lock().no_freeze.clear();
    assert!(matches!(
        node.engine().checkpoint_rootfs(id, first),
        Err(EngineError::InvalidRequest { .. })
    ));
    // A new operation captures.
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
}

#[test]
fn a_capture_cut_short_is_mended_and_abandoned() {
    let mut node = FakeNode::new();
    let id = node.create();
    let operation = mutation().operation_id;
    let (backend, generation) = node.engine().core.live.filed(&id).unwrap();
    let entry = node.engine().core.row(&id).unwrap();
    let planned = RootfsRow {
        operation,
        sandbox: id,
        phase: phase::PLANNED.to_owned(),
        capture: RootfsCapture {
            kind: ROOTFS_CHECKPOINT.to_owned(),
            tenant_id: entry.record.tenant_id.to_string(),
            execution_id: entry.record.execution_id.unwrap().to_string(),
            backend_id: backend.to_string(),
            generation: generation.0,
            digest: SemanticDigest::of_bytes(b"cut short").to_string(),
            compression: "lz4".to_owned(),
            installs_revision: 1,
            guest_owed: true,
            hold: None,
            head: None,
            base: None,
            blocks: 0,
            reason: None,
            result: None,
            changed_at_ms: 0,
        },
    };
    put_row(&node.engine().core, &planned).unwrap();
    // A partial hold the capture left.
    let partial = hold(&node, operation);
    fs::create_dir_all(&partial).unwrap();
    fs::write(partial.join("part"), b"x").unwrap();

    // While it is unrecovered, the sandbox refuses another capture as capacity.
    let error = node.engine().checkpoint_rootfs(id, mutation()).unwrap_err();
    assert!(is_capacity(&error), "{error:?}");

    let before = node.host.calls().len();
    node.restart();
    // The start resumed and thawed the guest, removed the partial hold, abandoned the row.
    assert!(node.host.calls()[before..].contains(&"unsuspend"));
    assert!(node.guest.script.lock().freezes.contains(&(id, false)));
    let mended = row(&node, operation);
    assert_eq!(mended.phase, phase::ABANDONED);
    assert!(!mended.capture.guest_owed);
    assert!(!partial.exists());
    let disposition = node
        .engine()
        .rootfs_disposition(operation)
        .unwrap()
        .unwrap();
    assert_eq!(disposition.disposition, Disposition::NotApplied);
    // The sandbox captures again.
    node.engine().checkpoint_rootfs(id, mutation()).unwrap();
}

#[test]
fn a_row_of_another_cut_kind_is_not_a_rootfs_checkpoint() {
    let node = FakeNode::new();
    let id = node.create();
    let operation = mutation().operation_id;
    let other = agentrun_node_store::RootfsCutRow {
        operation_id: operation,
        sandbox_id: id,
        phase: "guest_pending".to_owned(),
        body: agentrun_node_store::BodyCodec::json(
            "rootfs_cuts",
            &serde_json::json!({"kind": "template_publish", "backend_id": "b", "generation": 1}),
        )
        .unwrap(),
    };
    node.engine()
        .store()
        .node()
        .write(WriterUse::DiskRecords, |txn| txn.put_rootfs_cut(&other))
        .unwrap();
    assert!(RootfsRow::decode(&other).is_none());
    assert!(
        node.engine()
            .rootfs_disposition(operation)
            .unwrap()
            .is_none()
    );
}
