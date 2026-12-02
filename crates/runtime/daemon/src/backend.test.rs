#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use agentrun_capability::{
    CapabilityFamily, HostCapabilities, HostCapability, ProbeOutcome, ProbeSource, Prober, Process,
    Setting,
};
use agentrun_node_config::{Backend as Configured, Choice, GuestProfile, NodeConfiguration};
use agentrun_vmm_ir::{KvmAbiClass, OwnerKey};

use super::{
    BackendInputs, BackendKind, HostFacts, choose, cloud_hypervisor_config, cpu_identity,
    decided_capabilities, firecracker_config, group_id, kvm_abi, landlock_abi, probe_account,
    probe_context,
};

fn configured(backend: Configured) -> NodeConfiguration {
    let mut configuration = NodeConfiguration::default();
    configuration.vmm.backend = Some(backend);
    configuration
}

#[test]
fn the_development_profile_alone_runs_the_simulated_backend() {
    let never = |_| false;
    assert_eq!(
        choose(&configured(Configured::Simulated), true, never).unwrap(),
        BackendKind::Simulated
    );
    assert!(choose(&configured(Configured::Simulated), false, never).is_err());
    assert!(choose(&configured(Configured::Firecracker), true, never).is_err());
    assert_eq!(
        choose(&configured(Configured::Firecracker), false, never).unwrap(),
        BackendKind::Firecracker
    );
    assert_eq!(
        choose(&configured(Configured::CloudHv), false, never).unwrap(),
        BackendKind::CloudHypervisor
    );
    assert!(choose(&NodeConfiguration::default(), false, never).is_err());
}

#[test]
fn auto_takes_the_first_named_backend_the_host_qualifies() {
    let mut configuration = configured(Configured::Auto);
    assert!(
        choose(&configuration, false, |_| true).is_err(),
        "no binary is named"
    );
    configuration.vmm.cloud_hv.binary = Some("/opt/ch/cloud-hypervisor".into());
    assert_eq!(
        choose(&configuration, false, |_| true).unwrap(),
        BackendKind::CloudHypervisor
    );
    configuration.vmm.firecracker.binary = Some("/opt/fc/firecracker".into());
    assert_eq!(
        choose(&configuration, false, |_| true).unwrap(),
        BackendKind::Firecracker
    );
    assert_eq!(
        choose(&configuration, false, |kind| kind
            == BackendKind::CloudHypervisor)
        .unwrap(),
        BackendKind::CloudHypervisor
    );
    assert!(choose(&configuration, false, |_| false).is_err());
}

#[test]
fn the_probes_read_the_node_file_s_binaries_families_and_paths() {
    let mut configuration = configured(Configured::Firecracker);
    configuration.vmm.firecracker.binary = Some("/opt/fc/firecracker".into());
    configuration.vmm.firecracker.kernel = Some("/opt/fc/vmlinux".into());
    configuration.network.native.guest_profile = GuestProfile::Ipv4Only;
    let context = probe_context(Some(&configuration));
    assert_eq!(context.firecracker, Path::new("/opt/fc/firecracker"));
    assert!(context.ipv4 && !context.ipv6);
    let kvm = context
        .vmm_paths
        .iter()
        .find(|path| path.path == Path::new("/dev/kvm"))
        .unwrap();
    assert!(kvm.access.read && kvm.access.write);
    let binary = context
        .vmm_paths
        .iter()
        .find(|path| path.path == Path::new("/opt/fc/firecracker"))
        .unwrap();
    assert!(binary.access.execute && !binary.access.write);
    assert!(
        context
            .vmm_paths
            .iter()
            .any(|path| path.path == configuration.node.system_dir)
    );
    assert_eq!(
        probe_context(None),
        agentrun_capability::ProbeContext::default()
    );
}

#[test]
fn the_probes_judge_the_paths_for_a_vmm_account_of_the_named_backend() {
    let groups = "root:x:0:\nkvm:x:993:\nagentrun-vmm:x:983:\nchv:x:984:\n";
    let mut configuration = configured(Configured::Firecracker);
    configuration.vmm.firecracker.account_base = 400_000;
    let account = probe_account(&configuration, groups, Some(993));
    assert_eq!(account.uid, 400_000);
    assert_eq!(account.gids, vec![983, 993]);
    configuration.vmm.backend = Some(Configured::CloudHv);
    configuration.vmm.cloud_hv.account_base = 500_000;
    configuration.vmm.cloud_hv.account_group = "chv".to_owned();
    let account = probe_account(&configuration, groups, None);
    assert_eq!((account.uid, account.gids), (500_000, vec![984]));
    // A group the host lacks gives no group: the probe then judges the paths by their other bits.
    configuration.vmm.cloud_hv.account_group = "missing".to_owned();
    assert!(probe_account(&configuration, groups, None).gids.is_empty());
    // The probes' context names the account wherever a node file is read.
    assert!(probe_context(Some(&configuration)).vmm_account.is_some());
}

#[test]
fn each_process_decides_what_it_uses_of_its_backend_and_its_node_file() {
    let mut configuration = configured(Configured::Firecracker);
    configuration.vmm.cgroup_io = Choice::Off;
    let control = decided_capabilities(
        Process::Control,
        Some(BackendKind::Firecracker),
        &configuration,
    );
    let names: Vec<_> = control.iter().map(|(capability, _)| *capability).collect();
    for wanted in [
        HostCapability::Kvm,
        HostCapability::VhostVsock,
        HostCapability::Firecracker,
        HostCapability::Landlock,
        HostCapability::ErofsUtils,
    ] {
        assert!(names.contains(&wanted), "{wanted:?}");
    }
    assert!(!names.contains(&HostCapability::CloudHypervisor));
    assert!(
        !names.contains(&HostCapability::NativeNetwork),
        "native networking is off"
    );
    for (capability, _) in &control {
        assert!(
            matches!(
                capability.spec().source,
                ProbeSource::Kernel | ProbeSource::Binary
            ),
            "{capability:?} needs a proof"
        );
    }
    assert_eq!(
        control
            .iter()
            .find(|(capability, _)| *capability == HostCapability::CgroupIo)
            .map(|(_, setting)| *setting),
        Some(Some(Setting::Off))
    );
    configuration.network.native.enabled = true;
    let native = decided_capabilities(
        Process::Control,
        Some(BackendKind::Firecracker),
        &configuration,
    );
    assert!(native.len() > control.len());

    let cloud = decided_capabilities(
        Process::Control,
        Some(BackendKind::CloudHypervisor),
        &configuration,
    );
    assert!(
        cloud
            .iter()
            .any(|(c, _)| *c == HostCapability::CloudHypervisor)
    );
    assert!(!cloud.iter().any(|(c, _)| *c == HostCapability::Firecracker));

    let network = decided_capabilities(Process::Network, None, &configuration);
    assert!(
        network
            .iter()
            .any(|(c, _)| *c == HostCapability::LocalBindDetection)
    );
    assert!(
        network
            .iter()
            .all(|(c, _)| c.spec().processes.contains(&Process::Network))
    );
}

#[test]
fn the_host_s_facts_are_read_from_its_files() {
    assert_eq!(
        kvm_abi("6.8.0-45-generic\n", false).unwrap(),
        KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false
        }
    );
    assert_eq!(
        kvm_abi("6.12.33+", true).unwrap(),
        KvmAbiClass::Linux {
            major: 6,
            minor: 12,
            pvm: true
        }
    );
    assert!(kvm_abi("linux", false).is_err());
    let cpuinfo = "processor\t: 0\nvendor_id\t: GenuineIntel\ncpu family\t: 6\nmodel\t\t: 143\nmodel name\t: Xeon\nstepping\t: 8\nflags\t\t: fpu vme\n\nprocessor\t: 1\nvendor_id\t: Other\n";
    let identity = String::from_utf8(cpu_identity(cpuinfo)).unwrap();
    assert_eq!(
        identity,
        "vendor_id=GenuineIntel\ncpu family=6\nmodel=143\nstepping=8\nflags=fpu vme\n"
    );
    let groups = "root:x:0:\nkvm:x:36:qemu\nagentrun-vmm:x:991:\n";
    assert_eq!(group_id(groups, "agentrun-vmm"), Some(991));
    assert_eq!(group_id(groups, "kvm"), Some(36));
    assert_eq!(group_id(groups, "absent"), None);
}

/// A prober that finds every capability present, the Landlock ABI 6.
struct Present;

impl Prober for Present {
    fn probe(&self, capability: HostCapability) -> ProbeOutcome {
        match capability {
            HostCapability::Landlock => {
                ProbeOutcome::present("Landlock ABI 6; each VMM is restricted at ABI 6")
            }
            _ => ProbeOutcome::present("present"),
        }
    }
}

fn decided(wanted: &[HostCapability]) -> HostCapabilities {
    let wanted: Vec<_> = wanted
        .iter()
        .map(|capability| (*capability, None))
        .collect();
    HostCapabilities::decide(
        Process::Control,
        &wanted,
        &Present,
        &CapabilityFamily::new(),
    )
    .unwrap()
}

/// A shell script standing in for a VMM binary.
fn fake_binary(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A Firecracker that reports `version`, snapshot state 14.0 and `flags` in its help.
fn firecracker(version: &str, flags: &str) -> String {
    format!(
        "case \"$1\" in\n--version) echo 'Firecracker v{version}' ;;\n--snapshot-version) echo 'v14.0.0' ;;\n*) echo '{flags}' ;;\nesac"
    )
}

fn host() -> HostFacts {
    HostFacts {
        kvm_abi: KvmAbiClass::Linux {
            major: 6,
            minor: 8,
            pvm: false,
        },
        cpu_identity: b"cpu".to_vec(),
        kvm_gid: 36,
        vmm_gid: 991,
        root: true,
    }
}

#[test]
fn the_firecracker_driver_is_composed_from_the_node_file_and_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let binary = fake_binary(
        dir.path(),
        "firecracker",
        &firecracker(
            "1.18.0-dev",
            "--enable-pci --create-vm-ahead --threads-ahead --direct-io-block-devices",
        ),
    );
    let mut configuration = configured(Configured::Firecracker);
    configuration.vmm.firecracker.binary = Some(binary.clone());
    configuration.vmm.firecracker.kernel = Some("/opt/fc/kernels/vmlinux".into());
    configuration.vmm.tools_drive = Some("/opt/agentrun/tools/tools.erofs".into());
    configuration.vmm.firecracker.guest_disk_read_ahead_kib = 2_048;
    configuration.vmm.firecracker.disk_queues = 2;
    configuration.pool.process.high_watermark = 64;
    let capabilities = decided(&[HostCapability::Landlock]);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let host = host();
    let inputs = BackendInputs {
        configuration: &configuration,
        owner_key: OwnerKey::from_bytes([7; 32]),
        runtime: runtime.handle().clone(),
        capabilities: &capabilities,
        host: Some(&host),
        netns: "/run/netns/ariso-abc".into(),
    };
    let (config, host_config) = firecracker_config(&inputs).unwrap();
    assert_eq!(config.binary, binary);
    assert_eq!(config.facts.state_format, (14, 0));
    assert_eq!(config.guest_disk_read_ahead_kib, 2_048);
    assert_eq!(config.disk_queues, 2);
    assert_eq!(config.host_cpu_identity, b"cpu");
    assert_eq!(config.kvm_abi, host.kvm_abi);
    assert!(config.track_dirty_pages, "snapshot.mode is soft-dirty");
    assert_eq!(host_config.landlock_abi, 6);
    assert_eq!(host_config.account.base, 1_879_048_192);
    assert!(
        host_config.account.core_dumps,
        "core dumps are on by default"
    );
    assert_eq!(host_config.account.group_gid, 991);
    assert_eq!(host_config.account.kvm_gid, 36);
    assert_eq!(host_config.pool.high_watermark, 64);
    assert_eq!(host_config.netns, Path::new("/run/netns/ariso-abc"));
    assert!(
        host_config
            .ruleset
            .read_only_dirs
            .contains(&PathBuf::from("/opt/fc/kernels"))
    );
    // The VMM reads the node's tools drive and the tools store's images in place.
    for dir in [
        PathBuf::from("/opt/agentrun/tools"),
        configuration.node.system_dir.join("tools"),
    ] {
        assert!(
            host_config.ruleset.read_only_dirs.contains(&dir),
            "{} is not read: {:?}",
            dir.display(),
            host_config.ruleset.read_only_dirs
        );
    }
    assert!(host_config.change_owners);

    // Without the host's facts, or with a binary that lacks a required flag, it is refused.
    let bare = BackendInputs {
        host: None,
        ..inputs
    };
    assert!(firecracker_config(&bare).is_err());
    let old = fake_binary(dir.path(), "old", &firecracker("1.10.0", "--enable-pci"));
    configuration.vmm.firecracker.binary = Some(old);
    let inputs = BackendInputs {
        configuration: &configuration,
        owner_key: OwnerKey::from_bytes([7; 32]),
        runtime: runtime.handle().clone(),
        capabilities: &capabilities,
        host: Some(&host),
        netns: "/run/netns/ariso-abc".into(),
    };
    let (config, _) = firecracker_config(&inputs).unwrap();
    assert!(
        !config.facts.missing_flags().is_empty(),
        "the driver refuses it at its check"
    );
}

#[test]
fn the_cloud_hypervisor_driver_is_composed_from_the_node_file_and_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let binary = fake_binary(
        dir.path(),
        "cloud-hypervisor",
        "echo 'cloud-hypervisor v55.0.0'\necho 'Enabled features: [\"io_uring\", \"kvm\"]'",
    );
    let mut configuration = configured(Configured::CloudHv);
    configuration.vmm.cloud_hv.binary = Some(binary.clone());
    configuration.vmm.cloud_hv.kernel = Some("/opt/ch/vmlinux".into());
    configuration.vmm.cloud_hv.api_ready_timeout_ms = 5_000;
    let capabilities = decided(&[HostCapability::Landlock, HostCapability::CloudHypervisor]);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let host = host();
    let inputs = BackendInputs {
        configuration: &configuration,
        owner_key: OwnerKey::from_bytes([7; 32]),
        runtime: runtime.handle().clone(),
        capabilities: &capabilities,
        host: Some(&host),
        netns: "/run/netns/ariso-abc".into(),
    };
    let config = cloud_hypervisor_config(&inputs).unwrap();
    assert_eq!(config.binary, binary);
    assert_eq!(config.binary_version.line, 55);
    assert_eq!(config.kernel.as_deref(), Some(Path::new("/opt/ch/vmlinux")));
    assert_eq!(config.netns_path, Path::new("/run/netns/ariso-abc"));
    assert_eq!(config.timeouts.api_ready.as_millis(), 5_000);
    assert_eq!(config.account.group_gid, 991);
    assert_eq!(config.ruleset.landlock_abi, 6);
    // The VMM reads its kernel, the tools store and the decoded store in place.
    for dir in [
        PathBuf::from("/opt/ch"),
        configuration.node.system_dir.join("tools"),
        configuration.node.system_dir.join("decoded"),
    ] {
        assert!(
            config.ruleset.read_only_dirs.contains(&dir),
            "{} is not read: {:?}",
            dir.display(),
            config.ruleset.read_only_dirs
        );
    }

    // A binary the process did not qualify is refused.
    let unqualified = decided(&[HostCapability::Landlock]);
    let inputs = BackendInputs {
        capabilities: &unqualified,
        ..inputs
    };
    assert!(cloud_hypervisor_config(&inputs).is_err());
}

#[test]
fn the_landlock_abi_is_what_the_decided_probe_found() {
    assert_eq!(landlock_abi(&decided(&[HostCapability::Landlock])), Some(6));
    assert_eq!(landlock_abi(&decided(&[])), None);
}

#[test]
fn each_backend_runs_its_vmms_under_the_account_its_section_names() {
    let mut configuration = NodeConfiguration::default();
    configuration.vmm.firecracker.account_base = 2_000_000_000;
    configuration.vmm.firecracker.core_dumps = false;
    configuration.vmm.cloud_hv.account_group = "vmms".to_owned();
    let firecracker = super::vmm_account(&configuration, BackendKind::Firecracker);
    assert_eq!(firecracker.account_base, 2_000_000_000);
    assert!(!firecracker.core_dumps);
    let cloud_hv = super::vmm_account(&configuration, BackendKind::CloudHypervisor);
    assert_eq!(cloud_hv.account_base, 1_879_048_192);
    assert_eq!(cloud_hv.account_group, "vmms");
    assert!(cloud_hv.core_dumps);
    assert_eq!(
        super::vmm_account(&configuration, BackendKind::Simulated),
        firecracker
    );
}
