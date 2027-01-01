use std::path::Path;

use agentrun_domain::{SandboxLimits, TokenRate};
use agentrun_vmm_ir::test_support::{linux_spec, networked_spec, resizable_spec};
use agentrun_vmm_ir::{
    GuestArch, GuestBoot, GuestOs, GuestRuntime, OverlayTransport, VmDescription,
};

use super::*;

fn translation<'a>(run_dir: &'a Path) -> Translation<'a> {
    Translation {
        run_dir,
        vsock_socket: run_dir.join("vmm/vsock.sock"),
        kernel: Some(Path::new("/k/vmlinux")),
        firmware: None,
        boot_args: "console=off panic=1",
        boot_line: BootLine::default(),
        cpu_profile: None,
        max_phys_bits: Some(46),
        disk_queues: 4,
        optimal_io_bytes: 524_288,
        guest_flush: false,
        free_page_reporting: true,
        desktop: None,
    }
}

#[test]
fn a_linux_guest_translates_its_layout() {
    let description = VmDescription::new(linux_spec("/c").unwrap()).unwrap();
    let config = vm_config(&description, &translation(Path::new("/r"))).unwrap();
    assert_eq!(config.disks.len(), 4);
    assert_eq!(config.disks[0].path, Path::new("/c/tools.erofs"));
    assert!(config.disks[0].readonly);
    assert_eq!(config.disks[1].path, Path::new("/r/drive-1"));
    assert_eq!(config.disks[1].image_type, ImageType::LocalCow);
    // A read-only image takes no discard; the writable disk gives back what its guest discards.
    assert!(!config.disks[0].sparse);
    assert!(config.disks[1].sparse);
    assert_eq!(config.disks[2].path, Path::new("/c/lower-0.erofs"));
    assert_eq!(config.cpus.max_phys_bits, Some(46));
    assert!(config.balloon.is_some());
    assert!(config.pmem.is_empty());
    assert_eq!(writable_drives(&description).len(), 1);
    assert_eq!(
        writer_of(&description, &writable_drives(&description)[0]),
        Path::new("/c/drive-0.cow")
    );
}

#[test]
fn pmem_lowers_and_limits_translate() {
    let mut spec = networked_spec("/c").unwrap();
    if let Some(overlay) = spec.overlay.as_mut() {
        overlay.transport = OverlayTransport::Pmem;
    }
    let rate = TokenRate::new(Some(10 << 20), None, 3).unwrap();
    spec.limits = SandboxLimits::new(Some(rate), Some(rate));
    spec.free_page_hinting = false;
    let description = VmDescription::new(spec).unwrap();
    let config = vm_config(&description, &translation(Path::new("/r"))).unwrap();
    assert_eq!(config.pmem.len(), 2);
    assert!(config.pmem.iter().all(|p| p.discard_writes));
    assert_eq!(config.disks.len(), 2);
    let limiter = config.disks[1].rate_limiter_config.unwrap();
    assert_eq!(
        limiter.bandwidth,
        Some(TokenBucket {
            size: 30 << 20,
            refill_time: 3000
        })
    );
    assert_eq!(limiter.ops, None);
    assert!(config.disks[0].rate_limiter_config.is_none());
    assert!(config.balloon.is_none());
    let nics = nic_configs(&description);
    assert_eq!(nics.len(), 1);
    assert!(nics[0].0.tx_rate_limit_only);
    assert_eq!(nics[0].1, 1);
    let cmdline = config.payload.cmdline.unwrap();
    assert!(
        cmdline.contains(
            "agentrun_lower=/dev/pmem0 agentrun_lower_devices=/dev/pmem1 agentrun_lower_dax=1"
        ),
        "{cmdline}"
    );
}

#[test]
fn a_boot_and_a_restore_name_the_same_pmem_configs() {
    let mut spec = networked_spec("/c").unwrap();
    if let Some(overlay) = spec.overlay.as_mut() {
        overlay.transport = OverlayTransport::Pmem;
    }
    let description = VmDescription::new(spec).unwrap();
    let config = vm_config(&description, &translation(Path::new("/r"))).unwrap();
    let pmem = pmem_configs(&description.layout());
    assert_eq!(pmem.len(), 2);
    assert_eq!(pmem, config.pmem);
    assert_eq!(
        pmem.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["pmem0", "pmem1"]
    );
}

#[test]
fn the_command_line_is_bounded_and_ordered() {
    let description = VmDescription::new(resizable_spec("/c").unwrap()).unwrap();
    let line = kernel_cmdline(&description, "console=off", &BootLine::default()).unwrap();
    assert_eq!(
        line,
        "console=off maxcpus=2 memhp_default_state=online_movable root=/dev/vda ro \
         init=/agentrun/init agentrun_root=block:/dev/vdb agentrun_disk_atime=noatime agentrun_lower=/dev/vdc \
         agentrun_lower_devices=/dev/vdd agentrun_reclaim_min_age_ms=30000 \
         page_reporting.page_reporting_order=6 mitigations=off nowatchdog selinux=0 debugfs=off \
         nopvspin"
    );
    let long = "x".repeat(MAX_CMDLINE_BYTES);
    assert!(kernel_cmdline(&description, &long, &BootLine::default()).is_err());
}

#[test]
fn the_command_line_names_the_shared_memory_size_a_vm_asks_for() {
    let mut spec = linux_spec("/c").unwrap();
    let line = |spec: &agentrun_vmm_ir::VmSpec| {
        let description = VmDescription::new(spec.clone()).unwrap();
        kernel_cmdline(&description, "console=off", &BootLine::default()).unwrap()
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
fn the_driver_renders_the_root_and_drops_any_the_base_names() {
    let description = VmDescription::new(linux_spec("/c").unwrap()).unwrap();
    // The default base names no root: the tools drive, the first, is the read-only root.
    let line = kernel_cmdline(
        &description,
        "console=off reboot=k panic=1 quiet",
        &BootLine::default(),
    )
    .unwrap();
    assert!(
        line.starts_with(
            "console=off reboot=k panic=1 quiet root=/dev/vda ro init=/agentrun/init "
        ),
        "{line}"
    );
    // A base written for an earlier node names a root of its own: dropped, not refused.
    let line = kernel_cmdline(
        &description,
        "console=off panic=1 root=/dev/vdb rw rootflags=data=ordered ro rootwait",
        &BootLine::default(),
    )
    .unwrap();
    let words: Vec<&str> = line.split(' ').collect();
    assert_eq!(
        words[..5],
        ["console=off", "panic=1", "rootwait", "root=/dev/vda", "ro"]
    );
    assert_eq!(words.iter().filter(|w| w.starts_with("root=")).count(), 1);
    assert!(
        !words
            .iter()
            .any(|w| *w == "rw" || w.starts_with("rootflags="))
    );
    assert_eq!(words.iter().filter(|w| **w == "ro").count(), 1);
}

#[test]
fn a_fixed_guest_takes_the_reclaim_of_its_class_and_range() {
    let mut spec = linux_spec("/c").unwrap();
    spec.runtime.architecture = GuestArch::Aarch64;
    let description = VmDescription::new(spec).unwrap();
    let best_effort = BootLine {
        reclaim_min_age_ms: 5_000,
        ..BootLine::default()
    };
    let line = kernel_cmdline(&description, "console=off", &best_effort).unwrap();
    assert!(
        line.ends_with(
            "agentrun_lower_devices=/dev/vdd damon_reclaim.enabled=Y \
             damon_reclaim.min_age=5000000 damon_reclaim.quota_ms=20 \
             damon_reclaim.quota_sz=1073741824 damon_reclaim.quota_reset_interval_ms=500 \
             damon_reclaim.wmarks_high=990 damon_reclaim.wmarks_mid=990 \
             damon_reclaim.wmarks_low=200 damon_reclaim.wmarks_interval=1000000 \
             damon_reclaim.skip_anon=Y damon_reclaim.monitor_region_start=2147483648 \
             damon_reclaim.monitor_region_end=4294967296 page_reporting.page_reporting_order=6 \
             mitigations=off nowatchdog selinux=0 debugfs=off"
        ),
        "{line}"
    );
    let kept = BootLine {
        kernel_features: agentrun_vmm_driver::KernelFeatures {
            lockup_detector: true,
            ..agentrun_vmm_driver::KernelFeatures::default()
        },
        ..BootLine::default()
    };
    let line = kernel_cmdline(
        &description,
        "console=off damon_reclaim.enabled=N page_reporting.page_reporting_order=9 debugfs=on",
        &kept,
    )
    .unwrap();
    assert!(!line.contains("damon_reclaim.enabled=Y"), "{line}");
    assert!(line.contains("damon_reclaim.min_age=30000000"), "{line}");
    assert_eq!(line.matches("page_reporting_order").count(), 1, "{line}");
    assert!(line.ends_with("mitigations=off selinux=0"), "{line}");
}

#[test]
fn a_firmware_guest_needs_firmware_and_a_macos_one_desktop_devices() {
    let mut spec = linux_spec("/c").unwrap();
    spec.runtime = GuestRuntime {
        os: GuestOs::Windows,
        architecture: GuestArch::X86_64,
        boot: GuestBoot::Uefi,
    };
    spec.overlay = None;
    spec.root = agentrun_vmm_ir::Root::Block {
        layout: agentrun_vmm_ir::RootLayout::WholeDisk,
        backing: agentrun_vmm_ir::RootBacking::LocalChain {
            writer: agentrun_vmm_ir::HostPath::new("/c/drive-0.cow").unwrap(),
            size_bytes: 1 << 30,
        },
        block_size: agentrun_vmm_ir::BlockSize::B512,
    };
    let windows = VmDescription::new(spec.clone()).unwrap();
    assert!(vm_config(&windows, &translation(Path::new("/r"))).is_err());
    let mut with = translation(Path::new("/r"));
    with.firmware = Some(Path::new("/fw/OVMF.fd"));
    let config = vm_config(&windows, &with).unwrap();
    assert!(config.cpus.kvm_hyperv);
    assert!(config.cpus.cpuid_overrides.is_empty());
    assert_eq!(config.disks[0].guest_block_size, 512);
    assert_eq!(config.disks[1].id, "d1");
    assert_eq!(config.disks[1].guest_block_size, 512);
    // A firmware guest has no command line, so it takes none of the node's words.
    assert!(config.payload.cmdline.is_none());
    spec.runtime.os = GuestOs::Macos;
    let mac = VmDescription::new(spec).unwrap();
    assert!(vm_config(&mac, &with).is_err());
    with.desktop = Some(DesktopDevices {
        framebuffer: "/d/fb".into(),
        framebuffer_bytes: 16 << 20,
        vmm_dir: "/r/vmm".into(),
    });
    let config = vm_config(&mac, &with).unwrap();
    assert_eq!(config.display.unwrap().size, 16 << 20);
    assert_eq!(config.input, with.desktop.as_ref().unwrap().inputs());
    assert!(!config.cpus.kvm_hyperv);
    // Its kernel reads the counters at each entry: it is told that there are none.
    assert_eq!(
        config.cpus.cpuid_overrides,
        [CpuidOverride::NO_PERFORMANCE_COUNTERS]
    );
}

#[test]
fn a_writable_disk_has_no_more_queues_than_the_guest_boots_vcpus() {
    // The VMM refuses `vm.boot` of a disk with more queues than boot vCPUs.
    let description = VmDescription::new(linux_spec("/c").unwrap()).unwrap();
    let vcpus = description.spec().boot.vcpus_max();
    let config = vm_config(&description, &translation(Path::new("/r"))).unwrap();
    for disk in &config.disks {
        assert!(
            disk.num_queues <= vcpus,
            "{} queues for {vcpus} vCPUs",
            disk.num_queues
        );
    }
    assert_eq!(disk_queues_for(4, 1), 1);
    assert_eq!(disk_queues_for(4, 2), 2);
    assert_eq!(disk_queues_for(4, 8), 4);
    assert_eq!(disk_queues_for(0, 8), 1);
}
