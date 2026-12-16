#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::Disposition;
use agentrun_launch::{RefusalCode, RefusalSubject};
use agentrun_node_store::NodeState;

use crate::KillOutcome;
use crate::subsystems::TemplateHooks;
use crate::testing::{
    FakeFault, FakeNode, LIVE_PROVIDER, live_mount, live_mounts, mounted, mutation, sandbox,
};

fn node(max: u32) -> FakeNode {
    // Live mounts write no file of the plane's directories.
    let dir = tempfile::tempdir().unwrap();
    FakeNode::with_mounts(TemplateHooks::default(), live_mounts(dir.path(), max))
}

#[test]
fn a_create_sets_up_its_live_mounts_and_the_guest_mounts_them() {
    let node = node(4);
    let id = sandbox();
    let created = node
        .engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let script = node.guest.script.lock();
    assert_eq!(script.mounted.len(), 1);
    assert_eq!(script.mounted[0].0, id);
    drop(script);
    // The run's live mounts make it a sandbox a pause may detach and reattach.
    assert!(matches!(
        node.engine().kill(id, mutation()).unwrap(),
        KillOutcome::Ended(_)
    ));
}

#[test]
fn a_provider_with_no_room_refuses_the_create_until_a_sandbox_gives_its_room_back() {
    let node = node(1);
    let first = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(first),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    let second = sandbox();
    let options = mounted(vec![live_mount("data", "/data", "vol-b")]);
    let error = node
        .engine()
        .create_with_options(node.boot_request(second), options.clone())
        .unwrap_err();
    let refusal = error.refusal().unwrap();
    assert_eq!(refusal.code(), RefusalCode::CapacityUnavailable);
    assert_eq!(
        refusal.subject(),
        Some(&RefusalSubject::MountProvider(LIVE_PROVIDER.to_owned()))
    );
    assert!(node.engine().get(second).is_err(), "nothing was written");
    node.engine().kill(first, mutation()).unwrap();
    node.engine()
        .create_with_options(node.boot_request(second), options)
        .unwrap();
}

#[test]
fn a_start_that_fails_gives_its_live_mounts_back() {
    let node = node(1);
    node.host
        .inject(FakeFault::CreateFails(Disposition::NotApplied));
    let id = sandbox();
    let options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    assert!(
        node.engine()
            .create_with_options(node.boot_request(id), options.clone())
            .is_err()
    );
    // The room the failed start held is free again.
    let again = sandbox();
    node.engine()
        .create_with_options(node.boot_request(again), options)
        .unwrap();
}

#[test]
fn a_node_with_no_mount_plane_refuses_live_mounts_as_infeasible() {
    let node = FakeNode::new();
    let error = node
        .engine()
        .create_with_options(
            node.boot_request(sandbox()),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap_err();
    assert_eq!(
        error.refusal().unwrap().code(),
        RefusalCode::NodeInfeasible,
        "{error}"
    );
}

#[test]
fn a_restore_binds_live_mounts_too() {
    let node = node(4);
    let source = node.create();
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    node.engine()
        .create_with_options(request, mounted(vec![live_mount("data", "/data", "vol-a")]))
        .unwrap();
    assert_eq!(node.guest.script.lock().mounted.len(), 1);
}

/// A node over a fresh adapter of `adapter`'s plane: what a restarted process holds before it
/// reads anything back.
fn restarted(node: &mut FakeNode, adapter: &std::sync::Arc<crate::subsystems::PlaneMounts>) {
    let fresh = std::sync::Arc::new(crate::subsystems::PlaneMounts::new(std::sync::Arc::clone(
        adapter.plane(),
    )));
    // The daemon reads the ledger back before inventory.
    fresh.recover().unwrap();
    node.mounts = Some(std::sync::Arc::clone(&fresh) as _);
    node.restart();
}

#[test]
fn a_paused_sandbox_s_live_mounts_and_their_policy_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    node.engine()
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
    // The pause released the servers: the ledger holds nothing of the sandbox now.
    assert!(adapter.plane().ledger().attachments().unwrap().is_empty());
    let before = node.guest.script.lock().mounted.len();
    restarted(&mut node, &adapter);
    // The resume acquires the live mounts again from the row, and the guest mounts them.
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(node.guest.script.lock().mounted.len(), before + 1);
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
}

#[test]
fn a_pause_under_remount_on_resume_releases_the_servers_after_its_capture() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
    node.engine()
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
    // The capture stopped the VM: its mounts' servers uploaded what they held and stopped.
    assert!(adapter.plane().ledger().attachments().unwrap().is_empty());
    assert!(adapter.plane().ledger().sessions().unwrap().is_empty());
    // The sandbox kept its room: its resume here acquires them again.
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
}

#[test]
fn a_running_sandbox_s_capture_policy_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
    options.mounts.live_fs = Some(agentrun_mounts::LiveFsCapture::RemountOnResume);
    node.engine()
        .create_with_options(node.boot_request(id), options)
        .unwrap();
    let fresh = std::sync::Arc::new(crate::subsystems::PlaneMounts::new(std::sync::Arc::clone(
        adapter.plane(),
    )));
    fresh.recover().unwrap();
    // The ledger keeps no policy: read back alone, the sandbox takes the default.
    assert_eq!(
        fresh.policy_of(&id),
        Some(agentrun_mounts::LiveFsCapture::DetachOnPause)
    );
    node.mounts = Some(std::sync::Arc::clone(&fresh) as _);
    node.restart();
    assert_eq!(
        fresh.policy_of(&id),
        Some(agentrun_mounts::LiveFsCapture::RemountOnResume),
        "the row restores the policy its start named"
    );
}

#[test]
fn the_mounts_of_a_sandbox_whose_row_went_are_torn_down_at_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 1);
    let mut node = FakeNode::with_mounts(TemplateHooks::default(), adapter.clone() as _);
    let id = sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            mounted(vec![live_mount("data", "/data", "vol-a")]),
        )
        .unwrap();
    // The row goes while nothing tears its mounts down (a crash between the two).
    node.engine()
        .store()
        .shard_for(&id)
        .write(agentrun_node_store::WriterUse::Step, |txn| {
            txn.delete_row(&id)
        })
        .unwrap();
    assert_eq!(adapter.plane().ledger().attachments().unwrap().len(), 1);
    restarted(&mut node, &adapter);
    assert!(adapter.plane().ledger().attachments().unwrap().is_empty());
}

#[test]
fn a_cold_boot_takes_its_class_age_and_only_a_restored_best_effort_guest_is_told_its_own() {
    use agentrun_domain::SandboxClass;
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.classes.best_effort.reclaim_min_age_ms = 4_000;
        settings.classes.latency_sensitive.reclaim_min_age_ms = 20_000;
    });
    let source = node.create();
    let mut best_effort = node.boot_request(sandbox());
    best_effort.class = SandboxClass::BestEffort;
    node.engine().create(best_effort).unwrap();
    let ages: Vec<u64> = node
        .host
        .boot_lines()
        .iter()
        .map(|line| line.reclaim_min_age_ms)
        .collect();
    assert_eq!(
        ages,
        [20_000, 4_000],
        "each cold boot carries its class's age"
    );
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let mut restored = Vec::new();
    for class in [SandboxClass::BestEffort, SandboxClass::LatencySensitive] {
        let id = sandbox();
        let mut request = node.boot_request(id);
        request.class = class;
        request.source = crate::StartSource::Checkpoint {
            artifact_id: artifact,
        };
        node.engine().create(request).unwrap();
        restored.push(id);
    }
    assert_eq!(
        node.guest.script.lock().reclaim_ages,
        [(restored[0], Some(4_000)), (restored[1], None)],
        "a latency-sensitive guest keeps the age its line booted with"
    );
    assert_eq!(node.host.boot_lines().len(), 2, "a restore boots no line");
}

#[test]
fn a_create_and_a_resume_are_hot_work_and_a_build_of_stock_is_not() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    assert_eq!(node.host.hot_work(), (1, 1, 1));
    node.engine()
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
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(node.host.hot_work(), (2, 2, 1));
    node.engine()
        .build_warm(crate::entry::warm::warm_request(
            node.boot_request(sandbox()),
            "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited",
        ))
        .unwrap();
    assert_eq!(
        node.host.hot_work(),
        (2, 2, 1),
        "a build of stock is not hot"
    );
}

#[test]
fn a_boot_logs_its_phases_in_order() {
    let node = FakeNode::new();
    let line = crate::testing::perf_line("vmm_create", || {
        node.engine().create(node.boot_request(sandbox())).unwrap();
    });
    assert_eq!(
        crate::testing::perf_parts(&line),
        [
            "preflight",
            "creating_commit",
            "mount",
            "network",
            "vmm_process",
            "rootfs_device_order",
            "boot",
            "create_network_activate",
            "create_resume",
            "readiness",
            "create_guest_setup",
            "running_commit",
        ]
    );
    assert!(
        crate::testing::perf_field(&line, "total_us").is_some(),
        "{line}"
    );
}

#[test]
fn a_restore_logs_its_phases_in_order_and_a_failed_one_its_operation() {
    let node = FakeNode::new();
    let source = sandbox();
    node.engine().create(node.boot_request(source)).unwrap();
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let restore = |id| {
        let mut request = node.boot_request(id);
        request.source = crate::StartSource::Checkpoint {
            artifact_id: artifact,
        };
        request
    };
    let line = crate::testing::perf_line("sandbox_restore", || {
        node.engine().create(restore(sandbox())).unwrap();
    });
    let parts = crate::testing::perf_parts(&line);
    let expected = [
        "preflight",
        "creating_commit",
        "mount",
        "validate",
        "network",
        "vmm_process",
        "rootfs_device_order",
        "memory_serving_start",
        "restore",
        "create_io_reconnect",
        "create_guest_resume",
        "create_network_activate",
        "create_resume",
        "readiness",
        "create_guest_setup",
        "running_commit",
    ];
    // The driver's steps are nested in its lap, where a driver times any.
    let laps: Vec<&String> = parts
        .iter()
        .filter(|part| !part.starts_with("vmm_") || part.as_str() == "vmm_process")
        .collect();
    assert_eq!(laps, expected, "{line}");

    // A restore the driver refuses still reports its operation.
    node.host
        .inject(FakeFault::RestoreFails(Disposition::NotApplied));
    let failed = crate::testing::perf_line("sandbox_restore", || {
        let _ = node.engine().create(restore(sandbox()));
    });
    assert!(
        crate::testing::perf_field(&failed, "total_us").is_some(),
        "{failed}"
    );
}

#[test]
fn a_kill_logs_its_phases_in_order() {
    let node = FakeNode::new();
    let id = sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    let line = crate::testing::perf_line("vmm_kill", || {
        let _ = node.engine().kill(id, mutation());
    });
    assert_eq!(
        crate::testing::perf_parts(&line),
        [
            "kill_journal",
            "kill_vmm",
            "network_release",
            "ended_commit"
        ]
    );
}

fn rate(bytes: Option<u64>, ops: Option<u64>, burst: u32) -> agentrun_domain::TokenRate {
    agentrun_domain::TokenRate::new(bytes, ops, burst).unwrap()
}

#[test]
fn a_ceiling_fills_only_the_rates_a_create_leaves_out() {
    let ceiling = agentrun_node_config::ClassLimits {
        disk_mib_per_sec: Some(10),
        disk_iops: Some(100),
        egress_mbit_per_sec: Some(8),
        egress_packets_per_sec: None,
        burst_secs: 5,
    };
    let asked = agentrun_domain::SandboxLimits::new(Some(rate(Some(1 << 20), None, 30)), None);
    let limits = super::capped_limits(&ceiling, 2, &asked).unwrap();
    let disk = limits.disk().unwrap();
    assert_eq!(
        (
            disk.bytes_per_sec(),
            disk.operations_per_sec(),
            disk.burst_secs()
        ),
        (Some(1 << 20), Some(200), 30)
    );
    let egress = limits.egress().unwrap();
    assert_eq!(
        (
            egress.bytes_per_sec(),
            egress.operations_per_sec(),
            egress.burst_secs()
        ),
        (Some(2_000_000), None, 5)
    );
    let eleven = agentrun_domain::SandboxLimits::new(Some(rate(Some(11 << 20), None, 30)), None);
    assert!(super::capped_limits(&ceiling, 1, &eleven).is_err());
    assert!(super::capped_limits(&ceiling, 2, &eleven).is_ok());
}

#[test]
fn a_class_s_ceilings_limit_a_create_per_vcpu_and_refuse_a_rate_above_them() {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.classes.best_effort.limits = agentrun_node_config::ClassLimits {
            disk_mib_per_sec: Some(20),
            burst_secs: 1,
            ..agentrun_node_config::ClassLimits::DEFAULT
        };
    });
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.class = agentrun_domain::SandboxClass::BestEffort;
    let created = node.engine().create(request.clone()).unwrap();
    let vcpus = created.sandbox.size().vcpus();
    let disk = created.sandbox.entry().record.limits().disk().unwrap();
    assert_eq!(
        disk.bytes_per_sec(),
        Some(20 * (1 << 20) * u64::from(vcpus))
    );
    assert_eq!(disk.burst_secs(), 1);
    let backend = created.sandbox.backend_id().unwrap();
    assert_eq!(
        node.host.description(backend).unwrap().spec().limits.disk(),
        Some(disk)
    );
    // A rate above the ceiling is refused.
    let mut above = node.boot_request(sandbox());
    above.class = agentrun_domain::SandboxClass::BestEffort;
    above.limits = agentrun_domain::SandboxLimits::new(
        Some(rate(Some((20 * u64::from(vcpus) + 1) << 20), None, 30)),
        None,
    );
    assert!(node.engine().create(above).is_err());
    // A latency-sensitive create, whose class sets no ceiling, keeps its own.
    let free = node.engine().create(node.boot_request(sandbox())).unwrap();
    assert_eq!(free.sandbox.entry().record.limits().disk(), None);
}

#[test]
fn a_restore_and_its_resume_run_at_the_sandbox_s_class_and_limits_not_the_checkpoint_s() {
    let node = FakeNode::new();
    let source = sandbox();
    node.engine().create(node.boot_request(source)).unwrap();
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    request.class = agentrun_domain::SandboxClass::BestEffort;
    let asked = agentrun_domain::SandboxLimits::new(Some(rate(Some(4 << 20), None, 30)), None);
    request.limits = asked;
    let restored = node.engine().create(request).unwrap();
    let spec = |backend| node.host.description(backend).unwrap().spec().clone();
    let first = spec(restored.sandbox.backend_id().unwrap());
    assert_eq!(first.priority, agentrun_domain::SandboxClass::BestEffort);
    assert_eq!(first.limits, asked);
    node.engine()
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
    let resumed = node.engine().resume(id, mutation()).unwrap();
    let again = spec(resumed.backend_id().unwrap());
    assert_eq!(again.priority, agentrun_domain::SandboxClass::BestEffort);
    assert_eq!(again.limits, asked);
    // An unlimited restore of the same checkpoint runs unlimited.
    let mut unlimited = node.boot_request(sandbox());
    unlimited.source = crate::StartSource::Checkpoint {
        artifact_id: artifact,
    };
    let free = node.engine().create(unlimited).unwrap();
    assert_eq!(
        spec(free.sandbox.backend_id().unwrap()).limits,
        agentrun_domain::SandboxLimits::UNLIMITED
    );
}

#[test]
fn the_guest_setup_times_its_hook_mounts_and_environment_within_it() {
    let dir = tempfile::tempdir().unwrap();
    let node = FakeNode::with_mounts(
        TemplateHooks {
            after_restore: true,
            ..TemplateHooks::default()
        },
        live_mounts(dir.path(), 4),
    );
    // A boot with a live mount and an environment: the mounts, then the environment, both
    // within the guest's setup.
    let line = crate::testing::perf_line("vmm_create", || {
        let mut options = mounted(vec![live_mount("data", "/data", "vol-a")]);
        options.environment.insert("A".to_owned(), "1".to_owned());
        node.engine()
            .create_with_options(node.boot_request(sandbox()), options)
            .unwrap();
    });
    let parts = crate::testing::perf_parts(&line);
    let at = |part: &str| {
        parts
            .iter()
            .position(|name| name == part)
            .unwrap_or_else(|| panic!("{part} is not in {parts:?}"))
    };
    assert!(at("readiness") < at("create_live_mounts"), "{parts:?}");
    assert!(
        at("create_live_mounts") < at("create_environment"),
        "{parts:?}"
    );
    assert!(
        at("create_environment") < at("create_guest_setup"),
        "{parts:?}"
    );
    assert!(
        !parts.iter().any(|name| name == "create_scratch_mount"),
        "no scratch disk"
    );
    assert_eq!(
        parts
            .iter()
            .filter(|name| *name == "create_live_mounts")
            .count(),
        1,
        "the live mounts are recorded once"
    );

    // A restore runs the template's `after_restore` hook within its setup.
    let source = node.create();
    let artifact = node
        .engine()
        .snapshot(
            source,
            crate::SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let line = crate::testing::perf_line("sandbox_restore", || {
        let mut request = node.boot_request(sandbox());
        request.source = crate::StartSource::Checkpoint {
            artifact_id: artifact,
        };
        node.engine().create(request).unwrap();
    });
    let parts = crate::testing::perf_parts(&line);
    let hook = parts.iter().position(|name| name == "create_after_restore");
    let setup = parts.iter().position(|name| name == "create_guest_setup");
    assert!(hook.is_some() && hook < setup, "{parts:?}");
}
