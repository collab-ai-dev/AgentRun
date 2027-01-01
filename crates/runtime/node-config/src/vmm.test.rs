use super::*;

fn keys(vmm: &VmmSettings) -> Vec<String> {
    let mut check = Check::default();
    vmm.check(&mut check);
    check.keys()
}

#[test]
fn the_defaults_are_the_documented_ones() {
    let v = VmmSettings::default();
    assert_eq!(v.backend, None);
    assert_eq!(v.capture_writes, CaptureWrites::Direct);
    let f = &v.firecracker;
    assert_eq!(
        (
            f.disk_queues,
            f.guest_disk_read_ahead_kib,
            f.burst_restores_at
        ),
        (4, 1_024, 10)
    );
    assert_eq!(f.written_pages, Choice::Auto);
    assert_eq!(f.memory_device, Choice::Auto);
    assert_eq!(f.discard_writable_drives, Choice::On);
    assert_eq!(f.kernel_features, KernelFeatures::default());
    assert!(!f.kernel_features.pv_spinlocks);
    assert_eq!(f.runtime.platform.os, GuestOs::Linux);
    let c = &v.cloud_hv;
    assert_eq!(
        (
            c.disk_queues,
            c.guest_disk_read_ahead_kib,
            c.burst_restores_at,
            c.guest_flush
        ),
        (4, 1_024, 10, false)
    );
    assert_eq!(c.api_ready_timeout_ms, 15_000);
}

#[test]
fn the_backend_is_required() {
    assert_eq!(keys(&VmmSettings::default()), ["vmm.backend"]);
    let simulated = VmmSettings {
        backend: Some(Backend::Simulated),
        ..VmmSettings::default()
    };
    assert!(keys(&simulated).is_empty());
}

#[test]
fn a_capture_through_the_page_cache_is_refused_where_the_vmm_writes_none() {
    let buffered = |backend| VmmSettings {
        backend: Some(backend),
        capture_writes: CaptureWrites::Buffered,
        ..VmmSettings::default()
    };
    let refused = |backend| {
        let keys = keys(&buffered(backend));
        keys.iter().any(|key| key == "vmm.capture_writes")
    };
    assert!(refused(Backend::CloudHv));
    assert!(!refused(Backend::Firecracker));
    assert!(!refused(Backend::Simulated));
}

#[test]
fn a_real_backend_names_its_binary_and_kernel() {
    let firecracker = VmmSettings {
        backend: Some(Backend::Firecracker),
        ..VmmSettings::default()
    };
    assert_eq!(
        keys(&firecracker),
        ["vmm.firecracker.binary", "vmm.firecracker.kernel"]
    );
    let mut named = firecracker;
    named.firecracker.binary = Some("/opt/agentrun/firecracker".into());
    named.firecracker.kernel = Some("vmlinux".into());
    assert_eq!(keys(&named), ["vmm.firecracker.kernel"]);
    named.firecracker.kernel = Some("/opt/agentrun/vmlinux".into());
    assert!(keys(&named).is_empty());
    let cloud_hv = VmmSettings {
        backend: Some(Backend::CloudHv),
        ..VmmSettings::default()
    };
    assert_eq!(
        keys(&cloud_hv),
        ["vmm.cloud_hv.binary", "vmm.cloud_hv.kernel"]
    );
}

#[test]
fn disk_queues_and_timeouts_are_bounded() {
    let base = VmmSettings {
        backend: Some(Backend::Simulated),
        ..VmmSettings::default()
    };
    for (queues, refused) in [(0, 2), (1, 0), (30, 0), (31, 1), (32, 2)] {
        let mut v = base.clone();
        v.firecracker.disk_queues = queues;
        v.cloud_hv.disk_queues = queues;
        assert_eq!(keys(&v).len(), refused, "{queues}");
    }
    let mut v = base;
    v.virtiofsd = Some("virtiofsd".into());
    v.firecracker.cpu_template_helper = Some("helper".into());
    v.firecracker.runtime.boot.kind = String::new();
    assert_eq!(keys(&v).len(), 3);
}

#[test]
fn backends_parse_from_their_spellings() {
    #[derive(serde::Deserialize)]
    struct Row {
        backend: Backend,
    }
    for (text, backend) in [
        ("firecracker", Backend::Firecracker),
        ("cloud-hv", Backend::CloudHv),
        ("simulated", Backend::Simulated),
        ("auto", Backend::Auto),
    ] {
        let row: Row = toml::from_str(&format!("backend = \"{text}\"")).unwrap();
        assert_eq!(row.backend, backend);
    }
    assert!(toml::from_str::<Row>("backend = \"qemu\"").is_err());
}

#[test]
fn each_backend_s_vmm_account_has_its_default_and_bounds() {
    let base = VmmSettings {
        backend: Some(Backend::Simulated),
        ..VmmSettings::default()
    };
    for account in [base.firecracker.account(), base.cloud_hv.account()] {
        assert_eq!(account.account_base, 1_879_048_192);
        assert_eq!(account.account_group, "agentrun-vmm");
        assert!(account.core_dumps, "core dumps are on by default");
    }
    assert!(keys(&base).is_empty());
    for (account_base, ok) in [
        (DEFAULT_ACCOUNT_BASE - 1, false),
        (DEFAULT_ACCOUNT_BASE, true),
        (ACCOUNT_BASE_MAX, true),
        (ACCOUNT_BASE_MAX + 1, false),
    ] {
        let mut v = base.clone();
        v.firecracker.account_base = account_base;
        assert_eq!(keys(&v).is_empty(), ok, "{account_base}");
        let mut v = base.clone();
        v.cloud_hv.account_base = account_base;
        assert_eq!(keys(&v).is_empty(), ok, "{account_base}");
    }
    // Every VMM's account stays below the invalid account.
    assert!(u64::from(ACCOUNT_BASE_MAX) + u64::from(PID_MAX) < u64::from(u32::MAX));
    for (group, ok) in [
        ("agentrun-vmm", true),
        ("_vmm2", true),
        ("", false),
        ("Vmm", false),
        ("9vmm", false),
        ("vmm group", false),
        (&"g".repeat(33)[..], false),
    ] {
        let mut v = base.clone();
        v.cloud_hv.account_group = group.to_owned();
        assert_eq!(
            keys(&v),
            if ok {
                Vec::<String>::new()
            } else {
                vec!["vmm.cloud_hv.account_group".to_owned()]
            },
            "{group}"
        );
    }
}

#[test]
fn the_account_keys_parse_under_each_backend() {
    let parsed: VmmSettings = toml::from_str(
        "backend = \"firecracker\"\n[firecracker]\naccount_base = 2000000000\naccount_group = \"vmms\"\ncore_dumps = false\n[cloud_hv]\ncore_dumps = false\n",
    )
    .unwrap();
    assert_eq!(parsed.firecracker.account_base, 2_000_000_000);
    assert_eq!(parsed.firecracker.account_group, "vmms");
    assert!(!parsed.firecracker.core_dumps);
    assert!(!parsed.cloud_hv.core_dumps);
    assert_eq!(parsed.cloud_hv.account_base, DEFAULT_ACCOUNT_BASE);
}

#[test]
fn the_tools_drives_are_absolute_paths() {
    let named = VmmSettings {
        backend: Some(Backend::Simulated),
        tools_drive: Some(PathBuf::from("tools.erofs")),
        tools_drive_envd: Some(PathBuf::from("/srv/tools-envd.erofs")),
        ..VmmSettings::default()
    };
    assert_eq!(keys(&named), ["vmm.tools_drive"]);
}

const FIRMWARE_SHA256: &str = "1111111111111111111111111111111111111111111111111111111111111111";

/// A node of Cloud Hypervisor whose guests are `os` booting UEFI, every key named.
fn uefi(os: GuestOs) -> VmmSettings {
    let mut vmm = VmmSettings {
        backend: Some(Backend::CloudHv),
        tools_drive: Some("/var/lib/agentrun/agent-disk.img".into()),
        ..VmmSettings::default()
    };
    vmm.cloud_hv.binary = Some("/opt/agentrun/cloud-hypervisor".into());
    vmm.cloud_hv.firmware = Some("/opt/agentrun/CLOUDHV.fd".into());
    vmm.cloud_hv.runtime = RuntimeSettings {
        platform: PlatformSettings {
            os,
            architecture: Some("x86_64".into()),
        },
        boot: BootSettings {
            kind: "uefi".into(),
            firmware: Some(FirmwareSettings {
                sha256: FIRMWARE_SHA256.into(),
                size_bytes: 4 << 20,
            }),
            firmware_state: Some("volatile".into()),
            disk: Some(SectorSettings {
                logical_sector_bytes: 512,
                physical_sector_bytes: 512,
            }),
            vm_shape: (os == GuestOs::Macos).then_some(VmShapeSettings {
                vcpus: 4,
                memory_mib: 8_192,
            }),
        },
    };
    vmm
}

#[test]
fn a_firmware_guest_s_boot_has_a_limit_and_another_has_none() {
    use std::time::Duration;
    const KEY: &str = "vmm.cloud_hv.guest_boot_timeout_secs";
    for (os, secs) in [(GuestOs::Windows, 300), (GuestOs::Macos, 600)] {
        let mut vmm = uefi(os);
        let limit = |vmm: &VmmSettings| vmm.cloud_hv.guest_boot_timeout();
        assert_eq!(limit(&vmm), Some(Duration::from_secs(secs)));
        for (named, taken) in [(119, false), (120, true), (3_600, true), (3_601, false)] {
            vmm.cloud_hv.guest_boot_timeout_secs = Some(named);
            assert_eq!(!keys(&vmm).contains(&KEY.to_owned()), taken, "{named}");
            assert_eq!(limit(&vmm), Some(Duration::from_secs(named)));
        }
    }
    let mut kernel = uefi(GuestOs::Windows);
    kernel.cloud_hv.runtime = RuntimeSettings::default();
    assert_eq!(kernel.cloud_hv.guest_boot_timeout(), None);
    kernel.cloud_hv.guest_boot_timeout_secs = Some(300);
    assert!(keys(&kernel).contains(&KEY.to_owned()));
}

#[test]
fn a_uefi_runtime_is_windows_or_macos_on_cloud_hypervisor_with_its_firmware() {
    for os in [GuestOs::Windows, GuestOs::Macos] {
        let vmm = uefi(os);
        assert!(keys(&vmm).is_empty(), "{os:?}: {:?}", keys(&vmm));
        assert!(vmm.cloud_hv.runtime.is_uefi());
    }
    // Neither its kernel nor its firmware state is needed.
    let mut vmm = uefi(GuestOs::Windows);
    vmm.cloud_hv.runtime.boot.firmware_state = None;
    assert!(keys(&vmm).is_empty());

    let refused = |change: &dyn Fn(&mut VmmSettings), key: &str| {
        let mut vmm = uefi(GuestOs::Windows);
        change(&mut vmm);
        assert!(
            keys(&vmm).contains(&key.to_owned()),
            "{key}: {:?}",
            keys(&vmm)
        );
    };
    refused(
        &|vmm| vmm.cloud_hv.runtime.platform.os = GuestOs::Linux,
        "vmm.cloud_hv.runtime.platform.os",
    );
    refused(
        &|vmm| vmm.cloud_hv.runtime.platform.architecture = Some("aarch64".into()),
        "vmm.cloud_hv.runtime.platform.architecture",
    );
    refused(&|vmm| vmm.cloud_hv.firmware = None, "vmm.cloud_hv.firmware");
    refused(
        &|vmm| vmm.cloud_hv.firmware = Some("CLOUDHV.fd".into()),
        "vmm.cloud_hv.firmware",
    );
    refused(
        &|vmm| vmm.cloud_hv.runtime.boot.firmware = None,
        "vmm.cloud_hv.runtime.boot.firmware",
    );
    refused(
        &|vmm| {
            if let Some(firmware) = &mut vmm.cloud_hv.runtime.boot.firmware {
                firmware.sha256 = "ABC".into();
            }
        },
        "vmm.cloud_hv.runtime.boot.firmware.sha256",
    );
    refused(
        &|vmm| vmm.cloud_hv.runtime.boot.firmware_state = Some("persistent".into()),
        "vmm.cloud_hv.runtime.boot.firmware_state",
    );
    refused(
        &|vmm| {
            vmm.cloud_hv.runtime.boot.disk = Some(SectorSettings {
                logical_sector_bytes: 512,
                physical_sector_bytes: 4_096,
            });
        },
        "vmm.cloud_hv.runtime.boot.disk",
    );
    refused(
        &|vmm| vmm.cloud_hv.runtime.boot.disk = None,
        "vmm.cloud_hv.runtime.boot.disk",
    );
    refused(
        &|vmm| vmm.cloud_hv.boot_args = Some("quiet".into()),
        "vmm.cloud_hv.boot_args",
    );
    refused(
        &|vmm| vmm.tools_drive_envd = Some("/var/lib/agentrun/envd.erofs".into()),
        "vmm.tools_drive_envd",
    );
    refused(
        &|vmm| {
            vmm.cloud_hv.runtime.boot.vm_shape = Some(VmShapeSettings {
                vcpus: 2,
                memory_mib: 4_096,
            });
        },
        "vmm.cloud_hv.runtime.boot.vm_shape",
    );
    // On Cloud Hypervisor alone.
    refused(
        &|vmm| vmm.backend = Some(Backend::Auto),
        "vmm.cloud_hv.runtime.boot.kind",
    );
}

#[test]
fn macos_names_its_one_shape_and_the_machine_s_default_is_it() {
    let refused = |shape: Option<VmShapeSettings>, key: &str| {
        let mut vmm = uefi(GuestOs::Macos);
        vmm.cloud_hv.runtime.boot.vm_shape = shape;
        assert!(
            keys(&vmm).contains(&key.to_owned()),
            "{key}: {:?}",
            keys(&vmm)
        );
    };
    refused(None, "vmm.cloud_hv.runtime.boot.vm_shape");
    refused(
        Some(VmShapeSettings {
            vcpus: 65,
            memory_mib: 8_192,
        }),
        "vmm.cloud_hv.runtime.boot.vm_shape.vcpus",
    );
    refused(
        Some(VmShapeSettings {
            vcpus: 4,
            memory_mib: 2_048,
        }),
        "vmm.cloud_hv.runtime.boot.vm_shape.memory_mib",
    );
    let vmm = uefi(GuestOs::Macos);
    let machine_keys = |vcpus: u32, mem_mib: u64| {
        let machine = crate::MachineSettings {
            default_vcpus: vcpus,
            default_mem_mib: mem_mib,
            ..crate::MachineSettings::default()
        };
        let mut check = Check::default();
        vmm.check_machine(&machine, &mut check);
        check.keys()
    };
    assert!(machine_keys(4, 8_192).is_empty());
    assert_eq!(
        machine_keys(2, 1_024),
        ["machine.default_vcpus", "machine.default_mem_mib"]
    );
    // Windows names none: any default goes.
    let mut check = Check::default();
    uefi(GuestOs::Windows).check_machine(&crate::MachineSettings::default(), &mut check);
    assert!(check.keys().is_empty());
}

#[test]
fn firecracker_boots_linux_on_the_host_s_architecture_and_android_on_x86_64() {
    let mut vmm = VmmSettings {
        backend: Some(Backend::Firecracker),
        ..VmmSettings::default()
    };
    vmm.firecracker.binary = Some("/opt/agentrun/firecracker".into());
    vmm.firecracker.kernel = Some("/opt/agentrun/vmlinux".into());
    assert!(keys(&vmm).is_empty());
    vmm.firecracker.runtime.platform.os = GuestOs::Android;
    vmm.firecracker.runtime.boot.kind = "linux_kernel".into();
    assert!(vmm.boots_android());
    let architecture = "vmm.firecracker.runtime.platform.architecture";
    match HOST_ARCHITECTURE {
        "x86_64" => assert!(keys(&vmm).is_empty()),
        _ => assert_eq!(keys(&vmm), [architecture]),
    }
    let refused = |change: &dyn Fn(&mut VmmSettings), key: &str| {
        let mut changed = vmm.clone();
        change(&mut changed);
        assert!(
            keys(&changed).contains(&key.to_owned()),
            "{key}: {:?}",
            keys(&changed)
        );
    };
    refused(
        &|vmm| vmm.firecracker.runtime.platform.os = GuestOs::Windows,
        "vmm.firecracker.runtime.platform.os",
    );
    refused(
        &|vmm| vmm.firecracker.runtime.boot.kind = "uefi".into(),
        "vmm.firecracker.runtime.boot.kind",
    );
    let other = if HOST_ARCHITECTURE == "x86_64" {
        "aarch64"
    } else {
        "x86_64"
    };
    refused(
        &|vmm| vmm.firecracker.runtime.platform.architecture = Some(other.into()),
        "vmm.firecracker.runtime.platform.architecture",
    );
    refused(
        &|vmm| {
            vmm.firecracker.runtime.boot.disk = Some(SectorSettings {
                logical_sector_bytes: 512,
                physical_sector_bytes: 512,
            });
        },
        "vmm.firecracker.runtime.boot.disk",
    );
    // A Cloud Hypervisor node's kernel guest is Linux, and names no firmware.
    let mut cloud_hv = VmmSettings {
        backend: Some(Backend::CloudHv),
        ..VmmSettings::default()
    };
    cloud_hv.cloud_hv.binary = Some("/opt/agentrun/cloud-hypervisor".into());
    cloud_hv.cloud_hv.kernel = Some("/opt/agentrun/vmlinux".into());
    assert!(keys(&cloud_hv).is_empty());
    cloud_hv.cloud_hv.firmware = Some("/opt/agentrun/CLOUDHV.fd".into());
    assert_eq!(keys(&cloud_hv), ["vmm.cloud_hv.firmware"]);
}
