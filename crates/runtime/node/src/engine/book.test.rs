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
        tenancy: Tenancy(0),
        execution_id: None,
        execution_generation: ExecutionGeneration(1),
        boot_shape: BootShape::new(2, 2_048, false, None, false).unwrap(),
        size: Size::new(2, 2_048).unwrap(),
        start: StartRecord {
            kind: StartKind::Boot,
            template_version: None,
            checkpoint: None,
            source_policy: None,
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
        network: None,
        mounts: None,
        toolkits: None,
        exports: None,
        snapshot: None,
        warm: None,
        hooks: None,
        application: None,
        environment: None,
        backend_id: None,
        end_reason: None,
        ended_here: None,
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
    assert_eq!(book.release_exited(vmm), Some(full.saturating_sub(&paused)));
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
