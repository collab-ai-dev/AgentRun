use super::*;

#[test]
fn versions_are_read_from_a_binary_s_words() {
    assert_eq!(
        parse_version("Firecracker v1.18.0-dev\n"),
        Some(Version::new(1, 18, 0))
    );
    assert_eq!(
        parse_version("mkfs.erofs (erofs-utils) 1.9.4"),
        Some(Version::new(1, 9, 4))
    );
    assert_eq!(
        parse_version("cloud-hypervisor v55.0.0-12-gabc"),
        Some(Version::new(55, 0, 0))
    );
    assert_eq!(parse_version("v14.0"), Some(Version::new(14, 0, 0)));
    assert_eq!(
        parse_version("release 6.8.0-45-generic"),
        Some(Version::new(6, 8, 0))
    );
    assert_eq!(parse_version("no numbers here"), None);
    assert_eq!(parse_version("x1.2"), None);
    assert!(Version::new(1, 18, 0) > Version::new(1, 17, 9));
    assert_eq!(Version::new(1, 9, 4).to_string(), "1.9.4");
}

#[test]
fn a_flag_is_named_as_a_word_of_its_own() {
    let help =
        "  --create-vm-ahead    Create the VM\n  --threads-ahead\n  --direct-io-block-devices=<x>";
    assert!(names_flag(help, "--create-vm-ahead"));
    assert!(names_flag(help, "--threads-ahead"));
    assert!(names_flag(help, "--direct-io-block-devices"));
    assert!(!names_flag(help, "--threads"));
    assert!(!names_flag("--threads-ahead-of-time", "--threads-ahead"));
    let found = judge_help_flag("firecracker", help, "--threads-ahead");
    assert!(found.present);
    assert!(!judge_help_flag("firecracker", help, "--nope").present);
}

#[test]
fn firecracker_needs_its_release_state_format_and_direct_io_flag() {
    let help = "Usage: firecracker [--direct-io-block-devices] [--create-vm-ahead]";
    let good = judge_firecracker("Firecracker v1.18.0-dev", "v14.0.0", help);
    assert_eq!(
        good,
        ProbeOutcome::present("Firecracker 1.18.0, snapshot state 14.0")
    );
    assert!(judge_firecracker("Firecracker v1.17.0", "v14.1.0", help).present);
    let old = judge_firecracker("Firecracker v1.16.3", "v14.0.0", help);
    assert!(!old.present);
    assert!(old.found.contains("below 1.17.0"), "{}", old.found);
    let state = judge_firecracker("Firecracker v1.18.0", "v12.0.0", help);
    assert!(!state.present);
    assert!(state.found.contains("12.0, not 14"), "{}", state.found);
    let flag = judge_firecracker("Firecracker v1.18.0", "v14.0.0", "--help");
    assert!(!flag.present);
    assert!(flag.found.contains("--direct-io-block-devices"));
    assert!(!judge_firecracker("garbage", "v14.0.0", help).present);
    assert!(!judge_firecracker("Firecracker v1.18.0", "", help).present);
}

#[test]
fn cloud_hypervisor_needs_its_line_and_every_feature() {
    let text = "cloud-hypervisor v55.0.0\nEnabled features: [\"io_uring\", \"kvm\", \"local-cow\", \"fw_cfg\"]\n";
    assert_eq!(
        enabled_features(text).unwrap(),
        vec!["io_uring", "kvm", "local-cow", "fw_cfg"]
    );
    assert!(judge_cloud_hypervisor(text, &[]).present);
    assert!(judge_cloud_hypervisor(text, &["fw_cfg".to_owned()]).present);
    let missing = judge_cloud_hypervisor(text, &["macos-desktop".to_owned()]);
    assert!(!missing.present);
    assert!(missing.found.contains("macos-desktop"), "{}", missing.found);
    let line = judge_cloud_hypervisor("cloud-hypervisor v54.0.0\nEnabled features: [\"kvm\"]", &[]);
    assert!(!line.present);
    assert!(line.found.contains("not release line 55"));
    let no_list = judge_cloud_hypervisor("cloud-hypervisor v55.0.0", &[]);
    assert!(!no_list.present);
    let without = judge_cloud_hypervisor("cloud-hypervisor v55.1.0\nEnabled features: [kvm]", &[]);
    assert!(
        without.found.contains("io_uring, local-cow"),
        "{}",
        without.found
    );
}

#[test]
fn erofs_utils_is_1_9_4_or_later() {
    assert!(judge_erofs("mkfs.erofs (erofs-utils) 1.9.4\n").present);
    assert!(judge_erofs("mkfs.erofs (erofs-utils) 1.10.0").present);
    assert!(!judge_erofs("mkfs.erofs (erofs-utils) 1.8.10").present);
    assert!(!judge_erofs("mkfs.erofs").present);
}

fn modules(intel: bool, amd: bool, pvm: bool) -> KvmModules {
    KvmModules {
        intel,
        amd,
        pvm,
        core: false,
        vendorless: false,
        pvm_installed: false,
        cmdline: String::new(),
        meltdown: None,
    }
}

#[test]
fn an_arm64_host_s_kvm_is_served_by_the_core_module() {
    // On arm64 KVM has no vendor module: the core module (built in or loaded) serves it.
    let mut arm = modules(false, false, false);
    arm.vendorless = true;
    arm.core = true;
    assert_eq!(
        judge_kvm(Ok(()), &arm),
        ProbeOutcome::present("kvm serves /dev/kvm")
    );
    let closed = judge_kvm(Err("Permission denied".to_owned()), &arm);
    assert!(!closed.present);
    assert!(
        closed.found.contains("Permission denied"),
        "{}",
        closed.found
    );
    arm.core = false;
    assert_eq!(
        judge_kvm(Ok(()), &arm),
        ProbeOutcome::absent("no KVM module is loaded")
    );
    // On x86_64 the core module alone serves nothing: a vendor module (or kvm_pvm) must.
    let mut x86 = modules(false, false, false);
    x86.core = true;
    assert_eq!(
        judge_kvm(Ok(()), &x86),
        ProbeOutcome::absent("no KVM module is loaded")
    );
}

#[test]
fn exactly_one_kvm_module_kind_serves_dev_kvm() {
    assert_eq!(
        judge_kvm(Ok(()), &modules(true, false, false)),
        ProbeOutcome::present("kvm_intel serves /dev/kvm")
    );
    assert_eq!(
        judge_kvm(Ok(()), &modules(false, true, false)),
        ProbeOutcome::present("kvm_amd serves /dev/kvm")
    );
    assert_eq!(
        judge_kvm(Ok(()), &modules(false, false, true)),
        ProbeOutcome::present("kvm_pvm serves /dev/kvm")
    );
    let both = judge_kvm(Ok(()), &modules(true, false, true));
    assert!(!both.present);
    assert!(both.found.contains("blacklist kvm_intel"), "{}", both.found);
    assert!(!judge_kvm(Ok(()), &modules(true, true, false)).present);
    let none = judge_kvm(Ok(()), &modules(false, false, false));
    assert_eq!(none, ProbeOutcome::absent("no KVM module is loaded"));
    let closed = judge_kvm(
        Err("Permission denied".to_owned()),
        &modules(true, false, false),
    );
    assert!(!closed.present);
    assert!(closed.found.contains("Permission denied"));
}

#[test]
fn an_unloaded_pvm_module_names_the_boot_arguments_it_lacks() {
    let mut host = modules(false, false, false);
    host.pvm_installed = true;
    host.cmdline = "BOOT_IMAGE=/vmlinuz root=/dev/sda1 pti=off".to_owned();
    let none = judge_kvm(Ok(()), &host);
    assert!(
        none.found.ends_with("the boot arguments lack nokaslr"),
        "{}",
        none.found
    );
    let missing = |cmdline, meltdown| pvm_missing_arguments(cmdline, Some(meltdown));
    for cmdline in ["nokaslr", "nokaslr pti=off", "quiet nokaslr nopti"] {
        assert!(missing(cmdline, "Vulnerable").is_empty(), "{cmdline}");
    }
    // A CPU that Meltdown does not reach needs no argument against its mitigation.
    assert_eq!(missing("", "Not affected"), ["nokaslr"]);
    assert_eq!(pvm_missing_arguments("", None), ["nokaslr"]);
    let isolated = missing("nokaslr", "Mitigation: PTI\n");
    assert_eq!(isolated.len(), 1);
    assert!(isolated[0].starts_with("pti=off"), "{isolated:?}");
    host.cmdline = "nokaslr pti=off".to_owned();
    assert!(
        judge_kvm(Ok(()), &host)
            .found
            .ends_with("installed but not loaded")
    );

    // A vendor module beside an unloaded kvm_pvm is a warning, not a refusal.
    let mut vendor = modules(true, false, false);
    assert_eq!(kvm_warning(&vendor), None);
    vendor.pvm_installed = true;
    assert!(
        kvm_warning(&vendor)
            .unwrap()
            .starts_with("kvm_intel serves /dev/kvm beside")
    );
    assert!(judge_kvm(Ok(()), &vendor).present);
}

#[test]
fn a_vulnerable_meltdown_line_warns() {
    assert!(meltdown_warning("Vulnerable\n").is_some());
    assert!(meltdown_warning("Mitigation: PTI").is_none());
    assert!(meltdown_warning("Not affected").is_none());
}

#[test]
fn landlock_needs_abi_4_and_restricts_vmms_at_most_at_6() {
    assert_eq!(
        judge_landlock(Ok(4)),
        ProbeOutcome::present("Landlock ABI 4; each VMM is restricted at ABI 4")
    );
    assert_eq!(
        judge_landlock(Ok(7)),
        ProbeOutcome::present("Landlock ABI 7; each VMM is restricted at ABI 6")
    );
    assert!(!judge_landlock(Ok(3)).present);
    assert!(!judge_landlock(Err("Operation not supported".to_owned())).present);
}

#[test]
fn controllers_are_read_from_their_file() {
    let text = "cpuset cpu io memory hugetlb pids rdma misc\n";
    assert!(judge_controllers(text, &["cpu", "memory"]).present);
    assert!(judge_controllers(text, &["pids"]).present);
    let missing = judge_controllers("cpu memory\n", &["io"]);
    assert!(!missing.present);
    assert!(missing.found.contains("does not delegate io"));
}

#[test]
fn a_path_s_filesystem_is_its_deepest_mount() {
    let mounts = "\
sysfs /sys sysfs rw,nosuid 0 0
cgroup2 /sys/fs/cgroup cgroup2 rw,nosuid 0 0
tmpfs /run tmpfs rw 0 0
/dev/sda1 /mnt/with\\040space ext4 rw 0 0
tmpfs /sys/fs/cgroup tmpfs rw 0 0
";
    assert_eq!(
        fs_type_of(mounts, Path::new("/sys/fs/cgroup")).as_deref(),
        Some("tmpfs")
    );
    assert_eq!(
        fs_type_of(
            &mounts.replace("tmpfs /sys/fs/cgroup tmpfs rw 0 0\n", ""),
            Path::new("/sys/fs/cgroup/agentrun.slice")
        )
        .as_deref(),
        Some("cgroup2")
    );
    assert_eq!(
        fs_type_of(mounts, Path::new("/sys/kernel")).as_deref(),
        Some("sysfs")
    );
    assert_eq!(
        fs_type_of(mounts, Path::new("/mnt/with space/x")).as_deref(),
        Some("ext4")
    );
    assert_eq!(fs_type_of(mounts, Path::new("/home")), None);
    assert_eq!(fs_type_of("broken line\n", Path::new("/")), None);
}

#[test]
fn sysctls_judge_forwarding_and_nonlocal_binds() {
    assert_eq!(parse_sysctl("1\n"), Some(1));
    assert_eq!(parse_sysctl("4096\t"), Some(4096));
    assert_eq!(parse_sysctl(""), None);
    assert!(judge_forwarding(Some(Some(1)), Some(Some(1))).present);
    assert!(judge_forwarding(Some(Some(1)), None).present, "IPv6 unused");
    let off = judge_forwarding(Some(Some(0)), Some(None));
    assert!(!off.present);
    assert!(off.found.contains("net.ipv4.ip_forward is 0"));
    assert!(off.found.contains("cannot be read"));
    assert!(judge_nonlocal_bind(Some(Some(0)), Some(Some(0))).present);
    assert!(!judge_nonlocal_bind(Some(Some(1)), Some(Some(0))).present);
    assert!(!judge_nonlocal_bind(Some(Some(0)), Some(None)).present);
    // A kernel without IPv6 has no such setting, and an IPv4-only node asks for none.
    assert!(judge_nonlocal_bind(Some(Some(0)), None).present);
}

#[test]
fn neighbour_limits_hold_the_host_and_the_stock() {
    let fine = judge_neighbour("IPv4", Some(16_384), Some(32_768), 4_096);
    assert!(fine.holds);
    assert_eq!(fine.warning, None);
    assert!(fine.found.contains("the node needs 5120"));
    let soft = judge_neighbour("IPv6", Some(2_048), Some(32_768), 4_096);
    assert!(soft.holds);
    assert!(soft.warning.unwrap().contains("gc_thresh2 is 2048"));
    let hard = judge_neighbour("IPv4", Some(512), Some(1_024), 1);
    assert!(!hard.holds);
    assert!(!judge_neighbour("IPv4", None, None, 0).holds);
    assert!(!judge_neighbour("IPv4", Some(1), Some(-1), 0).holds);
}

#[test]
fn ublk_capabilities_read_their_bits() {
    let word = UBLK_F_USER_RECOVERY | UBLK_F_USER_RECOVERY_REISSUE | UBLK_F_USER_COPY;
    assert!(judge_ublk(HostCapability::Ublk, 0).present);
    assert!(judge_ublk(HostCapability::UblkWorkerRecovery, word).present);
    assert!(!judge_ublk(HostCapability::UblkWorkerRecovery, UBLK_F_USER_RECOVERY).present);
    assert!(judge_ublk(HostCapability::UblkUserCopy, word).present);
    assert!(!judge_ublk(HostCapability::UblkUpdateSize, word).present);
    assert!(judge_ublk(HostCapability::UblkUpdateSize, UBLK_F_UPDATE_SIZE).present);
    // Batch I/O needs user copy.
    assert!(!judge_ublk(HostCapability::UblkBatchIo, UBLK_F_BATCH_IO).present);
    assert!(
        judge_ublk(
            HostCapability::UblkBatchIo,
            UBLK_F_BATCH_IO | UBLK_F_USER_COPY
        )
        .present
    );
    let lacking = judge_ublk(HostCapability::UblkUpdateSize, 0x98);
    assert_eq!(lacking.found, "the ublk feature word 0x98 lacks 0x400");
    assert!(!judge_ublk(HostCapability::Kvm, u64::MAX).present);
    assert_eq!(ublk_bits(HostCapability::Kvm), None);
}

#[test]
fn a_vmm_account_is_judged_by_permission_bits() {
    let account = VmmAccount {
        uid: 900,
        gids: vec![900, 901],
    };
    let read = Access {
        read: true,
        ..Access::default()
    };
    let read_write = Access {
        read: true,
        write: true,
        execute: false,
    };
    let execute = Access {
        execute: true,
        ..Access::default()
    };
    // Owner bits.
    assert!(access_allowed(0o600, 900, 0, &account, read_write));
    assert!(!access_allowed(0o400, 900, 0, &account, read_write));
    // Group bits, through a supplementary group.
    assert!(access_allowed(0o660, 0, 901, &account, read_write));
    assert!(!access_allowed(0o600, 0, 901, &account, read));
    // Other bits.
    assert!(access_allowed(0o755, 0, 0, &account, execute));
    assert!(!access_allowed(0o750, 0, 0, &account, execute));
    // Root reads anything, and executes what anyone may.
    let root = VmmAccount::default();
    assert!(access_allowed(0o000, 5, 5, &root, read_write));
    assert!(!access_allowed(0o600, 5, 5, &root, execute));
}

#[cfg(unix)]
#[test]
fn tools_are_found_on_the_search_path() {
    use std::os::unix::fs::PermissionsExt;

    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let tool = second.path().join("nft");
    std::fs::write(&tool, b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let plain = first.path().join("ss");
    std::fs::write(&plain, b"not executable").unwrap();
    let search = std::env::join_paths([first.path(), second.path()]).unwrap();
    assert_eq!(find_in_path("nft", &search), Some(tool));
    assert_eq!(find_in_path("ss", &search), None);
    assert_eq!(find_in_path("missing", &search), None);
}
