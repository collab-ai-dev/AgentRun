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
            c.burst_restores_at
        ),
        (4, 1_024, 10)
    );
    assert_eq!(
        (c.api_ready_timeout_ms, c.guest_boot_timeout_secs),
        (15_000, 30)
    );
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
    for (queues, ok) in [(0, false), (1, true), (31, true), (32, false)] {
        let mut v = base.clone();
        v.firecracker.disk_queues = queues;
        v.cloud_hv.disk_queues = queues;
        assert_eq!(keys(&v).len(), if ok { 0 } else { 2 }, "{queues}");
    }
    for (secs, ok) in [(0, false), (1, true), (3_600, true), (3_601, false)] {
        let mut v = base.clone();
        v.cloud_hv.guest_boot_timeout_secs = secs;
        assert_eq!(keys(&v).is_empty(), ok, "{secs}");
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
