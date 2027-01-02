use super::*;

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

#[test]
fn a_key_reused_on_another_resource_is_another_operation() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let a = OperationId::mutation(tenant, &sandbox().to_string(), "k");
    let b = OperationId::mutation(tenant, "templates", "k");
    assert_ne!(a, b);
    assert_eq!(
        a,
        OperationId::mutation(tenant, &sandbox().to_string(), "k")
    );
    assert_eq!(a.uuid().version(), 8);
}

#[test]
fn a_resume_resize_is_one_v8_operation_per_resume() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let resume = OperationId::mutation(tenant, &sandbox().to_string(), "resume");
    let other = OperationId::mutation(tenant, &sandbox().to_string(), "other");
    let resize = OperationId::resume_resize(resume);
    assert_eq!(resize, OperationId::resume_resize(resume));
    assert_ne!(resize, OperationId::resume_resize(other));
    assert_ne!(resize, resume);
    assert_eq!(resize.uuid().version(), 8);
}

#[test]
fn an_instance_takes_the_boot_time_and_the_boot_id() {
    let boot_id = Uuid::parse("6f1d2c3b4a5948e7a6b5c4d3e2f10a9b").unwrap();
    let instance = InstanceId::from_boot(1_767_225_600, boot_id);
    assert_eq!(instance.uuid().version(), 7);
    assert_eq!(instance.uuid().time_hint_ms(), Some(1_767_225_600_000));
    assert_eq!(&instance.as_bytes()[9..16], &boot_id.as_bytes()[9..16]);
    assert!(InstanceId::parse(&instance.to_string()).is_ok());
    // An instance is a UUIDv7.
    assert!(InstanceId::parse("6f1d2c3b4a5948e7a6b5c4d3e2f10a9b").is_err());
}

#[test]
fn an_internal_kill_names_what_it_does() {
    let op = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    let kill = InternalKill::EndFailedRestore { operation: op };
    assert_eq!(
        kill.what(),
        "end-failed-restore/0190f1e2d3c47a5b8c6d7e8f90a1b2c3"
    );
    let again = OperationId::internal_kill(&kill, sandbox());
    assert_eq!(again, OperationId::internal_kill(&kill, sandbox()));
    let exe = ExecutionId::parse("0190f00011117222833304445555aaaa").unwrap();
    let discard = InternalKill::DiscardSupersededRun {
        tenancy: 3,
        execution: exe,
    };
    assert_eq!(
        discard.what(),
        "discard-superseded-run/3/0190f00011117222833304445555aaaa"
    );
    assert_ne!(OperationId::internal_kill(&discard, sandbox()), again);
    assert!(
        kill.request_digest(sandbox())
            .to_string()
            .starts_with("sha256:")
    );
}

#[test]
fn an_evacuation_key_names_its_window() {
    let instance = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    assert_eq!(
        OperationId::evacuation_key(instance, sandbox(), 1_800_000_119, None),
        format!(
            "evac-0190f000aaaa7bbb8ccc0dddeeeefff0-{}-30000001",
            sandbox()
        )
    );
    let key = |instance, secs| OperationId::evacuation_key(instance, sandbox(), secs, None);
    assert_eq!(key(instance, 60), key(instance, 119));
    assert_ne!(key(instance, 119), key(instance, 120));
    let next = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff1").unwrap();
    for secs in [60, 120] {
        assert_ne!(key(instance, secs), key(next, secs));
    }
}

#[test]
fn an_evacuation_key_names_the_failure_that_it_follows() {
    let instance = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let after = |failed_at| OperationId::evacuation_key(instance, sandbox(), 119, failed_at);
    assert_eq!(after(Some(61_500)), format!("{}-61500", after(None)));
    assert_eq!(after(Some(61_500)), after(Some(61_500)));
    assert_ne!(after(Some(61_500)), after(Some(75_000)));
}

#[test]
fn a_local_resume_keeps_its_operation_as_its_execution() {
    let op = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    assert_eq!(ExecutionId::of_local_resume(op).uuid(), op.uuid());
}

#[test]
fn a_warm_stock_create_derives_from_fence_epoch_and_counter() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let epoch = ProcessEpoch::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let op = OperationId::warm_stock_create(tenant, 7, epoch, 42);
    // Computed apart from this crate: v8 of the shared hash over `agentrun-warm-stock-create`.
    assert_eq!(op.to_string(), "d81ad76dac878987b263eacbb47292ec");
    assert_eq!(op.uuid().version(), 8);
    assert_eq!(op, OperationId::warm_stock_create(tenant, 7, epoch, 42));
    let later = ProcessEpoch::parse("0190f000aaab7bbb8ccc0dddeeeefff0").unwrap();
    let other = TenantId::parse("z9y8x7w6").unwrap();
    for different in [
        OperationId::warm_stock_create(tenant, 8, epoch, 42),
        OperationId::warm_stock_create(tenant, 7, later, 42),
        OperationId::warm_stock_create(tenant, 7, epoch, 43),
        OperationId::warm_stock_create(other, 7, epoch, 42),
    ] {
        assert_ne!(different, op);
    }
    // Not the mutation the warm controller once spelled with a key.
    let key = format!("warm/7/{epoch}/42");
    assert_ne!(OperationId::mutation(tenant, "warm-stock", &key), op);
}

/// Two derivations of the same fields differ by their domain alone: these are all that take the
/// same fields as another one.
#[test]
fn derivations_of_equal_inputs_never_meet() {
    let hash_of = |uuid: Uuid| uuid.as_bytes()[9..].to_vec();
    let apart = |ids: &[Uuid]| {
        let hashes: std::collections::BTreeSet<_> = ids.iter().copied().map(hash_of).collect();
        assert_eq!(hashes.len(), ids.len(), "{ids:?}");
    };
    let tenant = sandbox().tenant();
    let tag = sandbox().tag();
    let operation = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    let instance = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let sandbox_uuid = |id: SandboxId| Uuid::from_bytes(id.id_bytes());
    apart(&[
        sandbox_uuid(SandboxId::create_attempt(tenant, operation, instance, tag)),
        sandbox_uuid(SandboxId::build_recorder(tenant, operation, instance, tag)),
        sandbox_uuid(SandboxId::local_fork_child(
            tenant, operation, 0, instance, tag,
        )),
        sandbox_uuid(SandboxId::fork_child(
            tenant, operation, 0, 0, instance, tag,
        )),
    ]);
    apart(&[
        OperationId::handoff_pause(operation).uuid(),
        OperationId::warm_refill(operation, 0).uuid(),
        OperationId::resume_resize(operation).uuid(),
        ExecutionId::resume_execution(operation).uuid(),
        OperationId::resume_attempt(operation, 0).uuid(),
    ]);
    apart(&[
        crate::ArtifactId::archive(sandbox(), 7, operation).uuid(),
        OperationId::traffic_resume(sandbox(), 7, ExecutionId::of_local_resume(operation)).uuid(),
        OperationId::replica_round(sandbox(), 7, 0).uuid(),
    ]);
}

#[test]
fn a_boundary_between_the_resource_and_the_key_counts() {
    let tenant = sandbox().tenant();
    assert_ne!(
        OperationId::mutation(tenant, "ab", "c"),
        OperationId::mutation(tenant, "a", "bc")
    );
}
