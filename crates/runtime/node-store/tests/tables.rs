//! Every table of the schema round-trips what it holds, and survives a reopen.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{ArtifactId, ExecutionId, NodeId, NodeTag, Tenancy, Uuid};
use agentrun_node_store::{
    ArchiveClass, ArchiveRow, ArtifactRow, BodyCodec, CancelEnd, CancelRecord, CondemnationRow,
    CustodyCheckpointRow, CustodyRow, EncodeOwner, FailureReportRow, JsonBody, KeptCopyRow,
    MemoryEncodeRow, MountAttachmentRow, MountPinRow, MountSessionRow, NativeAdmission,
    NativeMarks, NetworkResource, NetworkState, NodeIdentityRow, NodeState, OperationKind,
    PreparedRow, PublicationIntentRow, ReplicaRow, RestoreAttempt, RestoreRefusal, RootfsCutRow,
    RootfsHeadRow, RootfsObjectRow, ServedFrom, StoreError, TemplateRow, WriterUse,
};
use serde_json::json;

fn body(value: serde_json::Value) -> JsonBody {
    BodyCodec::json("test", &value).unwrap()
}

#[test]
fn the_sandbox_table_round_trips_every_column_and_index() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    let sandbox = common::sandbox();
    let placement = common::operation_id();
    let take = common::operation_id();
    let mut record = common::record();
    record.snapshot = Some(common::snapshot(common::checkpoint(sandbox)));
    record.served_from = Some(ServedFrom::Warm);
    let mut draft = common::draft(sandbox, NodeState::Running, record);
    draft.placement_operation_id = Some(placement);
    draft.take_operation_id = Some(take);
    let written = {
        let store = common::open(dir.path(), 4, &identity);
        let written = common::put(&store, draft.clone());
        assert_eq!(written.record, draft.record);
        let shard = store.shard_for(&sandbox);
        let by_key = shard.read(|view| view.row(&sandbox)).unwrap().unwrap();
        let by_placement = shard
            .read(|view| view.row_by_placement(&placement))
            .unwrap()
            .unwrap();
        let by_take = shard.read(|view| view.row_by_take(&take)).unwrap().unwrap();
        assert_eq!(by_key, *written);
        assert_eq!(by_placement, *written);
        assert_eq!(by_take, *written);
        assert_eq!(shard.read(|view| view.row_count()).unwrap(), 1);

        // A placement operation is unique in the shard.
        let home = store.shard_for(&sandbox).index();
        let other = std::iter::repeat_with(common::sandbox)
            .find(|other| store.shard_for(other).index() == home)
            .unwrap();
        let mut clash = common::draft(other, NodeState::Creating, common::record());
        clash.placement_operation_id = Some(placement);
        let prepared = PreparedRow::new(clash).unwrap();
        let shard = store.shard_for(&other);
        let error = shard
            .write(WriterUse::Admission, |txn| txn.put_row(prepared))
            .unwrap_err();
        assert!(matches!(error, StoreError::Conflict { .. }), "{error:?}");
        assert_eq!(
            error.status_code(),
            StatusCode::Internal(InternalCode::Conflict)
        );
        assert!(store.row(&other).is_none(), "a refused row is not held");
        written
    };
    let store = common::open(dir.path(), 4, &identity);
    assert_eq!(*store.row(&sandbox).unwrap(), *written);

    // A delete removes the row from the table and from the rows held.
    store
        .shard_for(&sandbox)
        .write(WriterUse::Step, |txn| txn.delete_row(&sandbox))
        .unwrap();
    assert!(store.row(&sandbox).is_none());
    assert!(store.row_any(&sandbox).unwrap().is_none());
}

#[test]
fn the_operation_table_round_trips_and_indexes_requests_and_flight() {
    let dir = tempfile::tempdir().unwrap();
    let store = common::open(dir.path(), 2, &common::identity("boot"));
    let sandbox = common::sandbox();
    let request = common::operation_id();
    let mut attempt = common::operation(
        common::operation_id(),
        sandbox,
        OperationKind::Restore,
        Some(common::digest("restore")),
    );
    attempt.request_operation_id = Some(request);
    let mut done = common::operation(common::operation_id(), sandbox, OperationKind::Touch, None);
    done.completed_at_ms = Some(5);
    let shard = store.shard_for(&sandbox);
    shard
        .write(WriterUse::Step, |txn| {
            txn.put_operation(common::prepared(attempt.clone()))?;
            txn.put_operation(common::prepared(done.clone()))
        })
        .unwrap();
    let journal = shard.journal();
    let read = journal.get(&attempt.operation_id).unwrap().unwrap();
    assert_eq!(read.to_draft(), attempt);
    assert!(read.in_flight());
    assert_eq!(read.seq, None, "no row: no stamp to carry");
    let flight = journal.in_flight().unwrap();
    assert_eq!(flight.len(), 1);
    assert_eq!(flight[0].operation_id, attempt.operation_id);
    let attempts = journal.by_request(&request).unwrap();
    assert_eq!(attempts.len(), 1);
    assert_eq!(
        journal.get(&done.operation_id).unwrap().unwrap().to_draft(),
        done
    );
    shard
        .write(WriterUse::Step, |txn| {
            txn.delete_operation(&done.operation_id)
        })
        .unwrap();
    assert!(journal.get(&done.operation_id).unwrap().is_none());
}

#[test]
fn the_other_shard_tables_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot-7");
    let sandbox = common::sandbox();
    let placement = common::operation_id();
    let refusal = RestoreRefusal {
        sandbox_id: sandbox,
        tenancy: Tenancy(3),
        keep_until_ms: 1_900_000_000_000,
    };
    let attempt = RestoreAttempt {
        sandbox_id: sandbox,
        tenancy: Tenancy(4),
        digest: agentrun_identity::SemanticDigest::of_bytes(b"a restore"),
        keep_until_ms: 1_900_000_000_002,
        failure: None,
    };
    let cancel = CancelRecord {
        sandbox_id: sandbox,
        placement_operation_id: Some(placement),
        keep_until_ms: 1_900_000_000_001,
        ended: Some(CancelEnd::Ambiguous),
    };
    let network = NetworkResource {
        sandbox_id: sandbox,
        state: NetworkState::Prepared,
        generation: 4,
        body: BodyCodec::shard("network_resources", &json!({"slot": 12, "tap": "tap12"})).unwrap(),
    };
    let admission = NativeAdmission {
        sandbox_id: sandbox,
        generation: 2,
        mark: 77,
        phase: "open".to_owned(),
        body: BodyCodec::shard("native_admissions", &json!({"policy": "p1"})).unwrap(),
    };
    {
        let store = common::open(dir.path(), 4, &identity);
        let shard = store.shard_for(&sandbox);
        shard
            .write(WriterUse::Network, |txn| {
                txn.put_restore_refusal(&refusal)?;
                txn.put_restore_attempt(&attempt)?;
                txn.put_cancellation(&cancel)?;
                txn.put_network(&network)?;
                txn.put_admission(&admission)
            })
            .unwrap();
        // The mark ledger begins in shard 0 with the boot.
        let marks = store.shards()[0]
            .read(|view| view.marks())
            .unwrap()
            .unwrap();
        assert_eq!(marks.boot_id, "boot-7");
        assert_eq!(marks.high_water, 0);
        let updated = NativeMarks {
            epoch: 2,
            boot_id: "boot-7".to_owned(),
            high_water: 900,
            retiring: vec![3, 5, 8],
        };
        store.shards()[0]
            .write(WriterUse::Network, |txn| txn.put_marks(&updated))
            .unwrap();
        if store.shard_count() > 1 {
            let error = store.shards()[1]
                .write(WriterUse::Network, |txn| txn.put_marks(&updated))
                .unwrap_err();
            assert!(matches!(error, StoreError::Conflict { .. }));
        }
    }
    let store = common::open(dir.path(), 4, &identity);
    let shard = store.shard_for(&sandbox);
    shard
        .read(|view| {
            assert_eq!(view.restore_refusal(&sandbox)?, Some(refusal.clone()));
            assert_eq!(view.restore_attempt(&sandbox)?, Some(attempt.clone()));
            assert!(view.any_open_restore_attempt()?);
            assert_eq!(view.cancellation(&sandbox)?, Some(cancel.clone()));
            assert_eq!(
                view.cancellation_by_placement(&placement)?,
                Some(cancel.clone())
            );
            assert_eq!(view.network(&sandbox)?, Some(network.clone()));
            assert_eq!(view.networks()?, vec![network.clone()]);
            assert_eq!(view.admission(&sandbox)?, Some(admission.clone()));
            assert_eq!(view.admissions()?, vec![admission.clone()]);
            assert_eq!(
                view.metadata("shard_index")?,
                Some(shard.index().to_string())
            );
            assert_eq!(view.metadata("shard_count")?.as_deref(), Some("4"));
            Ok(())
        })
        .unwrap();
    let body: serde_json::Value = network.body.decode("network_resources").unwrap();
    assert_eq!(body["slot"], 12);
    let marks = store.shards()[0]
        .read(|view| view.marks())
        .unwrap()
        .unwrap();
    assert_eq!(marks.retiring, vec![3, 5, 8]);
    assert_eq!(marks.epoch, 2);

    shard
        .write(WriterUse::Network, |txn| {
            assert!(txn.delete_restore_refusal(&sandbox)?);
            assert_eq!(txn.fail_open_restore_attempts("stopped")?, 1);
            assert_eq!(txn.fail_open_restore_attempts("again")?, 0);
            let failed = txn.view().restore_attempt(&sandbox)?.unwrap();
            assert_eq!(failed.failure.as_deref(), Some("stopped"));
            assert!(!txn.view().any_open_restore_attempt()?);
            assert!(txn.delete_restore_attempt(&sandbox)?);
            assert!(txn.delete_cancellation(&sandbox)?);
            assert!(txn.delete_network(&sandbox)?);
            assert!(txn.delete_admission(&sandbox)?);
            assert!(!txn.delete_admission(&sandbox)?);
            Ok(())
        })
        .unwrap();
    shard
        .read(|view| {
            assert!(view.restore_refusal(&sandbox)?.is_none());
            assert!(view.restore_attempt(&sandbox)?.is_none());
            assert!(view.cancellation(&sandbox)?.is_none());
            assert!(view.networks()?.is_empty());
            assert!(view.admissions()?.is_empty());
            Ok(())
        })
        .unwrap();
}

#[test]
fn every_node_table_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let identity = common::identity("boot");
    let sandbox = common::sandbox();
    let checkpoint = common::checkpoint(sandbox);
    let other = common::checkpoint(sandbox);
    let operation = common::operation_id();
    let execution = ExecutionId::from_uuid(Uuid::now_v7());
    let node_id = NodeId::parse("node-a").unwrap();

    let artifact = ArtifactRow {
        artifact_id: checkpoint,
        kind: "checkpoint".to_owned(),
        created_at_ms: 10,
        body: body(json!({"recovery": {"sandbox": sandbox}})),
    };
    let template = TemplateRow {
        name: "base".to_owned(),
        registered_at_ms: 11,
        body: body(json!({"backend": "firecracker"})),
    };
    let node_identity = NodeIdentityRow {
        node_id: node_id.clone(),
        node_tag: NodeTag::from_value(5).unwrap(),
        accepted: true,
    };
    let archive = ArchiveRow {
        sandbox_id: sandbox,
        artifact_id: checkpoint,
        stage: "uploading".to_owned(),
        attempt: 2,
        next_at_ms: 100,
        body: body(json!({"attempt_id": "a"})),
        class: ArchiveClass::Archive,
    };
    let encode = MemoryEncodeRow {
        artifact_id: checkpoint,
        sandbox_id: sandbox,
        owner: EncodeOwner::Pause,
        body: body(json!({"selected": {"chain": "c1"}})),
    };
    let kept = KeptCopyRow {
        artifact_id: checkpoint,
        kept_at_ms: 12,
        ask_at_ms: None,
        body: body(json!({})),
    };
    let failure = FailureReportRow {
        operation_id: operation,
        due_at_ms: 15,
        body: body(json!({"reason": "expired"})),
    };
    let intent = PublicationIntentRow {
        artifact_id: other,
        phase: "cutting".to_owned(),
        updated_at_ms: 13,
        ended_at_ms: None,
        body: body(json!({"fence": 1})),
    };
    let cut = RootfsCutRow {
        operation_id: operation,
        sandbox_id: sandbox,
        phase: "exporting".to_owned(),
        body: body(json!({"name": "cut-1"})),
    };
    let head = RootfsHeadRow {
        sandbox_id: sandbox,
        execution_id: execution,
        revision: 1,
        body: body(json!({"chain": "c"})),
    };
    let object = RootfsObjectRow {
        digest: "sha256:ab".to_owned(),
        recorded_at_ms: 14,
        body: body(json!({"size": 4096})),
    };
    let session = MountSessionRow {
        session_id: "s-1".to_owned(),
        opened_at_ms: 15,
        body: body(json!({"provider": "s3"})),
    };
    let attachment = MountAttachmentRow {
        sandbox_id: sandbox,
        mount_name: "data".to_owned(),
        session_id: "s-1".to_owned(),
        body: body(json!({"path": "/mnt/data"})),
    };
    let pin = MountPinRow {
        sandbox_id: sandbox,
        mount_name: "data".to_owned(),
        digest: "sha256:cd".to_owned(),
        pinned_at_ms: 16,
    };
    let replica = ReplicaRow {
        sandbox_id: sandbox,
        tenancy: 1,
        round: 9,
        held_artifact: Some(checkpoint),
        flight_artifact: Some(other),
        next_at_ms: 17,
        committed_at_ms: Some(18),
        body: body(json!({"stage": "rounds"})),
    };
    let condemnation = CondemnationRow {
        origin_id: "origin-1".to_owned(),
        condemnation_id: 3,
        acknowledged: false,
        body: body(json!({"prefix": "p/"})),
    };
    let custody = CustodyRow {
        attempt_id: "attempt-1".to_owned(),
        phase: "held".to_owned(),
        updated_at_ms: 19,
        released_at_ms: None,
        body: body(json!({"holder": "peer"})),
    };
    let custody_checkpoint = CustodyCheckpointRow {
        artifact_id: other,
        attempt_id: "attempt-1".to_owned(),
        body: body(json!({})),
    };

    {
        let store = common::open(dir.path(), 2, &identity);
        // A paused row stands on the checkpoint, so the reconcile at reopen keeps its records.
        let mut record = common::record();
        record.snapshot = Some(common::snapshot(checkpoint));
        common::put(&store, common::draft(sandbox, NodeState::Paused, record));
        store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                txn.put_artifact(&artifact)?;
                txn.put_template(&template)?;
                txn.put_identity(&node_identity)?;
                txn.put_archive(&archive)?;
                txn.put_memory_encode(&encode)?;
                txn.put_kept_copy(&kept)?;
                txn.put_failure_report(&failure)?;
                txn.insert_publication_intent(&intent)?;
                txn.put_rootfs_cut(&cut)?;
                assert!(txn.insert_rootfs_head(&head)?);
                assert!(!txn.insert_rootfs_head(&head)?, "a sandbox has one head");
                txn.put_rootfs_object(&object)?;
                txn.put_mount_session(&session)?;
                txn.put_mount_attachment(&attachment)?;
                txn.put_mount_pin(&pin)?;
                txn.put_replica(&replica)?;
                txn.put_condemnation(&condemnation)?;
                txn.put_custody(&custody)?;
                txn.put_custody_checkpoint(&custody_checkpoint)?;
                txn.set_operator_drain(Some("maintenance"))
            })
            .unwrap();
    }
    let store = common::open(dir.path(), 2, &identity);
    store
        .node()
        .read(|view| {
            assert_eq!(view.artifact(&checkpoint)?, Some(artifact.clone()));
            assert_eq!(view.artifacts()?, vec![artifact.clone()]);
            assert_eq!(view.template("base")?, Some(template.clone()));
            assert_eq!(view.templates()?, vec![template.clone()]);
            assert_eq!(view.identity(&node_id)?, Some(node_identity.clone()));
            assert_eq!(view.identities()?, vec![node_identity.clone()]);
            assert_eq!(view.archive(&sandbox)?, Some(archive.clone()));
            let due = |class, now| view.archives_due(class, now, 10);
            assert_eq!(due(ArchiveClass::Archive, 100)?, vec![archive.clone()]);
            assert!(due(ArchiveClass::Archive, 99)?.is_empty());
            assert!(due(ArchiveClass::Handoff, 100)?.is_empty(), "its class");
            assert_eq!(view.next_archive_due(99)?, Some(100));
            assert_eq!(view.next_archive_due(100)?, None);
            assert_eq!(
                view.archives_of_artifact(&checkpoint)?,
                vec![archive.clone()]
            );
            assert_eq!(view.memory_encode(&checkpoint)?, Some(encode.clone()));
            assert_eq!(view.pausing_encode(&sandbox)?, Some(encode.clone()));
            assert_eq!(view.memory_encodes()?, vec![encode.clone()]);
            assert_eq!(view.kept_copy(&checkpoint)?, Some(kept.clone()));
            assert_eq!(view.kept_copies_before(13, 10)?, vec![kept.clone()]);
            assert!(view.kept_copies_to_ask(i64::MAX, 10)?.is_empty());
            assert_eq!(view.failure_report(&operation)?, Some(failure.clone()));
            assert_eq!(view.failure_reports_due(15, 10)?, vec![failure.clone()]);
            assert!(view.failure_reports_due(14, 10)?.is_empty());
            assert_eq!(view.next_failure_report()?, Some(15));
            assert_eq!(view.publication_intent(&other)?, Some(intent.clone()));
            assert_eq!(
                view.publication_intents_in("cutting")?,
                vec![intent.clone()]
            );
            let mut each = Vec::new();
            view.each_publication_intent("cutting", |row| {
                each.push(row);
                true
            })?;
            assert_eq!(each, vec![intent.clone()]);
            each.clear();
            view.every_publication_intent(|row| {
                each.push(row);
                true
            })?;
            assert_eq!(each, vec![intent.clone()]);
            assert_eq!(view.rootfs_cut(&operation)?, Some(cut.clone()));
            assert_eq!(view.rootfs_cuts_in("exporting")?, vec![cut.clone()]);
            assert_eq!(view.rootfs_cuts_of(&sandbox)?, vec![cut.clone()]);
            assert_eq!(view.rootfs_head(&sandbox)?, Some(head.clone()));
            assert_eq!(view.rootfs_heads()?, vec![head.clone()]);
            assert_eq!(view.rootfs_object("sha256:ab")?, Some(object.clone()));
            assert_eq!(view.rootfs_objects_before(15, 10)?, vec![object.clone()]);
            assert_eq!(view.mount_session("s-1")?, Some(session.clone()));
            assert_eq!(view.mount_sessions()?, vec![session.clone()]);
            assert_eq!(
                view.mount_attachment(&sandbox, "data")?,
                Some(attachment.clone())
            );
            assert_eq!(
                view.mount_attachments_of(&sandbox)?,
                vec![attachment.clone()]
            );
            assert_eq!(
                view.mount_attachments_of_session("s-1")?,
                vec![attachment.clone()]
            );
            assert_eq!(view.mount_pins_of(&sandbox)?, vec![pin.clone()]);
            assert!(view.holds_mounts(&sandbox)?);
            assert_eq!(view.replica(&sandbox)?, Some(replica.clone()));
            assert_eq!(view.replicas_due(17, 10)?, vec![replica.clone()]);
            assert!(view.replica_holds(&checkpoint)?);
            assert!(view.replica_holds(&other)?);
            assert_eq!(
                view.condemnation("origin-1", 3)?,
                Some(condemnation.clone())
            );
            assert_eq!(view.condemnations()?, vec![condemnation.clone()]);
            assert_eq!(view.custody("attempt-1")?, Some(custody.clone()));
            assert_eq!(view.custody_page("", 10)?, vec![custody.clone()]);
            assert!(view.custody_page("attempt-1", 10)?.is_empty());
            assert!(view.custody_released_before(i64::MAX, 10)?.is_empty());
            assert_eq!(
                view.custody_checkpoint(&other)?,
                Some(custody_checkpoint.clone())
            );
            assert_eq!(
                view.custody_checkpoints_of("attempt-1")?,
                vec![custody_checkpoint.clone()]
            );
            assert_eq!(view.operator_drain()?.as_deref(), Some("maintenance"));
            Ok(())
        })
        .unwrap();
    // One that other nodes were told to read is taken by no age, and is asked about in time.
    let read = KeptCopyRow {
        ask_at_ms: Some(40),
        ..kept.clone()
    };
    store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            txn.put_kept_copy(&read)?;
            assert!(txn.kept_copies_before(i64::MAX, 10)?.is_empty());
            assert!(txn.kept_copies_to_ask(39, 10)?.is_empty());
            assert_eq!(txn.kept_copies_to_ask(40, 10)?, vec![read.clone()]);
            assert_eq!(txn.kept_for_others()?, 1);
            Ok(())
        })
        .unwrap();
    let decoded: serde_json::Value = encode.body.decode("memory_encodes").unwrap();
    assert_eq!(decoded["selected"]["chain"], "c1");

    // Compare-and-set: a publication's phase and a disk head.
    store
        .node()
        .write(WriterUse::Publications, |txn| {
            let mut next = intent.clone();
            next.phase = "uploading".to_owned();
            assert!(!txn.swap_publication_intent("done", &next)?);
            assert!(txn.swap_publication_intent("cutting", &next)?);
            assert!(!txn.swap_publication_intent("cutting", &next)?);
            let error = txn.insert_publication_intent(&intent).unwrap_err();
            assert!(matches!(error, StoreError::Conflict { .. }));
            let mut moved = head.clone();
            moved.revision = 2;
            assert!(!txn.swap_rootfs_head((&execution, 7), &moved)?);
            assert!(txn.swap_rootfs_head((&execution, 1), &moved)?);
            assert_eq!(txn.rootfs_head(&sandbox)?.unwrap().revision, 2);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        store
            .node()
            .read(|view| view.publication_intent(&other))
            .unwrap()
            .unwrap()
            .phase,
        "uploading"
    );

    // A released custody leaves the page of those owed and is found past its retention.
    let released = CustodyRow {
        attempt_id: "attempt-2".to_owned(),
        phase: "released".to_owned(),
        updated_at_ms: 30,
        released_at_ms: Some(30),
        body: body(json!({"holder": "peer"})),
    };
    store
        .node()
        .write(WriterUse::Handoffs, |txn| txn.put_custody(&released))
        .unwrap();
    store
        .node()
        .read(|view| {
            assert_eq!(view.custody_page("", 10)?, vec![custody.clone()]);
            assert!(view.custody_released_before(30, 10)?.is_empty());
            assert_eq!(
                view.custody_released_before(31, 10)?,
                vec![released.clone()]
            );
            Ok(())
        })
        .unwrap();

    // A kept copy goes with its artifact; custody checkpoints go with their custody.
    store
        .node()
        .write(WriterUse::Handoffs, |txn| {
            assert!(txn.delete_artifact(&checkpoint)?);
            assert!(txn.delete_custody("attempt-1")?);
            Ok(())
        })
        .unwrap();
    store
        .node()
        .read(|view| {
            assert!(view.kept_copy(&checkpoint)?.is_none());
            assert!(view.custody_checkpoint(&other)?.is_none());
            Ok(())
        })
        .unwrap();
    // A kept copy needs its artifact.
    let error = store
        .node()
        .write(WriterUse::StepRecords, |txn| txn.put_kept_copy(&kept))
        .unwrap_err();
    assert!(matches!(error, StoreError::Conflict { .. }), "{error:?}");

    // Every other delete.
    store
        .node()
        .write(WriterUse::Mounts, |txn| {
            assert!(txn.delete_template("base")?);
            assert!(txn.delete_archive(&sandbox)?);
            assert!(txn.delete_memory_encode(&checkpoint)?);
            assert!(txn.delete_failure_report(&operation)?);
            assert_eq!(txn.next_failure_report()?, None);
            assert!(txn.delete_publication_intent(&other)?);
            assert!(txn.delete_rootfs_cut(&operation)?);
            assert!(txn.delete_rootfs_head(&sandbox)?);
            assert!(txn.delete_rootfs_object("sha256:ab")?);
            assert!(txn.delete_mount_pin(&sandbox, "data", "sha256:cd")?);
            assert!(txn.delete_mount_attachment(&sandbox, "data")?);
            assert!(txn.delete_mount_session("s-1")?);
            assert!(txn.delete_replica(&sandbox)?);
            assert_eq!(txn.delete_condemnations_through("origin-1", 2)?, 0);
            assert_eq!(txn.delete_condemnations_through("origin-2", 3)?, 0);
            assert_eq!(txn.delete_condemnations_through("origin-1", 3)?, 1);
            txn.set_operator_drain(None)
        })
        .unwrap();
    store
        .node()
        .read(|view| {
            assert!(!view.holds_mounts(&sandbox)?);
            assert!(!view.replica_holds(&checkpoint)?);
            assert!(view.operator_drain()?.is_none());
            assert!(view.templates()?.is_empty());
            Ok(())
        })
        .unwrap();
}

#[test]
fn another_instance_forgets_the_sandboxes_and_a_host_reboot_every_file_too() {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = common::sandbox();
    let checkpoint = common::checkpoint(sandbox);
    let operation = common::operation_id();
    let published = |n: u8| ArtifactId::archive(sandbox, u64::from(n), operation);
    let cuts = [
        ("guest_pending", None),
        ("planned", None),
        ("captured", Some("lost")),
        ("releasing", Some("lost")),
        ("encoded", Some("lost")),
        ("sealed", Some("sealed")),
        ("abandoned", None),
    ];
    let cuts = cuts.map(|(was, is)| (common::operation_id(), was, is));
    {
        let store = common::open(dir.path(), 2, &common::identity("boot-1"));
        let mut record = common::record();
        record.snapshot = Some(common::snapshot(checkpoint));
        common::put(&store, common::draft(sandbox, NodeState::Paused, record));
        store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                txn.put_artifact(&ArtifactRow {
                    artifact_id: checkpoint,
                    kind: "checkpoint".to_owned(),
                    created_at_ms: 1,
                    body: JsonBody::empty(),
                })?;
                txn.put_template(&TemplateRow {
                    name: "base".to_owned(),
                    registered_at_ms: 1,
                    body: JsonBody::empty(),
                })?;
                txn.put_archive(&ArchiveRow {
                    sandbox_id: sandbox,
                    artifact_id: checkpoint,
                    stage: "waiting".to_owned(),
                    attempt: 0,
                    next_at_ms: 0,
                    body: JsonBody::empty(),
                    class: ArchiveClass::Archive,
                })?;
                txn.put_memory_encode(&MemoryEncodeRow {
                    artifact_id: checkpoint,
                    sandbox_id: sandbox,
                    owner: EncodeOwner::Pause,
                    body: JsonBody::empty(),
                })?;
                txn.put_memory_encode(&MemoryEncodeRow {
                    artifact_id: common::checkpoint(sandbox),
                    sandbox_id: sandbox,
                    owner: EncodeOwner::ForkSource,
                    body: JsonBody::empty(),
                })?;
                txn.put_mount_session(&MountSessionRow {
                    session_id: "s".to_owned(),
                    opened_at_ms: 1,
                    body: JsonBody::empty(),
                })?;
                txn.put_replica(&ReplicaRow {
                    sandbox_id: sandbox,
                    tenancy: 0,
                    round: 1,
                    held_artifact: None,
                    flight_artifact: None,
                    next_at_ms: 0,
                    committed_at_ms: None,
                    body: JsonBody::empty(),
                })?;
                txn.put_rootfs_object(&RootfsObjectRow {
                    digest: "d".to_owned(),
                    recorded_at_ms: 1,
                    body: JsonBody::empty(),
                })?;
                for (operation_id, phase, _) in cuts {
                    txn.put_rootfs_cut(&RootfsCutRow {
                        operation_id,
                        sandbox_id: sandbox,
                        phase: phase.to_owned(),
                        body: JsonBody::empty(),
                    })?;
                }
                for (n, phase, held) in PUBLICATIONS {
                    txn.insert_publication_intent(&PublicationIntentRow {
                        artifact_id: published(n),
                        phase: phase.to_owned(),
                        updated_at_ms: 1,
                        ended_at_ms: None,
                        body: body(json!({
                            "fence": n,
                            "copies": ["a copy"],
                            "held_root": held.then_some("sha256:root"),
                        })),
                    })?;
                }
                Ok(())
            })
            .unwrap();
        // A body that is no document does not stop the reset.
        agentrun_node_store::testkit::run_beside(
            store.node().path(),
            "INSERT INTO publication_intents VALUES ('broken', 'sending', 1, NULL, x'7b')",
        )
        .unwrap();
    }
    // Another instance on the same boot of the host: the shards are removed unread, and the files
    // stand.
    let store = common::open(dir.path(), 2, &common::identity("boot-1"));
    assert!(!store.open_report().was_reset);
    assert!(store.row(&sandbox).is_none());
    assert!(store.row_any(&sandbox).unwrap().is_none());
    store
        .node()
        .read(|view| {
            assert!(
                view.artifact(&checkpoint)?.is_some(),
                "the node's artifacts stay"
            );
            let sending = view.publication_intent(&published(1))?.unwrap();
            assert_eq!(sending.phase, "sending");
            assert!(view.template("base")?.is_some());
            assert!(view.archives()?.is_empty());
            let encodes = view.memory_encodes()?;
            assert_eq!(encodes.len(), 1, "a fork source's encode stays");
            assert_eq!(encodes[0].owner, EncodeOwner::ForkSource);
            assert!(view.mount_sessions()?.is_empty());
            assert!(view.replica(&sandbox)?.is_none());
            assert!(view.rootfs_object("d")?.is_none());
            // What the origin has stays, and what was accepted is known to be lost.
            for (operation, was, is) in cuts {
                let phase = view.rootfs_cut(&operation)?.map(|row| row.phase);
                assert_eq!(phase.as_deref(), is, "{was}");
            }
            Ok(())
        })
        .unwrap();
    drop(store);

    // Another boot: no file is trusted, so no row says that one is held.
    let store = common::open(dir.path(), 2, &common::identity("boot-2"));
    assert!(store.open_report().was_reset);
    store
        .node()
        .read(|view| {
            assert!(view.artifact(&checkpoint)?.is_none());
            assert!(view.memory_encodes()?.is_empty());
            assert!(view.template("base")?.is_some(), "a registration stays");
            for (n, phase, held) in PUBLICATIONS {
                let row = view.publication_intent(&published(n))?.unwrap();
                let record: serde_json::Value = row.body.decode("publication_intents")?;
                let was_cut = held || phase == "sending" || phase == "blocked";
                assert_eq!(row.phase, if was_cut { "failed" } else { phase }, "{n}");
                assert_eq!(row.ended_at_ms.is_some(), was_cut, "{n}");
                assert_eq!(record["reclaimed"], true, "{n}");
                assert_eq!(record["fence"], n, "{n}");
                assert!(record["held_root"].is_null(), "{n}");
                let copies = if was_cut {
                    json!([])
                } else {
                    json!(["a copy"])
                };
                assert_eq!(record["copies"], copies, "{n}");
                let reason = record["reason"].as_str().unwrap_or_default();
                assert_eq!(reason.starts_with("host_reset"), was_cut, "{n}: {reason}");
            }
            Ok(())
        })
        .unwrap();
}

/// Publications of a test: each its number, its phase, and whether only this node holds its root.
const PUBLICATIONS: [(u8, &str, bool); 5] = [
    (1, "sending", false),
    (2, "blocked", false),
    (3, "published", false),
    (4, "ready", false),
    (5, "published", true),
];
