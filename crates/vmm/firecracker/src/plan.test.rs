use agentrun_domain::{SandboxLimits, TokenRate};
use agentrun_vmm_ir::test_support::{linux_spec, networked_spec, resizable_spec};
use agentrun_vmm_ir::{BlockSize, DataDisk, HostPath, OverlayTransport};

use super::*;

const OPTIONS: DriveOptions = DriveOptions {
    raw_engine: DriveEngine::Async,
    discard: true,
    opt_io_blocks: 128,
    disk_queues: 4,
};

fn deltas(path: &std::path::Path) -> Result<bool> {
    Ok(path.to_string_lossy().ends_with(".cow"))
}

fn boot(description: &VmDescription) -> Vec<ApiCall> {
    boot_calls(
        BootInputs {
            description,
            kernel: "/kernels/vmlinux",
            boot_args: "console=off quiet",
            boot_line: BootLine::default(),
            cpu_template: None,
            track_dirty_pages: true,
            drives: OPTIONS,
        },
        &deltas,
    )
    .unwrap()
}

#[test]
fn a_writable_drive_whose_file_cannot_be_told_starts_no_vm() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let inputs = BootInputs {
        description: &description,
        kernel: "/kernels/vmlinux",
        boot_args: "",
        boot_line: BootLine::default(),
        cpu_template: None,
        track_dirty_pages: false,
        drives: OPTIONS,
    };
    boot_calls(inputs, &crate::capture::is_delta).unwrap_err();
}

#[test]
fn a_boot_sends_its_requests_in_order() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let paths: Vec<String> = boot(&description).iter().map(ApiCall::path).collect();
    assert_eq!(
        paths,
        [
            "/machine-config",
            "/boot-source",
            "/drives/d0",
            "/drives/d1",
            "/drives/d2",
            "/drives/d3",
            "/vsock",
            "/balloon",
            "/actions",
        ]
    );
}

#[test]
fn the_machine_and_the_drives_follow_the_description() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let calls = boot(&description);
    assert_eq!(
        calls[0],
        ApiCall::MachineConfig(MachineConfig {
            vcpu_count: 2,
            mem_size_mib: 2048,
            smt: false,
            track_dirty_pages: true
        })
    );
    let ApiCall::Drive(tools) = &calls[2] else {
        panic!("{:?}", calls[2])
    };
    assert!(tools.is_root_device && tools.is_read_only);
    assert_eq!(tools.io_engine, DriveEngine::Async);
    assert_eq!(tools.path_on_host, "d0");
    assert!(!tools.discard && tools.num_queues.is_none() && tools.rate_limiter.is_none());
    assert_eq!(tools.blk_size, 4096);
    assert_eq!(tools.topology.opt_io_size, 128);
    let ApiCall::Drive(root) = &calls[3] else {
        panic!("{:?}", calls[3])
    };
    assert_eq!(root.io_engine, DriveEngine::LocalCow);
    assert!(!root.is_read_only && root.discard && !root.is_root_device);
    assert_eq!(root.num_queues, Some(2));
    let ApiCall::Vsock(vsock) = &calls[6] else {
        panic!()
    };
    assert_eq!(vsock.uds_path, "vmm/vsock.sock");
    assert_eq!(vsock.guest_cid, 3);
    let ApiCall::Balloon(balloon) = &calls[7] else {
        panic!()
    };
    assert!(balloon.deflate_on_oom && balloon.free_page_reporting && balloon.free_page_hinting);
    assert_eq!(balloon.amount_mib, 0);
}

#[test]
fn the_command_line_adds_what_the_layout_fixes_then_the_nodes_words() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let line =
        kernel_command_line(&description, "console=off quiet", &BootLine::default()).unwrap();
    assert_eq!(
        line,
        "console=off quiet init=/agentrun/init agentrun_root=block:/dev/vdb agentrun_disk_atime=noatime \
         agentrun_lower=/dev/vdc agentrun_lower_devices=/dev/vdd damon_reclaim.enabled=Y \
         damon_reclaim.min_age=30000000 damon_reclaim.quota_ms=20 damon_reclaim.quota_sz=1073741824 \
         damon_reclaim.quota_reset_interval_ms=500 damon_reclaim.wmarks_high=990 \
         damon_reclaim.wmarks_mid=990 damon_reclaim.wmarks_low=200 \
         damon_reclaim.wmarks_interval=1000000 damon_reclaim.skip_anon=Y \
         damon_reclaim.monitor_region_start=4096 damon_reclaim.monitor_region_end=2147483648 \
         page_reporting.page_reporting_order=6 mitigations=off nowatchdog selinux=0 debugfs=off \
         nopvspin"
    );
    let resizable = VmDescription::new(resizable_spec("/d").unwrap()).unwrap();
    let best_effort = BootLine {
        reclaim_min_age_ms: 5_000,
        ..BootLine::default()
    };
    let line = kernel_command_line(&resizable, "", &best_effort).unwrap();
    assert!(line.contains("maxcpus=2"), "{line}");
    assert!(
        line.contains("memhp_default_state=online_movable"),
        "{line}"
    );
    assert!(line.contains("agentrun_reclaim_min_age_ms=5000"), "{line}");
    assert!(!line.contains("damon_reclaim."), "{line}");
}

#[test]
fn the_command_line_names_the_shared_memory_size_a_vm_asks_for() {
    let mut spec = linux_spec("/d").unwrap();
    let line = |spec: &agentrun_vmm_ir::VmSpec| {
        let description = VmDescription::new(spec.clone()).unwrap();
        kernel_command_line(&description, "console=off", &BootLine::default()).unwrap()
    };
    assert!(!line(&spec).contains("agentrun_dev_shm"), "the guest's own");
    spec.dev_shm_mib = Some(200);
    let asked = line(&spec);
    assert!(
        asked.contains(" agentrun_disk_atime=noatime agentrun_dev_shm=200 agentrun_lower="),
        "{asked}"
    );
}

#[test]
fn the_nodes_words_leave_out_what_the_base_names() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let base = "console=off damon_reclaim.min_age=60000000 page_reporting.page_reporting_order=8 \
                nmi_watchdog=1 selinux=1";
    let line = kernel_command_line(&description, base, &BootLine::default()).unwrap();
    assert_eq!(line.matches("damon_reclaim.min_age=").count(), 1, "{line}");
    assert_eq!(line.matches("page_reporting_order=").count(), 1, "{line}");
    assert!(
        !line.contains("nowatchdog") && !line.contains("selinux=0"),
        "{line}"
    );
    assert!(
        line.ends_with("mitigations=off debugfs=off nopvspin"),
        "{line}"
    );
}

#[test]
fn android_arm_and_sentry_guests_take_their_own_features() {
    let mut android = linux_spec("/d").unwrap();
    android.runtime.os = GuestOs::Android;
    let android = VmDescription::new(android).unwrap();
    let line = kernel_command_line(&android, "", &BootLine::default()).unwrap();
    assert!(
        line.ends_with(
            "agentrun_android=1 damon_reclaim.enabled=Y damon_reclaim.min_age=30000000 \
                        damon_reclaim.quota_ms=20 damon_reclaim.quota_sz=1073741824 \
                        damon_reclaim.quota_reset_interval_ms=500 damon_reclaim.wmarks_high=990 \
                        damon_reclaim.wmarks_mid=990 damon_reclaim.wmarks_low=200 \
                        damon_reclaim.wmarks_interval=1000000 damon_reclaim.skip_anon=Y \
                        damon_reclaim.monitor_region_start=4096 \
                        damon_reclaim.monitor_region_end=2147483648 \
                        page_reporting.page_reporting_order=6 mitigations=off nowatchdog nopvspin"
        ),
        "{line}"
    );
    let mut arm = linux_spec("/d").unwrap();
    arm.runtime.architecture = agentrun_vmm_ir::GuestArch::Aarch64;
    let arm = VmDescription::new(arm).unwrap();
    let line = kernel_command_line(&arm, "", &BootLine::default()).unwrap();
    assert!(
        line.ends_with(
            "damon_reclaim.monitor_region_start=2147483648 \
             damon_reclaim.monitor_region_end=4294967296 \
             page_reporting.page_reporting_order=6 mitigations=off nowatchdog selinux=0 debugfs=off"
        ),
        "{line}"
    );
    let mut sentry = linux_spec("/d").unwrap();
    sentry.sentry = true;
    let sentry = VmDescription::new(sentry).unwrap();
    let line = kernel_command_line(
        &sentry,
        "console=off aspace=on ia32_emulation=off oops=panic",
        &BootLine::default(),
    )
    .unwrap();
    assert!(!line.contains("mitigations=off"), "{line}");
    assert!(
        line.ends_with("nowatchdog selinux=0 debugfs=off nopvspin"),
        "{line}"
    );
}

#[test]
fn a_command_line_past_firecrackers_bound_is_refused() {
    let description = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    let base = "x".repeat(MAX_CMDLINE_BYTES);
    assert!(kernel_command_line(&description, &base, &BootLine::default()).is_err());
}

#[test]
fn a_resizable_boot_confines_its_vcpus_and_plugs_its_region() {
    let description = VmDescription::new(resizable_spec("/d").unwrap()).unwrap();
    let calls = boot(&description);
    assert_eq!(calls[1], ApiCall::VcpuCgroup(VcpuCgroup { confine: true }));
    assert_eq!(
        calls[2],
        ApiCall::HotplugMemory(HotplugMemory {
            total_size_mib: 2048,
            block_size_mib: 2,
            slot_size_mib: 128
        })
    );
    let ApiCall::MachineConfig(machine) = &calls[0] else {
        panic!()
    };
    assert_eq!(machine.vcpu_count, 4);
}

#[test]
fn a_nic_takes_its_inherited_queue_and_the_egress_limit() {
    let mut spec = networked_spec("/d").unwrap();
    spec.limits = SandboxLimits::new(None, Some(TokenRate::new(Some(1000), None, 2).unwrap()));
    let description = VmDescription::new(spec).unwrap();
    let calls = boot(&description);
    let nic = calls
        .iter()
        .find_map(|call| match call {
            ApiCall::NetworkInterface(nic) => Some(nic.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(nic.iface_id, "eth0");
    assert_eq!(nic.host_dev_name, "fd:3");
    assert_eq!(nic.guest_mac, "02:00:00:00:00:01");
    assert_eq!(nic.tx_rate_limiter.unwrap().bandwidth.size, 2000);
}

#[test]
fn pmem_images_are_linked_and_named() {
    let mut spec = linux_spec("/d").unwrap();
    if let Some(overlay) = spec.overlay.as_mut() {
        overlay.transport = OverlayTransport::Pmem;
    }
    let description = VmDescription::new(spec).unwrap();
    let calls = boot(&description);
    let ids: Vec<(String, String)> = calls
        .iter()
        .filter_map(|call| match call {
            ApiCall::Pmem(pmem) => Some((pmem.id.clone(), pmem.path_on_host.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        ids,
        [
            ("lower".to_string(), "pmem-lower".to_string()),
            ("layer_1".to_string(), "pmem-layer_1".to_string())
        ]
    );
    let names: Vec<String> = links(&description.layout())
        .into_iter()
        .map(|l| l.name)
        .collect();
    assert_eq!(names, ["d0", "d1", "pmem-lower", "pmem-layer_1"]);
}

#[test]
fn a_read_only_extra_disk_keeps_its_absolute_path() {
    let mut spec = linux_spec("/d").unwrap();
    spec.data_disks = vec![DataDisk {
        path: HostPath::new("/data/extra.img").unwrap(),
        size_bytes: 1 << 20,
        read_only: true,
        scratch: false,
        keeps_versions: false,
        block_size: BlockSize::B4096,
    }];
    let description = VmDescription::new(spec).unwrap();
    let layout = description.layout();
    let extra = layout.drives().last().unwrap();
    assert_eq!(drive_path(extra), "/data/extra.img");
    assert!(
        !links(&layout)
            .iter()
            .any(|link| link.name == drive_link(extra.index))
    );
}

#[test]
fn a_restore_sends_its_requests_up_to_the_load() {
    let description = VmDescription::new(networked_spec("/d").unwrap()).unwrap();
    let calls = restore_calls(&RestoreInputs {
        description: &description,
        pagemap: true,
        layers: Some(2),
        advice: Some(ReadAdvice::Random),
        state: format!("/data/deltas/vms/vm1/{RESTORE_STATE}"),
        memory: LoadMemory::File {
            path: "/base".into(),
            runs: Some(vec![[0, 4096]]),
        },
        track_dirty_pages: true,
    });
    let paths: Vec<String> = calls.iter().map(ApiCall::path).collect();
    assert_eq!(
        paths,
        [
            "/written-pages",
            "/memory-layers",
            "/memory-read-advice",
            "/snapshot/load"
        ]
    );
    let ApiCall::SnapshotLoad(load) = calls.last().unwrap() else {
        panic!()
    };
    // The state file by its whole path, linked into the VM's delta directory: never a name the
    // VMM resolves against its run directory.
    assert_eq!(load.snapshot_path, "/data/deltas/vms/vm1/restore.vmstate");
    assert!(!load.resume_vm);
    assert_eq!(load.huge_pages, HugePages::None);
    assert_eq!(load.vsock_override.uds_path, VSOCK_MADE_AT);
    assert_eq!(
        load.network_overrides,
        vec![NetworkOverride {
            iface_id: "eth0".into(),
            host_dev_name: "fd:3".into()
        }]
    );
    assert_eq!(load.mem_runs, Some(vec![[0, 4096]]));
    assert_eq!(load.mem_backend.backend_type, MemBackendType::File);
}

#[test]
fn reconnect_writes_only_the_limiters_either_side_has() {
    let mut spec = linux_spec("/d").unwrap();
    let rate = TokenRate::new(Some(10), None, 1).unwrap();
    spec.limits = SandboxLimits::new(Some(rate), None);
    let description = VmDescription::new(spec).unwrap();
    let calls = reconnect_calls(&description, &SandboxLimits::UNLIMITED);
    // One writable drive: the root.
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].path(), "/drives/d1");
    let none = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    assert!(reconnect_calls(&none, &SandboxLimits::UNLIMITED).is_empty());
    let from_checkpoint = reconnect_calls(&none, &SandboxLimits::new(Some(rate), None));
    let ApiCall::PatchDrive(update) = &from_checkpoint[0] else {
        panic!()
    };
    assert_eq!(
        update.rate_limiter,
        Some(crate::api::model::RateLimiter::EMPTY)
    );
}

#[test]
fn a_restore_at_the_checkpoints_limits_writes_no_limiter_and_a_live_change_writes_them() {
    let mut spec = networked_spec("/d").unwrap();
    let rate = TokenRate::new(Some(10), None, 1).unwrap();
    spec.limits = SandboxLimits::new(Some(rate), Some(rate));
    let limits = spec.limits;
    let description = VmDescription::new(spec).unwrap();
    assert!(reconnect_calls(&description, &limits).is_empty());
    let live: Vec<String> = limiter_calls(&description, &limits, &limits)
        .iter()
        .map(ApiCall::path)
        .collect();
    assert!(live.contains(&"/drives/d1".to_string()), "{live:?}");
    assert!(
        live.contains(&"/network-interfaces/eth0".to_string()),
        "{live:?}"
    );
}
