#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io;
#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_capability::{
    CapabilityFamily, HostCapabilities, HostCapability, ProbeOutcome, ProbeSource, Prober, Process,
    Setting,
};
use agentrun_node_config::{Backend as Configured, Choice, GuestProfile, NodeConfiguration};
use agentrun_vmm_firecracker::start_proofs::START_PROOFS;
use agentrun_vmm_ir::{JailShape, KvmAbiClass, OwnerKey};
use parking_lot::Mutex;
use tracing_subscriber::fmt::MakeWriter;

#[cfg(target_os = "linux")]
use super::cloud_hypervisor_config;
use super::{
    BackendInputs, BackendKind, HostFacts, NODE_PROOFS, choose, cloud_hypervisor_proof_answers,
    configured_setting, cpu_identity, decided_capabilities, firecracker_config, group_id, kvm_abi,
    landlock_abi, probe_account, probe_context, prove_at_start, start_proof_answers,
    vmm_store_dirs,
};
use crate::testkit::fake_binary;

fn configured(backend: Configured) -> NodeConfiguration {
    let mut configuration = NodeConfiguration::default();
    configuration.vmm.backend = Some(backend);
    configuration
}

/// A data directory below `dir`: a node with real guests measures the filesystem of its own, and
/// the default one is on no machine that runs no node.
#[cfg(target_os = "linux")]
fn data_dir(dir: &Path) -> PathBuf {
    let system = dir.join("system");
    std::fs::create_dir_all(&system).unwrap();
    system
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
fn the_vmm_paths_are_the_named_backends_or_under_auto_each_present_ones() {
    let dir = tempfile::tempdir().unwrap();
    let firecracker = fake_binary(dir.path(), "firecracker", "exit 0");
    let mut configuration = configured(Configured::Firecracker);
    configuration.vmm.firecracker.binary = Some(firecracker.clone());
    configuration.vmm.firecracker.kernel = Some("/opt/fc/vmlinux".into());
    configuration.vmm.cloud_hv.binary = Some("/opt/ch/cloud-hypervisor".into());
    configuration.vmm.cloud_hv.kernel = Some("/opt/ch/vmlinux".into());
    let judged = |configuration: &NodeConfiguration| -> Vec<PathBuf> {
        probe_context(Some(configuration))
            .vmm_paths
            .into_iter()
            .map(|path| path.path)
            .filter(|path| path.starts_with("/opt") || path.starts_with(dir.path()))
            .collect()
    };
    // A Firecracker node judges only Firecracker's files.
    assert_eq!(
        judged(&configuration),
        [firecracker.clone(), PathBuf::from("/opt/fc/vmlinux")]
    );
    // A Cloud Hypervisor node only its own.
    configuration.vmm.backend = Some(Configured::CloudHv);
    assert_eq!(
        judged(&configuration),
        [
            PathBuf::from("/opt/ch/cloud-hypervisor"),
            PathBuf::from("/opt/ch/vmlinux")
        ]
    );
    // One whose guests boot firmware reads that, and no kernel.
    let mut uefi = configuration.clone();
    uefi.vmm.cloud_hv.runtime = uefi_runtime(agentrun_node_config::GuestOs::Windows, b"fw");
    uefi.vmm.cloud_hv.firmware = Some("/opt/ch/CLOUDHV.fd".into());
    assert_eq!(
        judged(&uefi),
        [
            PathBuf::from("/opt/ch/cloud-hypervisor"),
            PathBuf::from("/opt/ch/CLOUDHV.fd")
        ]
    );
    // Under `auto`, each backend whose binary is there: no Cloud Hypervisor on this host.
    configuration.vmm.backend = Some(Configured::Auto);
    assert_eq!(
        judged(&configuration),
        [firecracker, PathBuf::from("/opt/fc/vmlinux")]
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
fn every_setting_a_capability_names_is_one_of_the_node_file_and_turns_it_off() {
    let mut named = 0;
    for capability in HostCapability::ALL {
        let agentrun_capability::CapabilityKind::Optional {
            setting: Some(key), ..
        } = capability.spec().kind
        else {
            continue;
        };
        named += 1;
        let (section, name) = key.rsplit_once('.').unwrap();
        // Restores at once above which advice is used: none is off.
        let off = if name == "burst_restores_at" {
            "0"
        } else {
            "\"off\""
        };
        let text = format!("[{section}]\n{name} = {off}\n");
        let configuration: NodeConfiguration =
            toml::from_str(&text).unwrap_or_else(|error| panic!("{key}: {error}"));
        assert_eq!(
            configured_setting(&configuration, key),
            Some(Setting::Off),
            "{key}"
        );
    }
    assert!(named > 8, "{named}");
    let plain = NodeConfiguration::default();
    assert_eq!(configured_setting(&plain, "remote_block.device.none"), None);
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
            ) || START_PROOFS.contains(capability)
                || NODE_PROOFS.contains(capability),
            "{capability:?} needs a proof taken once the driver is composed"
        );
    }
    // Each start proof is decided at once, with the node file's setting where it has one; the
    // proofs that need the node host (the vCPU cgroup's) are not.
    for capability in START_PROOFS {
        assert!(names.contains(&capability), "{capability:?}");
    }
    assert!(!names.contains(&HostCapability::FirecrackerVcpuResize));
    let setting_of = |wanted: HostCapability| {
        control
            .iter()
            .find(|(capability, _)| *capability == wanted)
            .map(|(_, setting)| *setting)
    };
    assert_eq!(
        setting_of(HostCapability::CgroupIo),
        Some(Some(Setting::Off))
    );
    assert_eq!(
        setting_of(HostCapability::FirecrackerDiscard),
        Some(Some(Setting::On))
    );
    assert_eq!(setting_of(HostCapability::FirecrackerRounds), Some(None));
    configuration.network.native.enabled = true;
    let native = decided_capabilities(
        Process::Control,
        Some(BackendKind::Firecracker),
        &configuration,
    );
    assert!(native.len() > control.len());
    let decided = |list: &[(HostCapability, Option<Setting>)], wanted| {
        list.iter().any(|(capability, _)| *capability == wanted)
    };
    // The node proves its cgroup tree always, and its network where it has one of its own.
    for capability in [HostCapability::CgroupV2, HostCapability::CloneIntoCgroup] {
        assert!(decided(&control, capability), "{capability:?}");
    }
    for capability in [
        HostCapability::NfTablesDestroy,
        HostCapability::NativeNetwork,
    ] {
        assert!(!decided(&control, capability), "{capability:?}");
        assert!(decided(&native, capability), "{capability:?}");
    }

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
    // Cloud Hypervisor decides `lower_dax` by its own pmem proof, and none of Firecracker's
    // other proofs.
    assert!(cloud.iter().any(|(c, _)| *c == HostCapability::LowerDax));
    assert!(
        !cloud
            .iter()
            .any(|(c, _)| START_PROOFS.contains(c) && *c != HostCapability::LowerDax)
    );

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

/// A Firecracker that reports `version`, snapshot state 14.0 and `flags` in its help.
fn firecracker(version: &str, flags: &str) -> String {
    format!(
        "case \"$1\" in\n--version) echo 'Firecracker v{version}' ;;\n--snapshot-version) echo 'v14.0.0' ;;\n*) echo '{flags}' ;;\nesac"
    )
}

/// A PVM host's kernel keeps a guest's page tables in its VMM's group: the limit has their room.
#[test]
fn a_vmm_of_a_pvm_host_has_room_for_its_guest_s_shadow_pages() {
    let mut configuration = configured(Configured::Firecracker);
    let limit = |configuration: &NodeConfiguration, shadow_pages| {
        super::memory_overhead(configuration, shadow_pages).memory_max_bytes(8_192, 4) >> 20
    };
    let hardware = limit(&configuration, false);
    assert_eq!(limit(&configuration, true), hardware + 8 * 41);
    configuration
        .capacity
        .overhead
        .pvm_shadow_limit_per_guest_gib_mib = 82;
    assert_eq!(limit(&configuration, true), hardware + 8 * 82);
    assert_eq!(limit(&configuration, false), hardware);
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
    configuration.pool.process.ready_leaves = 96;
    configuration.capacity.overhead.memory_base_mib = 60;
    configuration.capacity.overhead.memory_per_vcpu_mib = 5;
    configuration.capacity.memory.vmm_page_cache_mib = 200;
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
    // What the kernel allows a VMM is what the ledger charges for it and the page cache.
    assert_eq!(
        config.overhead.memory_max_bytes(2_048, 2) >> 20,
        2_048 + 60 + 2 * 16 + 2 * 5 + 200
    );
    assert!(!host_config.shadow_pages);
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
    assert_eq!(host_config.ready_leaves, 96, "pool.process.ready_leaves");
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

    // A VMM opens the host's `userfaultfd` only on a node that pages guests.
    let opened = |capabilities: &HostCapabilities| {
        let inputs = BackendInputs {
            configuration: &configuration,
            owner_key: OwnerKey::from_bytes([7; 32]),
            runtime: runtime.handle().clone(),
            capabilities,
            host: Some(&host),
            netns: "/run/netns/ariso-abc".into(),
        };
        firecracker_config(&inputs).unwrap().1.ruleset.devices
    };
    assert_eq!(opened(&capabilities), [PathBuf::from("/dev/kvm")]);
    let pages = HostCapabilities::decide(
        Process::Control,
        &[
            (HostCapability::Landlock, None),
            (HostCapability::Userfaultfd, Some(Setting::On)),
        ],
        &Present,
        &CapabilityFamily::new(),
    );
    let devices = ["/dev/kvm", "/dev/userfaultfd"].map(PathBuf::from);
    assert_eq!(opened(&pages.unwrap()), devices);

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

/// Only Linux: a node with real guests reads the host's memory from `/proc/meminfo`.
#[cfg(target_os = "linux")]
#[test]
fn the_cloud_hypervisor_driver_is_composed_from_the_node_file_and_the_host() {
    let dir = tempfile::tempdir().unwrap();
    let binary = fake_binary(
        dir.path(),
        "cloud-hypervisor",
        "echo 'cloud-hypervisor v55.0.0'\necho 'Enabled features: [\"io_uring\", \"kvm\"]'",
    );
    let mut configuration = configured(Configured::CloudHv);
    configuration.node.system_dir = data_dir(dir.path());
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
    assert_eq!(
        config.ready_leaves,
        configuration.pool.process.ready_leaves as usize
    );
    assert_ne!(config.backend_start, 0, "drawn from a new process epoch");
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
    // A VMM spawned before its VM is known gets its own directory in each data directory's
    // delta root: a node with no data directory keeps its deltas in its system directory.
    assert_eq!(
        config.ruleset.delta_roots,
        vec![configuration.node.system_dir.join("deltas")]
    );
    // Guests of firmware are of the default size, and the host has memory for one of these.
    let mut large = configuration.clone();
    large.vmm.cloud_hv.runtime.boot.kind = "uefi".to_owned();
    large.machine.default_mem_mib = 1 << 40;
    // The default requests leave a host of 4 CPUs or fewer none to sell.
    let components = &mut large.capacity.components;
    components.control.cpu_millicores = 0;
    components.remote.cpu_millicores = 0;
    components.network.cpu_millicores = 0;
    let stock = BackendInputs {
        configuration: &large,
        owner_key: OwnerKey::from_bytes([7; 32]),
        runtime: runtime.handle().clone(),
        capabilities: &capabilities,
        host: Some(&host),
        netns: "/run/netns/ariso-abc".into(),
    }
    .process_stock(BackendKind::CloudHypervisor)
    .unwrap();
    assert_eq!((stock.low_watermark, stock.high_watermark), (1, 1));
    assert_eq!(stock.ready_leaves, 1);
    let mut split = configuration.clone();
    split.node.data_dirs = vec!["/data0".into(), "/data1".into()];
    let split_config = cloud_hypervisor_config(&BackendInputs {
        configuration: &split,
        owner_key: OwnerKey::from_bytes([7; 32]),
        runtime: runtime.handle().clone(),
        capabilities: &capabilities,
        host: Some(&host),
        netns: "/run/netns/ariso-abc".into(),
    })
    .unwrap();
    assert_eq!(
        split_config.ruleset.delta_roots,
        vec![
            PathBuf::from("/data0/deltas"),
            PathBuf::from("/data1/deltas")
        ]
    );
    // A node with no CPU template catalog applies no profile; one with a catalog writes its
    // profiles in its run directory.
    assert_eq!(config.cpu_profile_dir, None);
    let mut cataloged = configuration.clone();
    cataloged.cpu.templates = vec!["/etc/agentrun/cpu/baseline.json".into()];
    let cataloged_config = cloud_hypervisor_config(&BackendInputs {
        configuration: &cataloged,
        owner_key: OwnerKey::from_bytes([7; 32]),
        runtime: runtime.handle().clone(),
        capabilities: &capabilities,
        host: Some(&host),
        netns: "/run/netns/ariso-abc".into(),
    })
    .unwrap();
    assert_eq!(
        cataloged_config.cpu_profile_dir,
        Some(configuration.node.run_dir.join("cpu-profiles"))
    );

    // A binary the process did not qualify is refused.
    let unqualified = decided(&[HostCapability::Landlock]);
    let inputs = BackendInputs {
        capabilities: &unqualified,
        ..inputs
    };
    assert!(cloud_hypervisor_config(&inputs).is_err());
}

#[test]
fn every_vmm_reads_each_data_directorys_stores_and_the_first_ones_scratch_bases() {
    let mut configuration = configured(Configured::CloudHv);
    configuration.node.data_dirs = vec!["/data0".into(), "/data1".into()];
    configuration.vmm.tools_drive = Some("/opt/tools/tools.erofs".into());
    let stores = vmm_store_dirs(&configuration);
    let expected: Vec<PathBuf> = [
        "/data0/tools",
        "/data0/decoded",
        "/data0/materialized",
        "/data1/tools",
        "/data1/decoded",
        "/data1/materialized",
        "/data0/scratch-bases",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect();
    assert_eq!(stores, expected);
    // A VMM's ruleset reads each of them, beside its kernel's and its tools drives' directories.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let capabilities = decided(&[]);
    let inputs = BackendInputs {
        configuration: &configuration,
        owner_key: OwnerKey::from_bytes([7; 32]),
        runtime: runtime.handle().clone(),
        capabilities: &capabilities,
        host: None,
        netns: "/run/netns/ariso-abc".into(),
    };
    let read = inputs.read_only_dirs(Some(Path::new("/opt/ch/vmlinux")));
    assert_eq!(read[0], Path::new("/opt/ch"));
    assert!(read.contains(&PathBuf::from("/opt/tools")));
    assert_eq!(read[read.len() - stores.len()..], stores[..]);
    // A node with no data directory keeps its stores in its system directory.
    let lone = configured(Configured::CloudHv);
    let system = lone.node.system_dir.clone();
    assert_eq!(
        vmm_store_dirs(&lone),
        vec![
            system.join("tools"),
            system.join("decoded"),
            system.join("materialized"),
            system.join("scratch-bases"),
        ]
    );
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

/// The log lines written while `run` runs, as the control process's log writes them.
fn logged<T>(run: impl FnOnce() -> T) -> (T, String) {
    #[derive(Clone, Default)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Capture {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Capture {
        type Writer = Capture;

        fn make_writer(&'a self) -> Self::Writer {
            self.clone()
        }
    }

    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(capture.clone())
        .with_ansi(false)
        .finish();
    let value = tracing::subscriber::with_default(subscriber, run);
    let text = String::from_utf8(capture.0.lock().clone()).unwrap();
    (value, text)
}

/// The line of `log` that names `capability`.
fn line_of(log: &str, capability: HostCapability) -> &str {
    let name = format!("\"{}\"", capability.as_str());
    log.lines()
        .find(|line| line.contains(&name))
        .unwrap_or_else(|| panic!("no line names {name}: {log}"))
}

/// A host whose binary qualifies where `qualified`, whose other probes find every capability
/// present, and which lacks the kernel precondition of the pagemap and of the loop drive; a
/// start proof's answer, once handed, is what its probe finds.
struct ProvingHost {
    qualified: bool,
    proofs: Vec<(HostCapability, ProbeOutcome)>,
}

impl ProvingHost {
    fn new(qualified: bool) -> Self {
        Self {
            qualified,
            proofs: Vec::new(),
        }
    }
}

impl Prober for ProvingHost {
    fn probe(&self, capability: HostCapability) -> ProbeOutcome {
        if let Some((_, found)) = self.proofs.iter().find(|(named, _)| *named == capability) {
            return found.clone();
        }
        match capability {
            HostCapability::Firecracker if !self.qualified => {
                ProbeOutcome::absent("Firecracker v1.10.0 is older than 1.17.0")
            }
            HostCapability::Landlock => {
                ProbeOutcome::present("Landlock ABI 6; each VMM is restricted at ABI 6")
            }
            _ => ProbeOutcome::present("present"),
        }
    }

    fn precondition(&self, capability: HostCapability) -> ProbeOutcome {
        match capability {
            HostCapability::FirecrackerPagemap => {
                ProbeOutcome::absent("PAGEMAP_SCAN: Inappropriate ioctl for device")
            }
            HostCapability::FirecrackerDirectIo => {
                ProbeOutcome::absent("/dev/loop-control: No such file or directory")
            }
            _ => ProbeOutcome::present("no kernel precondition"),
        }
    }
}

#[test]
fn the_start_proofs_run_only_for_a_named_binary_that_qualifies() {
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = configured(Configured::Firecracker);
    configuration.node.system_dir = dir.path().join("system");
    let wanted = decided_capabilities(
        Process::Control,
        Some(BackendKind::Firecracker),
        &configuration,
    );
    // No binary named: nothing to prove; the decision refuses the start by the binary's probe.
    assert!(start_proof_answers(&ProvingHost::new(true), &wanted, &configuration).is_empty());

    // A binary that does not qualify starts no VMM, and the log says which probe it failed.
    configuration.vmm.firecracker.binary = Some(fake_binary(dir.path(), "firecracker", "exit 3"));
    let (answers, log) =
        logged(|| start_proof_answers(&ProvingHost::new(false), &wanted, &configuration));
    assert!(answers.is_empty());
    assert!(
        log.contains("no start-up proof runs: the binary does not qualify"),
        "{log}"
    );
    assert!(log.contains("\"firecracker\""), "{log}");
    assert!(!configuration.node.system_dir.join("proofs").exists());
}

#[test]
fn each_start_proof_runs_as_its_setting_asks_and_a_failed_one_refuses_what_must_hold() {
    use HostCapability as C;
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = configured(Configured::Firecracker);
    configuration.node.system_dir = dir.path().join("system");
    // A binary that exits at once: every proof that starts it fails. No guest kernel is named,
    // so the proofs that boot a guest fail too.
    configuration.vmm.firecracker.binary = Some(fake_binary(dir.path(), "firecracker", "exit 3"));
    configuration.vmm.firecracker.discard_writable_drives = Choice::Off;
    configuration.vmm.firecracker.burst_restores_at = 0;
    configuration.remote_block.lower_dax = Choice::On;
    let wanted = decided_capabilities(
        Process::Control,
        Some(BackendKind::Firecracker),
        &configuration,
    );
    // Outside any runtime: the proofs' requests run on their calling thread.
    let answers = start_proof_answers(&ProvingHost::new(true), &wanted, &configuration);
    // `off` asks no proof (discard, and read advice with no burst); the required capabilities,
    // the default `on` (direct I/O), `on` (a lower as DAX) and `auto` ask theirs.
    let proved: Vec<_> = answers.iter().map(|(capability, _)| *capability).collect();
    assert_eq!(
        proved,
        vec![
            C::FirecrackerTapQueue,
            C::FirecrackerMemoryRuns,
            C::FirecrackerDirectIo,
            C::FirecrackerRounds,
            C::FirecrackerPagemap,
            C::FirecrackerPmemDevice,
            C::LowerDax,
        ]
    );
    let found = |capability: HostCapability| {
        answers
            .iter()
            .find(|(named, _)| *named == capability)
            .map(|(_, found)| found.clone())
            .unwrap()
    };
    assert!(
        answers.iter().all(|(_, found)| !found.present),
        "{answers:?}"
    );
    assert!(
        found(C::FirecrackerMemoryRuns)
            .found
            .contains("did not listen"),
        "{answers:?}"
    );
    // An absent kernel precondition answers for its proof, which does not run.
    assert_eq!(
        found(C::FirecrackerPagemap),
        ProbeOutcome::absent("PAGEMAP_SCAN: Inappropriate ioctl for device")
    );
    assert_eq!(
        found(C::FirecrackerDirectIo),
        ProbeOutcome::absent("/dev/loop-control: No such file or directory")
    );
    // The TAP queue proof needs no kernel: it fails on the binary, as the memory runs proof.
    assert!(
        found(C::FirecrackerTapQueue)
            .found
            .contains("did not listen")
            || found(C::FirecrackerTapQueue)
                .found
                .contains("no TAP queue was made"),
        "{answers:?}"
    );
    for capability in [C::FirecrackerRounds, C::FirecrackerPmemDevice, C::LowerDax] {
        assert!(
            found(capability).found.contains("names no kernel"),
            "{answers:?}"
        );
    }
    // A failed proof is not kept: the next start proves it again.
    let kept = configuration.node.system_dir.join("proofs");
    assert!(!kept.join("memory-runs.json").exists());

    // The decision takes each answer as its probe's: one line per capability, every refusal
    // named, the start refused by the first.
    let host = ProvingHost {
        qualified: true,
        proofs: answers,
    };
    let (decided, log) = logged(|| {
        HostCapabilities::decide(Process::Control, &wanted, &host, &CapabilityFamily::new())
    });
    let refusal = decided.unwrap_err().to_string();
    assert!(refusal.contains("firecracker_tap_queue"), "{refusal}");
    for capability in [
        C::FirecrackerTapQueue,
        C::FirecrackerMemoryRuns,
        C::FirecrackerDirectIo,
        C::LowerDax,
    ] {
        assert!(
            line_of(&log, capability).contains("capability refused"),
            "{log}"
        );
    }
    for capability in [
        C::FirecrackerRounds,
        C::FirecrackerPagemap,
        C::FirecrackerPmemDevice,
    ] {
        let line = line_of(&log, capability);
        assert!(line.contains("capability decided"), "{line}");
        assert!(line.contains("enabled=false"), "{line}");
    }
    for capability in [C::FirecrackerDiscard, C::FirecrackerReadAdvice] {
        let line = line_of(&log, capability);
        assert!(line.contains("capability decided"), "{line}");
        assert!(line.contains("not probed"), "{line}");
    }

    // Where every proof the node asks held, each feature it asks is on and the node starts.
    let host = ProvingHost {
        qualified: true,
        proofs: START_PROOFS
            .into_iter()
            .map(|capability| (capability, ProbeOutcome::present("proved")))
            .collect(),
    };
    let decided =
        HostCapabilities::decide(Process::Control, &wanted, &host, &CapabilityFamily::new())
            .unwrap();
    for capability in proved {
        assert!(decided.is_enabled(capability), "{capability:?}");
    }
    assert!(!decided.is_enabled(C::FirecrackerDiscard));
    assert!(!decided.is_enabled(C::FirecrackerReadAdvice));
}

#[test]
fn a_firecracker_pool_keeps_the_isolated_shapes_a_start_takes() {
    use agentrun_vmm_driver::pool::{PoolConfig, ProcessPool};
    let shapes: Vec<&str> = super::FIRECRACKER_STOCK
        .iter()
        .map(|shape| shape.as_str())
        .collect();
    assert_eq!(shapes, ["isolated", "isolated_resizable"]);
    let config = PoolConfig {
        low_watermark: 4,
        high_watermark: 8,
        ..PoolConfig::default()
    };
    let now = std::time::Instant::now();
    let mut pool: ProcessPool<()> =
        ProcessPool::new(config, &super::FIRECRACKER_STOCK, now).unwrap();
    for shape in super::FIRECRACKER_STOCK {
        assert!(pool.target(shape).unwrap_or(0) > 0, "{}", shape.as_str());
    }
    let planned = pool.plan_builds(now);
    assert!(!planned.is_empty());
    for reservation in planned {
        let _ = pool.settle(
            reservation,
            agentrun_vmm_driver::pool::BuildOutcome::Failed,
            now,
        );
    }
}

#[test]
fn a_firecracker_node_with_native_networking_stocks_the_jailed_shapes_too() {
    let names = |shapes: Vec<JailShape>| -> Vec<&'static str> {
        shapes.iter().map(|shape| shape.as_str()).collect()
    };
    assert_eq!(
        names(super::firecracker_stock(false)),
        ["isolated", "isolated_resizable"]
    );
    assert_eq!(
        names(super::firecracker_stock(true)),
        [
            "isolated",
            "isolated_resizable",
            "jailed",
            "jailed_resizable"
        ]
    );
    // The node file's native network decides it.
    let mut configuration = configured(Configured::Firecracker);
    configuration.network.native.enabled = false;
    assert_eq!(
        names(super::firecracker_stock(
            configuration.network.native.enabled
        ))
        .len(),
        2
    );
}

#[test]
fn a_cloud_hypervisor_node_runs_its_own_pmem_proof_and_none_of_firecrackers() {
    use HostCapability as C;
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = configured(Configured::CloudHv);
    configuration.node.system_dir = dir.path().join("system");
    let proofs = configuration.node.system_dir.join("proofs");
    let wanted = decided_capabilities(
        Process::Control,
        Some(BackendKind::CloudHypervisor),
        &configuration,
    );
    let answers = |configuration: &NodeConfiguration| {
        cloud_hypervisor_proof_answers(&ProvingHost::new(true), &wanted, configuration)
    };
    // No binary named: the proof cannot run, and says why.
    let found = answers(&configuration);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, C::LowerDax);
    assert!(!found[0].1.present);
    assert!(
        found[0].1.found.contains("vmm.cloud_hv.binary"),
        "{found:?}"
    );

    // A Firecracker binary alone: still no Cloud Hypervisor binary, and no Firecracker proof
    // runs on a Cloud Hypervisor node.
    configuration.vmm.firecracker.binary = Some(fake_binary(dir.path(), "firecracker", "exit 3"));
    let found = answers(&configuration);
    assert!(
        found[0].1.found.contains("vmm.cloud_hv.binary"),
        "{found:?}"
    );
    let mut prober = agentrun_capability::HostProber::new(probe_context(Some(&configuration)));
    prove_at_start(
        BackendKind::CloudHypervisor,
        &mut prober,
        &wanted,
        &configuration,
    );
    assert!(!proofs.exists(), "no proof ran");

    // A binary but no kernel.
    configuration.vmm.cloud_hv.binary = Some(fake_binary(dir.path(), "cloud-hypervisor", "exit 3"));
    let found = answers(&configuration);
    assert!(
        found[0].1.found.contains("vmm.cloud_hv.kernel"),
        "{found:?}"
    );

    // A boot that fails keeps no answer.
    let kernel = dir.path().join("vmlinux");
    let tools = dir.path().join("tools.erofs");
    std::fs::write(&kernel, b"kernel").unwrap();
    std::fs::write(&tools, b"tools").unwrap();
    configuration.vmm.cloud_hv.kernel = Some(kernel);
    configuration.vmm.tools_drive = Some(tools);
    let found = answers(&configuration);
    assert!(!found[0].1.present, "{found:?}");
    assert!(
        !proofs
            .join(agentrun_vmm_cloud_hypervisor::pmem_proof::KEPT_FILE)
            .exists()
    );

    // `off` asks no proof.
    configuration.remote_block.lower_dax = Choice::Off;
    let wanted = decided_capabilities(
        Process::Control,
        Some(BackendKind::CloudHypervisor),
        &configuration,
    );
    assert!(
        cloud_hypervisor_proof_answers(&ProvingHost::new(true), &wanted, &configuration).is_empty()
    );
}

#[test]
fn an_unqualified_cloud_hypervisor_binary_runs_no_pmem_proof() {
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = configured(Configured::CloudHv);
    configuration.node.system_dir = dir.path().join("system");
    let proofs = configuration.node.system_dir.join("proofs");
    let kernel = dir.path().join("vmlinux");
    let tools = dir.path().join("tools.erofs");
    std::fs::write(&kernel, b"kernel").unwrap();
    std::fs::write(&tools, b"tools").unwrap();
    configuration.vmm.cloud_hv.binary = Some(fake_binary(dir.path(), "cloud-hypervisor", "exit 3"));
    configuration.vmm.cloud_hv.kernel = Some(kernel);
    configuration.vmm.tools_drive = Some(tools);
    let wanted = decided_capabilities(
        Process::Control,
        Some(BackendKind::CloudHypervisor),
        &configuration,
    );
    let mut unqualified = ProvingHost::new(true);
    unqualified.proofs.push((
        HostCapability::CloudHypervisor,
        ProbeOutcome::absent("cloud-hypervisor v40.0 is older than the oldest qualified"),
    ));
    assert!(
        cloud_hypervisor_proof_answers(&unqualified, &wanted, &configuration).is_empty(),
        "a binary that does not qualify runs no proof"
    );
    assert!(!proofs.exists(), "no proof touched its directory");
    // The same binary qualified runs its proof.
    let found = cloud_hypervisor_proof_answers(&ProvingHost::new(true), &wanted, &configuration);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].0, HostCapability::LowerDax);
}

/// A UEFI runtime of `os` whose firmware is `firmware`'s bytes.
fn uefi_runtime(
    os: agentrun_node_config::GuestOs,
    firmware: &[u8],
) -> agentrun_node_config::RuntimeSettings {
    use sha2::Digest as _;
    agentrun_node_config::RuntimeSettings {
        platform: agentrun_node_config::PlatformSettings {
            os,
            architecture: Some("x86_64".into()),
        },
        boot: agentrun_node_config::BootSettings {
            kind: "uefi".into(),
            firmware: Some(agentrun_node_config::FirmwareSettings {
                sha256: sha2::Sha256::digest(firmware)
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect(),
                size_bytes: firmware.len() as u64,
            }),
            firmware_state: None,
            disk: Some(agentrun_node_config::SectorSettings {
                logical_sector_bytes: 512,
                physical_sector_bytes: 512,
            }),
            vm_shape: (os == agentrun_node_config::GuestOs::Macos).then_some(
                agentrun_node_config::VmShapeSettings {
                    vcpus: 4,
                    memory_mib: 8_192,
                },
            ),
        },
    }
}

/// Only Linux: a node with real guests reads the host's memory from `/proc/meminfo`.
#[cfg(target_os = "linux")]
#[test]
fn a_uefi_node_checks_its_firmware_once_and_takes_its_launch_profile() {
    use agentrun_node_config::GuestOs;
    let dir = tempfile::tempdir().unwrap();
    let binary = fake_binary(
        dir.path(),
        "cloud-hypervisor",
        "echo 'cloud-hypervisor v55.0.0'\necho 'Enabled features: [\"io_uring\", \"kvm\"]'",
    );
    let firmware_dir = dir.path().join("firmware");
    std::fs::create_dir_all(&firmware_dir).unwrap();
    let firmware = firmware_dir.join("CLOUDHV.fd");
    let bytes = vec![0x5au8; 64 << 10];
    std::fs::write(&firmware, &bytes).unwrap();
    std::fs::set_permissions(&firmware, std::fs::Permissions::from_mode(0o444)).unwrap();
    let mut configuration = configured(Configured::CloudHv);
    configuration.node.system_dir = data_dir(dir.path());
    configuration.node.run_dir = dir.path().join("run");
    // What the node sells is measured on the machine that runs the test, which may have no more
    // CPUs than a node keeps for itself.
    configuration.capacity.cpu.reserved = 0;
    let components = &mut configuration.capacity.components;
    for component in [
        &mut components.control,
        &mut components.remote,
        &mut components.network,
    ] {
        component.cpu_millicores = 0;
    }
    configuration.vmm.cloud_hv.binary = Some(binary);
    configuration.vmm.cloud_hv.firmware = Some(firmware.clone());
    configuration.vmm.cloud_hv.runtime = uefi_runtime(GuestOs::Windows, &bytes);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let host = host();
    let qualified = decided(&[HostCapability::Landlock, HostCapability::CloudHypervisor]);
    let config_of = |configuration: &NodeConfiguration, capabilities| {
        cloud_hypervisor_config(&BackendInputs {
            configuration,
            owner_key: OwnerKey::from_bytes([7; 32]),
            runtime: runtime.handle().clone(),
            capabilities,
            host: Some(&host),
            netns: "/run/netns/ariso-abc".into(),
        })
    };
    // Windows: its firmware handed over and read only to the VMM, and no display devices: it
    // serves its desktop over its network.
    let config = config_of(&configuration, &qualified).unwrap();
    assert_eq!(config.firmware.as_deref(), Some(firmware.as_path()));
    assert!(config.ruleset.read_only_dirs.contains(&firmware_dir));
    assert_eq!(config.kernel, None);
    assert!(config.desktop.is_none());
    assert!(config.ruleset.display_dir.is_none());
    assert_eq!(config.max_phys_bits, None);

    // macOS starts only where KVM scales the TSC; there it sees 39 address bits.
    let mut macos = configuration.clone();
    macos.vmm.cloud_hv.runtime = uefi_runtime(GuestOs::Macos, &bytes);
    let error = config_of(&macos, &qualified).unwrap_err();
    assert!(error.to_string().contains("TSC"), "{error}");
    let scaling = decided(&[
        HostCapability::Landlock,
        HostCapability::CloudHypervisor,
        HostCapability::KvmTscControl,
    ]);
    let config = config_of(&macos, &scaling).unwrap();
    assert_eq!(config.max_phys_bits, Some(39));
    // Only a Linux guest has a balloon, and only a VMM of one starts a thread for it.
    assert!(!config.balloon_free_page_reporting);
    // The directory of its VMMs' displays exists before any is spawned.
    let display = configuration.node.run_dir.join(super::DISPLAY_DIR);
    assert_eq!(
        config.ruleset.display_dir.as_deref(),
        Some(display.as_path())
    );
    assert!(display.is_dir());
    let desktop = config.desktop.unwrap();
    assert_eq!(
        desktop.framebuffer_bytes,
        agentrun_artifact_format::DESKTOP_FRAMEBUFFER_BYTES
    );
    assert_eq!(desktop.display_dir, display);
    // A kernel-booted node has neither a desktop nor a display directory.
    let mut kernel = configuration.clone();
    kernel.vmm.cloud_hv.runtime = Default::default();
    let kernel = config_of(&kernel, &qualified).unwrap();
    assert!(kernel.desktop.is_none());
    assert!(kernel.ruleset.display_dir.is_none());
    assert!(kernel.balloon_free_page_reporting);

    // A firmware that is writable, or not the runtime's, fails the start.
    let mut other = configuration.clone();
    other.vmm.cloud_hv.runtime = uefi_runtime(GuestOs::Windows, b"other firmware");
    assert!(config_of(&other, &qualified).is_err());
    std::fs::set_permissions(&firmware, std::fs::Permissions::from_mode(0o644)).unwrap();
    let error = format!("{:?}", config_of(&configuration, &qualified).unwrap_err());
    assert!(error.contains("writable"), "{error}");
}
