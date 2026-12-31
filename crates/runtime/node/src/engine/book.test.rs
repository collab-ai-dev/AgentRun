use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_domain::{BootShape, Size};
use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration, Tenancy};
use agentrun_launch::{AdmitConditions, Charge, ChargePolicy, Overcommit, Overhead};
use agentrun_node_store::{
    ExpiryAction, LedgerBook, LifecycleRecord, NodeState, RowChange, SandboxEntry, SandboxRecord,
    Section, StartKind, StartRecord,
};

use super::*;
use crate::testing::{sandbox, tenant};

fn record() -> SandboxRecord {
    SandboxRecord {
        tenant_id: tenant(),
        labels: BTreeMap::new(),
        metadata: BTreeMap::new(),
        created_at_ms: 1,
        memory_base: None,
        tenancy: Tenancy(0),
        execution_id: None,
        execution_generation: ExecutionGeneration(1),
        boot_shape: BootShape::new(2, 2_048, false, None, false).unwrap(),
        size: Size::new(2, 2_048).unwrap(),
        start: StartRecord {
            kind: StartKind::Boot,
            template_version: None,
            checkpoint: None,
        },
        lifecycle: LifecycleRecord {
            ttl_secs: None,
            on_expiry: ExpiryAction::Kill,
            expiry_pause_kind: None,
            auto_resume: true,
            idle_timeout_secs: None,
        },
        deadline_ms: i64::MAX,
        archive_target: None,
        archive_after_secs: None,
        replica_period_secs: None,
        diagnostics: None,
        early_kill: None,
        idle_reclaim: None,
        network: None,
        mounts: None,
        toolkits: None,
        exports: None,
        snapshot: None,
        warm: None,
        hooks: None,
        application: None,
        environment: None,
        runs_again: false,
        backend_id: None,
        display: false,
        end_reason: None,
        ended_here: None,
        commit_may_land: false,
        end_owed: None,
        served_from: None,
        timing: None,
        template_identity: None,
        agent_wire: 1,
        create_digest: None,
        memory: None,
        boot: None,
        remote_memory: None,
        rootfs: Section::new(serde_json::json!({ "disk_mib": 1_024 })),
        rootfs_attachment: None,
        fs_attachments: None,
        scratch: None,
        live_fs: None,
        envd: None,
        placement_phase: None,
        before_checkpoint: false,
        after_restore: false,
        after_restore_owed: false,
        cpu_template: "none".to_owned(),
        tools_image: None,
        vcpus_max: None,
        mem_resize: None,
        class: None,
        limits: None,
        role: None,
        disk_versions: None,
    }
}

fn entry(sandbox: agentrun_identity::SandboxId, state: NodeState) -> Arc<SandboxEntry> {
    Arc::new(SandboxEntry {
        sandbox_id: sandbox,
        placement_operation_id: None,
        take_operation_id: None,
        state,
        updated_at_ms: 0,
        seq: None,
        record: record(),
    })
}

fn change(
    sandbox: agentrun_identity::SandboxId,
    before: Option<NodeState>,
    after: Option<NodeState>,
) -> RowChange {
    RowChange {
        shard: 0,
        sandbox_id: sandbox,
        before: before.map(|state| entry(sandbox, state)),
        after: after.map(|state| entry(sandbox, state)),
    }
}

fn book() -> EngineBook {
    EngineBook::new(
        Charge::new(10, 100_000, 100_000, 100_000, 0),
        ChargePolicy::new(Overhead::default(), Overcommit::ONE, Overcommit::ONE),
    )
}

#[test]
fn a_row_is_charged_by_its_state() {
    let book = book();
    let id = sandbox();
    let running = book.charge_of(&entry(id, NodeState::Running));
    assert_eq!(running.sandboxes(), 1);
    assert_eq!(running.vcpu_millicores(), 2_000);
    assert_eq!(running.disk_mib(), 1_024);
    assert!(running.memory_mib() > 2_048, "the overhead is charged");
    let paused = book.charge_of(&entry(id, NodeState::Paused));
    assert_eq!(paused, Charge::new(0, 0, 0, 1_024, 0));
    assert!(book.charge_of(&entry(id, NodeState::Ended)).is_zero());
    assert_eq!(
        book.charge_of(&entry(id, NodeState::Quarantined)),
        running,
        "a quarantined row keeps its whole charge"
    );
}

#[test]
fn a_row_is_charged_its_scratch_disks_beside_the_root() {
    let book = book();
    let mut with_scratch = record();
    with_scratch.rootfs =
        Section::new(serde_json::json!({ "disk_mib": 1_024, "scratch_mib": 3_072 }));
    let running = book.charge_in(&with_scratch, ChargeClass::Full);
    assert_eq!(running.disk_mib(), 4_096);
    // A resume lays the disks again, so a paused row keeps their room.
    let paused = book.charge_in(&with_scratch, ChargeClass::DiskOnly);
    assert_eq!(paused, Charge::new(0, 0, 0, 4_096, 0));
    assert!(
        book.charge_in(&with_scratch, ChargeClass::Nothing)
            .is_zero()
    );
    // A row of before, and one without such a disk, are charged the root alone.
    assert_eq!(
        book.charge_in(&record(), ChargeClass::Full).disk_mib(),
        1_024
    );
}

#[test]
fn a_start_settles_its_room_at_its_commit_and_gives_it_back_on_failure() {
    let mut book = book();
    let id = sandbox();
    let charge = book.charge_of(&entry(id, NodeState::Creating));
    book.admit_start(id, charge, AdmitConditions::OPEN).unwrap();
    assert_eq!(book.view().admitting, charge);
    book.committed(&change(id, None, Some(NodeState::Creating)));
    assert_eq!(book.view().committed, charge);
    assert!(book.view().admitting.is_zero());

    let other = sandbox();
    book.admit_start(other, charge, AdmitConditions::OPEN)
        .unwrap();
    book.forget(&other);
    assert!(
        book.view().admitting.is_zero(),
        "a failed commit gives the room back"
    );
    assert!(
        book.admit_start(
            other,
            charge,
            AdmitConditions {
                fence_closed: true,
                data_full: false
            }
        )
        .is_err()
    );
    assert_eq!(book.unannounced(), 0);
}

#[test]
fn a_start_has_the_room_its_offer_holds_and_a_refused_one_leaves_it() {
    let mut book = book();
    let conditions = AdmitConditions::OPEN;
    let small = Charge::new(1, 1_000, 100, 100, 0);
    let offer = OperationId::from_uuid(agentrun_identity::Uuid::from_bytes(7_u128.to_be_bytes()));
    book.reserve_offer(offer, small, conditions).unwrap();
    let held = book.view();
    let large = Charge::new(1, 1_000, 200_000, 100, 0);
    let guest = sandbox();
    book.admit_held(&offer, guest, large, conditions)
        .unwrap_err();
    assert_eq!(book.view(), held, "the offer is as it was");
    book.admit_held(&offer, guest, small, conditions).unwrap();
    assert!(
        book.release_offer(&offer).is_none(),
        "the guest has its room"
    );
    book.forget(&guest);
}

#[test]
fn what_a_pause_gives_up_stays_charged_until_its_vmm_exits() {
    let mut book = book();
    let id = sandbox();
    let vmm = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
    let full = book.charge_of(&entry(id, NodeState::Running));
    book.rebuild(&[entry(id, NodeState::Running)]);
    book.expect(
        id,
        Intent {
            admission: None,
            exiting: Some(vmm),
        },
    );
    book.committed(&change(
        id,
        Some(NodeState::Running),
        Some(NodeState::Paused),
    ));
    let paused = book.charge_of(&entry(id, NodeState::Paused));
    assert_eq!(book.view().committed, paused);
    assert_eq!(book.view().exiting, full.saturating_sub(&paused));
    // The wait for its exit is timed from here, and once.
    assert!(book.exiting_since.contains_key(&vmm));
    assert_eq!(book.release_exited(vmm), Some(full.saturating_sub(&paused)));
    assert!(book.exiting_since.is_empty());
    assert!(book.view().exiting.is_zero());
}

#[test]
fn an_exit_before_the_commit_keeps_nothing_charged() {
    let mut book = book();
    let id = sandbox();
    let vmm = BackendId::new(BackendKind::Firecracker, 1, 2).unwrap();
    book.rebuild(&[entry(id, NodeState::Running)]);
    assert_eq!(book.release_exited(vmm), None);
    book.expect(
        id,
        Intent {
            admission: None,
            exiting: Some(vmm),
        },
    );
    book.committed(&change(
        id,
        Some(NodeState::Running),
        Some(NodeState::Ended),
    ));
    assert!(book.view().exiting.is_zero());
    assert!(book.exiting_since.is_empty());
    assert!(book.view().committed.is_zero());
}

#[test]
fn an_unannounced_rise_is_counted_and_charged() {
    let mut book = book();
    let id = sandbox();
    book.committed(&change(id, None, Some(NodeState::Running)));
    assert_eq!(book.unannounced(), 1);
    assert_eq!(
        book.view().committed,
        book.charge_of(&entry(id, NodeState::Running))
    );
}

#[test]
fn a_restart_keeps_an_exiting_vmm_charged() {
    let mut book = book();
    let id = sandbox();
    let vmm = BackendId::new(BackendKind::Firecracker, 1, 3).unwrap();
    book.rebuild(&[entry(id, NodeState::Paused)]);
    let full = book.charge_of(&entry(id, NodeState::Running));
    let paused = book.charge_of(&entry(id, NodeState::Paused));
    book.keep_exiting(id, vmm, full);
    assert_eq!(book.view().committed, paused);
    assert_eq!(book.exiting(&vmm), Some(full.saturating_sub(&paused)));
    book.release_exited(vmm);
    assert!(book.view().exiting.is_zero());
}

#[test]
fn a_held_vmm_that_runs_again_charges_its_row_as_announced() {
    let mut book = book();
    let id = sandbox();
    let vmm = BackendId::new(BackendKind::Firecracker, 1, 4).unwrap();
    book.rebuild(&[entry(id, NodeState::Running)]);
    let hold = |book: &mut EngineBook| {
        let intent = Intent {
            admission: None,
            exiting: Some(vmm),
        };
        book.expect(id, intent);
        book.committed(&change(
            id,
            Some(NodeState::Running),
            Some(NodeState::Paused),
        ));
        assert!(book.exiting(&vmm).is_some());
    };
    let full = book.view().committed;
    // Held and run again twice: the second hold keeps the room as the first did.
    for _ in 0..2 {
        hold(&mut book);
        let intent = book.runs_again(id, vmm, &record()).unwrap();
        book.expect(id, intent);
        book.committed(&change(
            id,
            Some(NodeState::Paused),
            Some(NodeState::Running),
        ));
        let view = book.view();
        assert_eq!(view.committed, full);
        assert!(view.exiting.is_zero() && view.admitting.is_zero());
    }
    assert_eq!(book.unannounced(), 0);
    // A step whose commit failed gives the room back.
    hold(&mut book);
    let intent = book.runs_again(id, vmm, &record()).unwrap();
    book.expect(id, intent);
    book.forget(&id);
    let view = book.view();
    assert!(view.exiting.is_zero() && view.admitting.is_zero());
}

fn placed_entry(
    sandbox: agentrun_identity::SandboxId,
    state: NodeState,
    operation: OperationId,
) -> Arc<SandboxEntry> {
    let mut placed = SandboxEntry::clone(&entry(sandbox, state));
    placed.placement_operation_id = Some(operation);
    Arc::new(placed)
}

#[test]
fn the_live_rows_are_counted_and_found_by_their_operation() {
    let mut book = book();
    let operation = OperationId::from_uuid(agentrun_identity::Uuid::now_v7());
    let (id, other) = (sandbox(), sandbox());
    book.rebuild(&[
        placed_entry(id, NodeState::Creating, operation),
        entry(other, NodeState::Paused),
    ]);
    let tally = |book: &mut EngineBook| book.standing(HostStanding::default()).rows;
    let rows = |running, paused, moving| RowTally {
        running,
        paused,
        moving,
    };
    assert_eq!(tally(&mut book), rows(0, 1, 1));
    assert_eq!(book.placed(&operation), Some(id));
    let mut step = |before: NodeState, after: NodeState| {
        book.committed(&RowChange {
            shard: 0,
            sandbox_id: id,
            before: Some(placed_entry(id, before, operation)),
            after: Some(placed_entry(id, after, operation)),
        });
        (tally(&mut book), book.placed(&operation))
    };
    assert_eq!(
        step(NodeState::Creating, NodeState::Running),
        (rows(1, 1, 0), Some(id))
    );
    assert_eq!(
        step(NodeState::Running, NodeState::Ended),
        (rows(0, 1, 0), None)
    );
}

/// A scheduler asks a node that refused it again once the revision rises, so it rises only where
/// a refused create could succeed now.
#[test]
fn an_offer_moves_the_revision_where_it_gives_room_back_and_tells_of_every_change() {
    let mut book = book();
    let moves = Moves::default();
    let mut told = moves.subscribe();
    book.count_from(1_000, moves);
    let conditions = AdmitConditions::OPEN;
    let room = Charge::new(1, 1_000, 100, 100, 0);
    let op = |n: u128| OperationId::from_uuid(agentrun_identity::Uuid::from_bytes(n.to_be_bytes()));
    let first = book.revision();

    for n in 1..=3 {
        book.reserve_offer(op(n), room, conditions).unwrap();
        book.settle();
        assert_eq!(book.revision(), first, "room was taken");
        assert!(told.has_changed().unwrap(), "the offered room is stated");
        told.mark_unchanged();
    }
    book.release_offer(&op(1)).unwrap();
    book.settle();
    assert_eq!(book.revision(), first + 1, "room came back");
    assert!(told.has_changed().unwrap());
    told.mark_unchanged();

    // One offer ends and another takes more memory and less of nothing else.
    book.release_offer(&op(2)).unwrap();
    book.reserve_offer(op(4), Charge::new(1, 500, 200, 100, 0), conditions)
        .unwrap();
    book.settle();
    assert_eq!(book.revision(), first + 2, "some of one resource came back");

    // Offered room its create takes becomes room held, in one change.
    let taken = book.accept_offer(op(3), tenant());
    assert_eq!(taken.unwrap(), first + 3);
    book.settle();
    assert_eq!(book.revision(), first + 3);
}

#[test]
fn the_revision_rises_with_the_room_and_the_host_and_with_nothing_else() {
    let mut book = book();
    let moves = Moves::default();
    let mut told = moves.subscribe();
    book.count_from(1_000, moves);
    let calm = HostStanding::default();
    let first = book.standing(calm).revision;
    assert!(first >= 1_000);
    assert_eq!(book.standing(calm).revision, first, "nothing moved");

    let id = sandbox();
    book.committed(&change(id, None, Some(NodeState::Running)));
    book.settle();
    let taken = book.standing(calm);
    assert_eq!(taken.revision, first + 1);
    assert_eq!(taken.tenants.len(), 1);
    assert!(told.has_changed().unwrap());
    told.mark_unchanged();

    // A step that charges the same moves no room.
    book.committed(&change(
        id,
        Some(NodeState::Running),
        Some(NodeState::Pausing),
    ));
    book.settle();
    assert_eq!(book.standing(calm).revision, taken.revision);
    assert!(!told.has_changed().unwrap());

    // The same room beside another host is another standing.
    let drains = HostStanding {
        draining: true,
        ..calm
    };
    let drained = book.standing(drains).revision;
    assert_eq!(drained, taken.revision + 1);
    assert_eq!(book.standing(drains).revision, drained);
    assert_eq!(book.standing(calm).revision, drained + 1);
}
