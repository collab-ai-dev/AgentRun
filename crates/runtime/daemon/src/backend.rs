//! The VMM backend behind the engine, chosen by the node file: Firecracker or Cloud Hypervisor on
//! a qualified host, the first of them the host qualifies for `auto`, and the simulated backend
//! only for the development profile.
//!
//! Each backend is composed from the node file, the capabilities the control process decided at
//! its start, the host's facts read once ([`HostFacts`]) and the owner lease key. The VMMs run in
//! the node's empty network namespace, made at the node's first start and opened at every later
//! one so VMMs that outlive a restart stay in it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_capability::{
    Access, CapabilityKind, HostCapabilities, HostCapability, HostProber, PathAccess, ProbeContext,
    ProbeOutcome, ProbeSource, Prober, Process, Setting,
};
use agentrun_node::flat::{DiskMeter, DiskReading};
use agentrun_node_config::{
    Backend as Configured, Choice, GuestProfile, NodeConfiguration, ProcessPoolSettings,
};
use agentrun_vmm_cloud_hypervisor::features::BinaryVersion;
use agentrun_vmm_cloud_hypervisor::{CloudHypervisorDriver, MemoryAnswer};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_driver::jail::account::AccountConfig;
use agentrun_vmm_driver::jail::cgroup::{CgroupTree, MemoryOverhead};
use agentrun_vmm_driver::jail::ruleset::RulesetInputs;
use agentrun_vmm_driver::pool::PoolConfig;
use agentrun_vmm_driver::proofs::cloud_hypervisor_proofs;
use agentrun_vmm_driver::timeouts::Timeouts;
use agentrun_vmm_firecracker::FirecrackerDriver;
use agentrun_vmm_firecracker::config::{
    BinaryFacts, CaptureWrites, FirecrackerConfig, NodeFeatures,
};
use agentrun_vmm_firecracker::host::{NodeHost, NodeHostConfig};
use agentrun_vmm_firecracker::start_proofs::{self, ProofInputs, START_PROOFS};
use agentrun_vmm_ir::{HostPath, JailNetwork, JailShape, KvmAbiClass, OwnerKey};
use agentrun_vmm_simulated::{SimBackend, SimConfig, SimHost};

use crate::error::{DaemonError, Result, boxed};

/// A VMM backend the binary composes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BackendKind {
    /// Firecracker.
    Firecracker,
    /// Cloud Hypervisor.
    CloudHypervisor,
    /// The simulated backend: no KVM, no isolation, no guest.
    Simulated,
}

impl BackendKind {
    /// The backend's name in the node file.
    pub const fn as_str(self) -> &'static str {
        match self {
            BackendKind::Firecracker => "firecracker",
            BackendKind::CloudHypervisor => "cloud-hv",
            BackendKind::Simulated => "simulated",
        }
    }

    /// The capability that qualifies the backend's binary.
    pub const fn capability(self) -> Option<HostCapability> {
        match self {
            BackendKind::Firecracker => Some(HostCapability::Firecracker),
            BackendKind::CloudHypervisor => Some(HostCapability::CloudHypervisor),
            BackendKind::Simulated => None,
        }
    }
}

/// The backend of `configuration`: the development profile runs the simulated backend and only
/// it; a node file names a real backend, or `auto` for the first one whose binary the node file
/// names and the host qualifies (`qualified`), Firecracker first.
pub fn choose(
    configuration: &NodeConfiguration,
    dev: bool,
    qualified: impl Fn(BackendKind) -> bool,
) -> Result<BackendKind> {
    let vmm = &configuration.vmm;
    match (vmm.backend, dev) {
        (Some(Configured::Simulated), true) => Ok(BackendKind::Simulated),
        (_, true) => Err(DaemonError::refused(
            "the development profile runs the simulated backend",
        )),
        (Some(Configured::Simulated), false) => Err(DaemonError::refused(
            "the simulated backend runs only in the development profile (agentrund --dev)",
        )),
        (Some(Configured::Firecracker), false) => Ok(BackendKind::Firecracker),
        (Some(Configured::CloudHv), false) => Ok(BackendKind::CloudHypervisor),
        (Some(Configured::Auto), false) => [
            (BackendKind::Firecracker, vmm.firecracker.binary.is_some()),
            (BackendKind::CloudHypervisor, vmm.cloud_hv.binary.is_some()),
        ]
        .into_iter()
        .find(|(kind, named)| *named && qualified(*kind))
        .map(|(kind, _)| kind)
        .ok_or_else(|| {
            DaemonError::refused(
                "vmm.backend = auto: the host qualifies no backend whose binary the node file names",
            )
        }),
        (None, false) => Err(DaemonError::refused("vmm.backend is required")),
    }
}

/// The probes' context of a node file: its binaries, the network profile's families, and the
/// paths a VMM account must use.
pub fn probe_context(configuration: Option<&NodeConfiguration>) -> ProbeContext {
    let mut context = ProbeContext::default();
    let Some(configuration) = configuration else {
        return context;
    };
    let vmm = &configuration.vmm;
    if let Some(binary) = &vmm.firecracker.binary {
        context.firecracker.clone_from(binary);
    }
    if let Some(binary) = &vmm.cloud_hv.binary {
        context.cloud_hypervisor.clone_from(binary);
    }
    let profile = configuration.network.native.guest_profile;
    context.ipv4 = profile != GuestProfile::Ipv6Only;
    context.ipv6 = profile != GuestProfile::Ipv4Only;
    let read = Access {
        read: true,
        write: false,
        execute: false,
    };
    let run = Access {
        execute: true,
        ..read
    };
    let open = Access {
        write: true,
        ..read
    };
    let mut paths: Vec<PathAccess> = Vec::new();
    // The named backend's binary and its kernel or firmware; under `auto`, each backend's whose binary is there.
    // Another backend's files are not this node's to judge: a Firecracker node runs on a host
    // with no Cloud Hypervisor.
    let used = |backend: Configured, binary: &Option<PathBuf>| match vmm.backend {
        Some(Configured::Auto) => binary.as_ref().is_some_and(|binary| binary.exists()),
        Some(named) => named == backend,
        None => false,
    };
    let uefi = vmm.cloud_hv.runtime.is_uefi();
    for (backend, binary, booted) in [
        (
            Configured::Firecracker,
            &vmm.firecracker.binary,
            &vmm.firecracker.kernel,
        ),
        (
            Configured::CloudHv,
            &vmm.cloud_hv.binary,
            if uefi {
                &vmm.cloud_hv.firmware
            } else {
                &vmm.cloud_hv.kernel
            },
        ),
    ] {
        if !used(backend, binary) {
            continue;
        }
        paths.extend(binary.iter().map(|path| PathAccess {
            path: path.clone(),
            access: run,
        }));
        paths.extend(booted.iter().map(|path| PathAccess {
            path: path.clone(),
            access: read,
        }));
    }
    paths.push(PathAccess {
        path: PathBuf::from("/dev/kvm"),
        access: open,
    });
    let node = &configuration.node;
    for dir in std::iter::once(node.system_dir.clone()).chain(node.data_dirs()) {
        paths.push(PathAccess {
            path: dir,
            access: run,
        });
    }
    context.vmm_paths = paths;
    let groups = std::fs::read_to_string("/etc/group").unwrap_or_default();
    let kvm_gid = std::fs::metadata("/dev/kvm")
        .ok()
        .map(|metadata| std::os::unix::fs::MetadataExt::gid(&metadata));
    context.vmm_account = Some(probe_account(configuration, &groups, kvm_gid));
    context
}

/// The account the probes judge the VMMs' paths for: a VMM account of the backend the node file
/// names (the first of its range, `account_base`, which owns no file), a member of the VMMs'
/// group and of `/dev/kvm`'s group, as `/etc/group` (`group_file`) and `/dev/kvm` (`kvm_gid`)
/// name them; a group the host lacks is left out.
pub fn probe_account(
    configuration: &NodeConfiguration,
    group_file: &str,
    kvm_gid: Option<u32>,
) -> agentrun_capability::VmmAccount {
    let kind = match configuration.vmm.backend {
        Some(Configured::CloudHv) => BackendKind::CloudHypervisor,
        _ => BackendKind::Firecracker,
    };
    let account = vmm_account(configuration, kind);
    let gids = group_id(group_file, &account.account_group)
        .into_iter()
        .chain(kvm_gid)
        .collect();
    agentrun_capability::VmmAccount {
        uid: account.account_base,
        gids,
    }
}

fn setting(choice: Choice) -> Setting {
    match choice {
        Choice::Auto => Setting::Auto,
        Choice::On => Setting::On,
        Choice::Off => Setting::Off,
    }
}

/// What the node file sets an optional capability's `key` to; none for a key it does not have.
fn configured_setting(configuration: &NodeConfiguration, key: &str) -> Option<Setting> {
    let vmm = &configuration.vmm;
    let block = &configuration.remote_block;
    let choice = match key {
        "vmm.cgroup_io" => vmm.cgroup_io,
        "vmm.cgroup_pids" => vmm.cgroup_pids,
        "vmm.firecracker.memory_device" => vmm.firecracker.memory_device,
        "vmm.firecracker.written_pages" => vmm.firecracker.written_pages,
        "vmm.firecracker.discard_writable_drives" => vmm.firecracker.discard_writable_drives,
        "vmm.firecracker.burst_restores_at" if vmm.firecracker.burst_restores_at == 0 => {
            Choice::Off
        }
        "vmm.firecracker.burst_restores_at" => Choice::Auto,
        "remote_memory.userfaultfd" => configuration.remote_memory.userfaultfd,
        "remote_block.lower_dax" => block.lower_dax,
        "remote_block.device.worker_recovery" => block.device.worker_recovery,
        "node.landlock" => configuration.node.landlock,
        "pool.ublk.update_size" => configuration.pool.ublk.update_size,
        "pool.ublk.cachestat" => configuration.pool.ublk.cachestat,
        _ => return None,
    };
    Some(setting(choice))
}

/// Whether a node of backend `kind` can use `capability` at all.
pub fn belongs_to(capability: HostCapability, kind: BackendKind) -> bool {
    let name = capability.as_str();
    match kind {
        BackendKind::Firecracker => !name.starts_with("cloud_hypervisor"),
        BackendKind::CloudHypervisor => !name.starts_with("firecracker"),
        BackendKind::Simulated => false,
    }
}

/// What a control process proves of its host itself, before anything of the node is made on it
/// ([`node_proof_answers`]).
pub const NODE_PROOFS: [HostCapability; 4] = [
    HostCapability::CgroupV2,
    HostCapability::CloneIntoCgroup,
    HostCapability::NfTablesDestroy,
    HostCapability::NativeNetwork,
];

/// What a process decides of its host at its start: every capability it uses that the
/// capability crate probes whole (a kernel or a binary probe), each one the node proves itself
/// ([`NODE_PROOFS`]), and each one the backend's driver
/// crate proves before the driver is composed (Firecracker's [`START_PROOFS`], Cloud
/// Hypervisor's pmem proof), of the backend it runs, with the node file's setting where it has one. Any other capability whose proof needs a
/// VMM booted is not decided here, and the path it would open stays closed. Required
/// capabilities that hold only with native networking are decided only where it is on.
pub fn decided_capabilities(
    process: Process,
    kind: Option<BackendKind>,
    configuration: &NodeConfiguration,
) -> Vec<(HostCapability, Option<Setting>)> {
    let native = configuration.network.native.enabled;
    HostCapability::used_by(process)
        .filter(|capability| {
            let spec = capability.spec();
            let probed_whole = matches!(spec.source, ProbeSource::Kernel | ProbeSource::Binary)
                || (NODE_PROOFS.contains(capability) && kind != Some(BackendKind::Simulated))
                || (kind == Some(BackendKind::Firecracker) && START_PROOFS.contains(capability))
                || (kind == Some(BackendKind::CloudHypervisor)
                    && agentrun_vmm_cloud_hypervisor::pmem_proof::START_PROOFS
                        .contains(capability));
            let applies = match spec.condition {
                None => true,
                Some(condition) if condition.contains("native networking") => native,
                Some(condition) if condition.contains("simulated backend") => {
                    kind.is_some_and(|kind| kind != BackendKind::Simulated)
                }
                // This build serves no device: a capability only a device needs is not decided.
                Some(_) => false,
            };
            let backend = kind.is_none_or(|kind| belongs_to(*capability, kind));
            probed_whole && applies && backend
        })
        .map(|capability| {
            let setting = match capability.spec().kind {
                CapabilityKind::Optional { setting, .. } => {
                    setting.and_then(|key| configured_setting(configuration, key))
                }
                CapabilityKind::Required | CapabilityKind::Automatic => None,
            };
            (capability, setting)
        })
        .collect()
}

/// The capabilities of a binary that qualifies it before any proof starts a VMM of it: its
/// version and state format, and the flags every node VMM starts with.
const QUALIFIES_BEFORE_PROOFS: [HostCapability; 3] = [
    HostCapability::Firecracker,
    HostCapability::FirecrackerVmAhead,
    HostCapability::FirecrackerThreadsAhead,
];

/// Hands `prober` the answer of each proof the decision of `wanted` asks before the driver is
/// composed: the node's own ([`node_proof_answers`]), and beside them those of the backend `kind`,
/// Firecracker's ([`start_proof_answers`]) or Cloud
/// Hypervisor's ([`cloud_hypervisor_proof_answers`]). Only the node's own backend proves: a
/// Cloud Hypervisor node whose node file also names a Firecracker binary runs none of
/// Firecracker's proofs, which would answer `lower_dax` for the wrong VMM.
pub fn prove_at_start(
    kind: BackendKind,
    prober: &mut HostProber,
    wanted: &[(HostCapability, Option<Setting>)],
    configuration: &NodeConfiguration,
) {
    let host = &*prober;
    let answers = std::thread::scope(|scope| {
        let own = scope.spawn(|| node_proof_answers(wanted, configuration));
        let mut answers = match kind {
            BackendKind::Firecracker => start_proof_answers(host, wanted, configuration),
            BackendKind::CloudHypervisor => {
                cloud_hypervisor_proof_answers(host, wanted, configuration)
            }
            BackendKind::Simulated => Vec::new(),
        };
        answers.extend(own.join().unwrap_or_default());
        answers
    });
    for (capability, outcome) in answers {
        prober.add_proof(capability, outcome);
    }
}

/// Runs the node's own proofs that the decision of `wanted` asks, and answers what each found:
/// the cgroup tree and a process born in a leaf of it, in a group of the proof alone; and the
/// whole of the native network, in a network namespace of the proof alone. They start no VMM.
#[cfg(target_os = "linux")]
pub fn node_proof_answers(
    wanted: &[(HostCapability, Option<Setting>)],
    configuration: &NodeConfiguration,
) -> Vec<(HostCapability, ProbeOutcome)> {
    use HostCapability as C;

    let asks = |of: [C; 2]| wanted.iter().any(|(capability, _)| of.contains(capability));
    fn answer<E: std::error::Error>(
        proof: std::result::Result<(), E>,
        holds: &str,
    ) -> ProbeOutcome {
        match proof {
            Ok(()) => ProbeOutcome::present(holds),
            Err(error) => ProbeOutcome::absent(crate::guest_firmware::with_causes(&error)),
        }
    }
    let mut answers = Vec::new();
    if asks([C::CgroupV2, C::CloneIntoCgroup]) {
        let (tree, born) = CgroupTree::prove(Path::new(CGROUP_MOUNT));
        let holds = "a tree with cpu and memory was made and removed";
        answers.push((C::CgroupV2, answer(tree, holds)));
        let holds = "a process was made in a leaf of it";
        answers.push((C::CloneIntoCgroup, answer(born, holds)));
    }
    if asks([C::NfTablesDestroy, C::NativeNetwork]) {
        match network_proof(configuration) {
            Ok(proof) => {
                let holds = "a set gave up an element it held and one it did not";
                answers.push((C::NfTablesDestroy, answer(proof.destroys, holds)));
                let holds = "a hub, a slot and a sweep of it were made in a namespace and removed";
                answers.push((C::NativeNetwork, answer(proof.builds, holds)));
            }
            Err(why) => answers.extend(
                [C::NfTablesDestroy, C::NativeNetwork]
                    .map(|capability| (capability, ProbeOutcome::absent(why.clone()))),
            ),
        }
    }
    answers
}

#[cfg(target_os = "linux")]
fn network_proof(
    configuration: &NodeConfiguration,
) -> std::result::Result<agentrun_net::NetworkProof, String> {
    let text = crate::guest_firmware::with_causes;
    // Of no node: whatever the node's name and marks are, the kernel is asked for the same.
    let node = agentrun_identity::NodeId::parse("proof").map_err(|error| text(&error))?;
    let marks = agentrun_net::MarkRange::DEFAULT;
    let settings =
        crate::native::NativeSettings::of(configuration, node, (marks.prefix(), marks.mask()))
            .map_err(|error| text(&error))?;
    let tables = agentrun_net::HubTables::new(settings.hub);
    agentrun_net::prove_network(&settings.plan, &tables).map_err(|error| text(&error))
}

/// Off Linux there is no host to prove.
#[cfg(not(target_os = "linux"))]
pub fn node_proof_answers(
    _wanted: &[(HostCapability, Option<Setting>)],
    _configuration: &NodeConfiguration,
) -> Vec<(HostCapability, ProbeOutcome)> {
    Vec::new()
}

/// The Cloud Hypervisor proofs the decision of `wanted` asks before the driver is composed: the
/// pmem (DAX) proof of `lower_dax`, after its kernel precondition. It runs only once the binary
/// qualifies by `prober`'s own probe, which is checked before the proof starts a VMM: a binary
/// that does not qualify runs none, and the decision refuses it by its own probe. Its answer is
/// kept in the system directory's `proofs/` per binary, kernel, tools drive and host kernel.
pub fn cloud_hypervisor_proof_answers(
    prober: &(dyn Prober + Sync),
    wanted: &[(HostCapability, Option<Setting>)],
    configuration: &NodeConfiguration,
) -> Vec<(HostCapability, ProbeOutcome)> {
    if !start_proofs::asks_proof(wanted, HostCapability::LowerDax) {
        return Vec::new();
    }
    if !prober.probe(HostCapability::CloudHypervisor).present {
        tracing::warn!(
            capability = HostCapability::CloudHypervisor.as_str(),
            "no start-up proof runs: the binary does not qualify"
        );
        return Vec::new();
    }
    let precondition = prober.precondition(HostCapability::LowerDax);
    if !precondition.present {
        return vec![(HostCapability::LowerDax, precondition)];
    }
    let settings = &configuration.vmm.cloud_hv;
    let dir = configuration.node.system_dir.join("proofs");
    let inputs = agentrun_vmm_cloud_hypervisor::pmem_proof::PmemInputs {
        binary: settings.binary.as_deref(),
        kernel: settings.kernel.as_deref(),
        tools: configuration.vmm.tools_drive.as_deref(),
        dir: &dir,
    };
    vec![(
        HostCapability::LowerDax,
        agentrun_vmm_cloud_hypervisor::pmem_proof::prove(&inputs),
    )]
}

/// Runs the Firecracker proofs that the decision of `wanted` asks before the driver is composed,
/// each per its setting ([`START_PROOFS`]), after its kernel precondition, and answers what each
/// found. They run only once the binary qualifies by `prober`'s own probes, which are checked
/// before any proof starts a VMM: a binary that does not qualify runs none, and the decision
/// refuses it by its own probe. The answers that held are kept in the system directory's
/// `proofs/`, so a restart proves again only what failed or changed.
pub fn start_proof_answers(
    prober: &(dyn Prober + Sync),
    wanted: &[(HostCapability, Option<Setting>)],
    configuration: &NodeConfiguration,
) -> Vec<(HostCapability, ProbeOutcome)> {
    let settings = &configuration.vmm.firecracker;
    let Some(binary) = settings.binary.as_deref() else {
        return Vec::new();
    };
    let unqualified = QUALIFIES_BEFORE_PROOFS
        .into_iter()
        .find(|capability| !prober.probe(*capability).present);
    if let Some(capability) = unqualified {
        tracing::warn!(
            capability = capability.as_str(),
            "no start-up proof runs: the binary does not qualify"
        );
        return Vec::new();
    }
    let dir = configuration.node.system_dir.join("proofs");
    let inputs = ProofInputs {
        binary,
        kernel: settings.kernel.as_deref(),
        tools: configuration.vmm.tools_drive.as_deref(),
        dir: &dir,
        tap_queue: Some(scratch_tap_queue),
    };
    start_proofs::prove(&inputs, wanted, &|capability| {
        prober.precondition(capability)
    })
}

/// A TAP queue of `mtu` in a network namespace of its own, for the TAP queue proof: the node's
/// namespaces are not touched, and the TAP goes with the last copy of the queue.
fn scratch_tap_queue(mtu: u32) -> std::result::Result<std::os::fd::OwnedFd, String> {
    agentrun_net::sys::TapQueue::scratch(mtu)
        .and_then(|queue| queue.lend())
        .map_err(|error| format!("no TAP queue was made: {error}"))
}

/// How the VMMs of backend `kind` run: the account base, group and core dumps the node file
/// names under `vmm.<backend>`; the simulated backend takes Firecracker's.
pub fn vmm_account(
    configuration: &NodeConfiguration,
    kind: BackendKind,
) -> agentrun_node_config::VmmAccount {
    match kind {
        BackendKind::CloudHypervisor => configuration.vmm.cloud_hv.account(),
        BackendKind::Firecracker | BackendKind::Simulated => {
            configuration.vmm.firecracker.account()
        }
    }
}

/// The cgroup v2 mount.
pub const CGROUP_MOUNT: &str = "/sys/fs/cgroup";

/// What a real backend reads of its host once, at the control process's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostFacts {
    /// The host kernel's KVM ABI class.
    pub kvm_abi: KvmAbiClass,
    /// The host CPU's identity, which names the derived CPU template.
    pub cpu_identity: Vec<u8>,
    /// The group of `/dev/kvm`.
    pub kvm_gid: u32,
    /// The group of every VMM account.
    pub vmm_gid: u32,
    /// Whether the process runs as root, and so gives lent files to VMM accounts.
    pub root: bool,
}

/// The KVM ABI class of a kernel release (`6.8.0-45-generic`): `linux-<major>.<minor>`, with
/// `-pvm` on a PVM host.
pub fn kvm_abi(release: &str, pvm: bool) -> Result<KvmAbiClass> {
    let mut parts = release.trim().split(['.', '-', '+']);
    let number = |part: Option<&str>| part.and_then(|part| part.parse::<u32>().ok());
    match (number(parts.next()), number(parts.next())) {
        (Some(major), Some(minor)) => Ok(KvmAbiClass::Linux { major, minor, pvm }),
        _ => Err(DaemonError::refused(format!(
            "the kernel release {release:?} names no major and minor"
        ))),
    }
}

/// The host CPU's identity from `/proc/cpuinfo`: the first processor's vendor, family, model,
/// stepping and flags, one per line.
pub fn cpu_identity(cpuinfo: &str) -> Vec<u8> {
    let first = cpuinfo.split("\n\n").next().unwrap_or_default();
    let mut identity = String::new();
    for key in ["vendor_id", "cpu family", "model", "stepping", "flags"] {
        let value = first.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name.trim() == key).then(|| value.trim())
        });
        identity.push_str(key);
        identity.push('=');
        identity.push_str(value.unwrap_or_default());
        identity.push('\n');
    }
    identity.into_bytes()
}

/// The ID of group `name` in an `/etc/group` text.
pub fn group_id(group_file: &str, name: &str) -> Option<u32> {
    group_file.lines().find_map(|line| {
        let mut fields = line.split(':');
        (fields.next()? == name)
            .then(|| fields.nth(1)?.parse().ok())
            .flatten()
    })
}

/// The ID of user `name` in an `/etc/passwd` text.
pub fn user_id(passwd: &str, name: &str) -> Option<u32> {
    group_id(passwd, name)
}

/// The Landlock ABI a decided `landlock` capability found.
pub fn landlock_abi(capabilities: &HostCapabilities) -> Option<u32> {
    let found = &capabilities
        .decision(HostCapability::Landlock)?
        .probe
        .as_ref()?
        .found;
    let after = found.split("ABI ").nth(1)?;
    after
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

fn read(path: &str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|error| DaemonError::io("read", path, error))
}

impl HostFacts {
    /// Reads the running host, whose VMM accounts join `vmm_group`.
    pub fn read(vmm_group: &str) -> Result<HostFacts> {
        use std::os::unix::fs::MetadataExt;
        let release = read("/proc/sys/kernel/osrelease")?;
        let pvm = Path::new("/sys/module/kvm_pvm").exists();
        let kvm_gid = std::fs::metadata("/dev/kvm")
            .map_err(|error| DaemonError::io("read", "/dev/kvm", error))?
            .gid();
        let vmm_gid = group_id(&read("/etc/group")?, vmm_group).ok_or_else(|| {
            DaemonError::refused(format!(
                "the host has no group {vmm_group}: install the sysusers file"
            ))
        })?;
        Ok(HostFacts {
            kvm_abi: kvm_abi(&release, pvm)?,
            cpu_identity: cpu_identity(&read("/proc/cpuinfo")?),
            kvm_gid,
            vmm_gid,
            root: rustix::process::geteuid().is_root(),
        })
    }
}

/// What a backend is composed of.
#[derive(Debug)]
pub struct BackendInputs<'a> {
    /// The node file.
    pub configuration: &'a NodeConfiguration,
    /// The owner lease key every VMM's claim is verified with.
    pub owner_key: OwnerKey,
    /// The control process's runtime.
    pub runtime: tokio::runtime::Handle,
    /// What the control process decided of its host.
    pub capabilities: &'a HostCapabilities,
    /// The host's facts; `None` for the simulated backend.
    pub host: Option<&'a HostFacts>,
    /// The node's empty network namespace, bound under `/run/netns`.
    pub netns: PathBuf,
}

impl BackendInputs<'_> {
    fn host(&self) -> Result<&HostFacts> {
        self.host
            .ok_or_else(|| DaemonError::refused("a real backend needs the host's facts"))
    }

    /// Each data directory's delta root, the first data directory's first.
    fn delta_roots(&self) -> Vec<PathBuf> {
        self.configuration
            .node
            .data_dirs()
            .into_iter()
            .map(|dir| dir.join("deltas"))
            .collect()
    }

    fn account(&self, kind: BackendKind, host: &HostFacts) -> AccountConfig {
        let account = vmm_account(self.configuration, kind);
        AccountConfig {
            base: account.account_base,
            group_gid: host.vmm_gid,
            kvm_gid: host.kvm_gid,
            core_dumps: account.core_dumps,
        }
    }

    fn cgroups(&self) -> CgroupTree {
        let node = &self.configuration.node;
        CgroupTree::new(Path::new(CGROUP_MOUNT), &node.node_id, &node.system_dir)
    }

    /// Makes the node's cgroup tree (its group and `vms/`, `cpu` and `memory` enabled down to the
    /// leaves, and `io` and `pids` where they are decided present) before a real backend starts
    /// any VMM, and holds every VMM together to the node's schedulable memory (`vms/`
    /// `memory.max`). A leaf without the optional controllers only counts less.
    fn make_cgroups(&self, kind: BackendKind) -> Result<()> {
        #[cfg(target_os = "linux")]
        {
            let tree = self.cgroups();
            tree.make().map_err(|error| {
                DaemonError::io("make the node's cgroup tree", tree.root(), error)
            })?;
            for (capability, controller) in [
                (HostCapability::CgroupIo, "io"),
                (HostCapability::CgroupPids, "pids"),
            ] {
                if self.capabilities.is_enabled(capability)
                    && let Err(error) = tree.enable(controller)
                {
                    tracing::warn!(controller, %error, "the VMMs' cgroups go without a controller");
                }
            }
            let data_dir = self.first_data_dir();
            let mib = crate::control::schedulable_memory_mib(self.configuration, kind, &data_dir)?;
            tree.write_vms_memory_max(mib.saturating_mul(1 << 20))
                .map_err(|error| {
                    DaemonError::io(
                        "hold the VMMs to the node's schedulable memory",
                        tree.root(),
                        error,
                    )
                })?;
        }
        #[cfg(not(target_os = "linux"))]
        let _ = kind;
        Ok(())
    }

    fn first_data_dir(&self) -> PathBuf {
        let node = &self.configuration.node;
        (node.data_dirs().into_iter().next()).unwrap_or_else(|| node.system_dir.clone())
    }

    /// The stock of VMMs and of ready leaves: as the node file says, and where it tells how large
    /// the node's guests are, no more than the guests that the node's memory admits. A VMM of the
    /// stock costs a few MiB and a dozen threads, and one past the last guest is never taken.
    fn process_stock(&self, kind: BackendKind) -> Result<ProcessPoolSettings> {
        let wanted = self.configuration.pool.process;
        let Some(guest_mib) = self.configuration.guests_mem_mib() else {
            return Ok(wanted);
        };
        let sold = crate::control::sellable(self.configuration, kind, &self.first_data_dir())?;
        let guests = sold.memory_mib() / guest_mib.max(1);
        let stock = wanted.at_most(u32::try_from(guests).unwrap_or(u32::MAX));
        if stock != wanted {
            tracing::info!(
                guests,
                low_watermark = stock.low_watermark,
                high_watermark = stock.high_watermark,
                ready_leaves = stock.ready_leaves,
                "the stock of VMMs is held to the guests the node has memory for"
            );
        }
        Ok(stock)
    }

    fn pool(&self, stock: &ProcessPoolSettings) -> PoolConfig {
        PoolConfig {
            low_watermark: stock.low_watermark as usize,
            high_watermark: stock.high_watermark as usize,
            resizable_percent: stock.resizable_percent as usize,
            refill_concurrency: self.configuration.pool.refill_concurrency as usize,
            ..PoolConfig::default()
        }
    }

    /// What every VMM may read beside its own run and delta directories: its kernel's
    /// directory, the node's tools drives' directories, and the tools store, the decoded store
    /// and the assembled images of each data directory, the first one's scratch bases too.
    fn read_only_dirs(&self, kernel: Option<&Path>) -> Vec<PathBuf> {
        let vmm = &self.configuration.vmm;
        let mut dirs: Vec<PathBuf> = Vec::new();
        for file in [
            kernel,
            vmm.tools_drive.as_deref(),
            vmm.tools_drive_envd.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(dir) = file.parent()
                && !dirs.iter().any(|known| known == dir)
            {
                dirs.push(dir.to_path_buf());
            }
        }
        dirs.extend(vmm_store_dirs(self.configuration));
        dirs
    }
}

/// The stores every VMM may read, whatever it hosts: the tools store, the decoded store and the
/// assembled images of each data directory, the first one's scratch bases too. The start makes
/// each one that is missing before any VMM is spawned: a ruleset grants only what exists when
/// its VMM starts, and the node fills these stores later.
pub fn vmm_store_dirs(configuration: &NodeConfiguration) -> Vec<PathBuf> {
    let data_dirs = configuration.node.data_dirs();
    let mut dirs = Vec::with_capacity(data_dirs.len() * 3 + 1);
    for dir in &data_dirs {
        dirs.push(dir.join("tools"));
        dirs.push(dir.join("decoded"));
        dirs.push(dir.join("materialized"));
    }
    if let Some(first) = data_dirs.first() {
        dirs.push(first.join("scratch-bases"));
    }
    dirs
}

/// A backend the control process runs: its driver, composed from the node file.
pub trait Backend: Driver + Sized + 'static {
    /// Which backend it is.
    const KIND: BackendKind;
    /// The file a checkpoint of this backend holds its memory in.
    const MEMORY_FILE: &'static str;
    /// The backend captures a guest that stands on memory (a restore's, or an earlier
    /// capture's image) as a layer over it, where a full image is refused.
    const LAYERED_MEMORY: bool = false;

    /// Composes the driver.
    fn compose(inputs: &BackendInputs<'_>) -> Result<Self>;

    /// Runs the start-up proofs that run once the driver is composed (the ones the decision of
    /// the host's capabilities took are before it), and tells the driver what they found. A
    /// proof that fails leaves its feature off; the node starts either way.
    fn run_start_proofs(&self, _configuration: &NodeConfiguration) {}

    /// The disk guard's measurement of the host's filesystems: one `statvfs` each.
    fn disk_meter(&self) -> Arc<dyn DiskMeter> {
        Arc::new(Statvfs)
    }

    /// The backend's own metric families, which the control process serves beside its own.
    fn metric_collections() -> &'static [&'static dyn agentrun_metrics::Collection] {
        &[]
    }
}

/// The measurement of a host's filesystem: one `statvfs`, counting as available only what an
/// unprivileged writer may still take.
#[derive(Clone, Copy, Debug, Default)]
pub struct Statvfs;

impl DiskMeter for Statvfs {
    fn measure(&self, dir: &Path) -> Option<DiskReading> {
        let stat = rustix::fs::statvfs(dir).ok()?;
        Some(DiskReading {
            size: stat.f_blocks.saturating_mul(stat.f_frsize),
            available: stat.f_bavail.saturating_mul(stat.f_frsize),
        })
    }

    fn free_inodes(&self, dir: &Path) -> Option<u64> {
        let stat = rustix::fs::statvfs(dir).ok()?;
        (stat.f_files > 0).then_some(stat.f_favail)
    }
}

/// The simulated host's filesystems, as a scenario filled them.
#[derive(Clone, Debug)]
struct SimDisks(SimHost);

impl DiskMeter for SimDisks {
    fn measure(&self, _dir: &Path) -> Option<DiskReading> {
        let (size, available) = self.0.disk();
        Some(DiskReading { size, available })
    }
}

impl Backend for SimBackend {
    const KIND: BackendKind = BackendKind::Simulated;
    const MEMORY_FILE: &'static str = agentrun_vmm_simulated::MEMORY_FILE;
    const LAYERED_MEMORY: bool = true;

    fn compose(inputs: &BackendInputs<'_>) -> Result<Self> {
        // The VMs outlive the control process: one that starts again in this process adopts
        // what its predecessor left running.
        SimBackend::new(
            SimConfig::new(
                &inputs.configuration.node.system_dir,
                inputs.owner_key.clone(),
            ),
            SimHost::shared(&inputs.configuration.node.system_dir),
        )
        .map_err(boxed("compose the simulated backend"))
    }

    fn disk_meter(&self) -> Arc<dyn DiskMeter> {
        Arc::new(SimDisks(self.host().clone()))
    }
}

/// The isolated shapes a Firecracker node stocks: a pooled process of them serves a start that
/// lends no TAP queue and has no chain directory of its own.
pub const FIRECRACKER_STOCK: [JailShape; 2] = [
    JailShape::new(JailNetwork::Isolated, false),
    JailShape::new(JailNetwork::Isolated, true),
];

/// The jailed shapes a Firecracker node with native networking stocks beside them: a Firecracker
/// VMM takes its TAP queue only as a descriptor inherited at its spawn, so each such process is
/// born holding a ready slot's queue, and a start whose VM has a NIC claims it with its slot.
pub const FIRECRACKER_JAILED_STOCK: [JailShape; 2] = [
    JailShape::new(JailNetwork::Jailed, false),
    JailShape::new(JailNetwork::Jailed, true),
];

/// The shapes a Firecracker node stocks: the isolated ones, and the jailed ones where its native
/// network lends their processes their slots.
pub fn firecracker_stock(native_network: bool) -> Vec<JailShape> {
    let mut shapes = FIRECRACKER_STOCK.to_vec();
    if native_network {
        shapes.extend(FIRECRACKER_JAILED_STOCK);
    }
    shapes
}

/// The Firecracker driver's settings of the node file and the host.
pub fn firecracker_config(
    inputs: &BackendInputs<'_>,
) -> Result<(FirecrackerConfig, NodeHostConfig)> {
    let configuration = inputs.configuration;
    let settings = &configuration.vmm.firecracker;
    let host = inputs.host()?;
    let binary = settings
        .binary
        .clone()
        .ok_or_else(|| DaemonError::refused("vmm.firecracker.binary is required"))?;
    let facts = BinaryFacts::probe(&binary).map_err(boxed("probe the Firecracker binary"))?;
    let features = NodeFeatures::from_capabilities(inputs.capabilities);
    let landlock_abi = landlock_abi(inputs.capabilities)
        .ok_or_else(|| DaemonError::refused("the host's Landlock ABI is unknown"))?;
    let netns_path =
        HostPath::from_path(&inputs.netns).map_err(boxed("name the VMMs' network namespace"))?;
    let disk_queues = u16::try_from(settings.disk_queues)
        .map_err(|_| DaemonError::refused("vmm.firecracker.disk_queues is too large"))?;
    let node = &configuration.node;
    let shadow_pages = matches!(host.kvm_abi, KvmAbiClass::Linux { pvm: true, .. });
    let processes = inputs.process_stock(BackendKind::Firecracker)?;
    let host_config = NodeHostConfig {
        system_dir: node.system_dir.clone(),
        binary: binary.clone(),
        cgroups: inputs.cgroups(),
        account: inputs.account(BackendKind::Firecracker, host),
        landlock_abi,
        ruleset: RulesetInputs {
            vmm_binary: binary.clone(),
            read_only_dirs: inputs.read_only_dirs(settings.kernel.as_deref()),
            devices: [
                Some("/dev/kvm"),
                // The VMM of a paged guest makes the descriptor that its pager is given.
                (features.proofs.pager).then_some("/dev/userfaultfd"),
            ]
            .into_iter()
            .flatten()
            .map(PathBuf::from)
            .collect(),
            ..RulesetInputs::default()
        },
        // A VMM spawned before its VM is known gets its own directory in each, and a start lays
        // its VM out in one of them.
        delta_roots: inputs.delta_roots(),
        netns: inputs.netns.clone(),
        max_sandbox_connections: u64::from(configuration.network.ingress.max_sandbox_connections),
        direct_io: features.direct_io_block_devices,
        given_back_huge_pages: configuration.machine.given_back_huge_pages,
        shadow_pages,
        pool: inputs.pool(&processes),
        stock: firecracker_stock(configuration.network.native.enabled),
        spawn_threads: crate::control::spawn_threads(
            configuration,
            &crate::control::host_lanes(configuration),
        ),
        ready_leaves: processes.ready_leaves as usize,
        api_ready: Timeouts::FIRECRACKER.api_ready,
        change_owners: host.root,
    };
    let config = FirecrackerConfig {
        system_dir: node.system_dir.clone(),
        binary,
        template_helper: settings.cpu_template_helper.clone(),
        owner_key: inputs.owner_key.clone(),
        host_cpu_identity: host.cpu_identity.clone(),
        facts,
        kvm_abi: host.kvm_abi,
        guest_mark: guest_mark(configuration, BackendKind::Firecracker)?,
        features,
        track_dirty_pages: configuration.snapshot.mode
            == agentrun_node_config::SnapshotMode::SoftDirty,
        capture_writes: match configuration.vmm.capture_writes {
            agentrun_node_config::CaptureWrites::Direct => CaptureWrites::Direct,
            agentrun_node_config::CaptureWrites::Buffered => CaptureWrites::Buffered,
        },
        guest_disk_read_ahead_kib: settings.guest_disk_read_ahead_kib,
        disk_queues,
        burst_restores_at: settings.burst_restores_at,
        netns_path,
        timeouts: Timeouts::FIRECRACKER,
        overhead: memory_overhead(configuration, shadow_pages),
        runtime: inputs.runtime.clone(),
    };
    Ok((config, host_config))
}

/// What the state of this node's guests is marked with.
fn guest_mark(configuration: &NodeConfiguration, kind: BackendKind) -> Result<Option<String>> {
    crate::control::guest_base(configuration, kind).map(|base| base.runtime_of_roots().state_mark())
}

/// What the kernel's limit of a VMM allows beside its guest's memory: what the ledger charges
/// for it (`capacity.overhead`), and the page cache that nobody charges. A host that runs its
/// guests with `shadow_pages` holds their page tables in the VMM's group too: the limit has room
/// for all that KVM may keep, and the ledger charges what a guest is expected to use.
fn memory_overhead(configuration: &NodeConfiguration, shadow_pages: bool) -> MemoryOverhead {
    let overhead = configuration.capacity.overhead;
    let shadow_mib = if shadow_pages {
        overhead.pvm_shadow_limit_per_guest_gib_mib
    } else {
        0
    };
    MemoryOverhead {
        base_mib: overhead.memory_base_mib,
        per_guest_gib_mib: overhead.memory_per_guest_gib_mib.saturating_add(shadow_mib),
        per_vcpu_mib: overhead.memory_per_vcpu_mib,
        page_cache_mib: configuration.capacity.memory.vmm_page_cache_mib,
    }
}

impl Backend for FirecrackerDriver {
    const KIND: BackendKind = BackendKind::Firecracker;
    const MEMORY_FILE: &'static str = agentrun_vmm_firecracker::manifest::MEMORY_FILE;
    const LAYERED_MEMORY: bool = true;

    fn metric_collections() -> &'static [&'static dyn agentrun_metrics::Collection] {
        static COLLECTIONS: [&dyn agentrun_metrics::Collection; 3] = [
            &agentrun_vmm_driver::pool_metrics::METRICS,
            &agentrun_vmm_driver::slow_steps::METRICS,
            &agentrun_vmm_firecracker::burst::METRICS,
        ];
        &COLLECTIONS
    }

    fn compose(inputs: &BackendInputs<'_>) -> Result<Self> {
        let (config, host_config) = firecracker_config(inputs)?;
        inputs.make_cgroups(Self::KIND)?;
        let host = NodeHost::new(host_config).map_err(boxed("prepare the Firecracker host"))?;
        FirecrackerDriver::new(config, host).map_err(boxed("compose the Firecracker driver"))
    }

    fn run_start_proofs(&self, configuration: &NodeConfiguration) {
        let decided = |capability: HostCapability, choice: &str, enabled: bool, found: &str| {
            tracing::info!(
                process = "control",
                capability = capability.as_str(),
                choice,
                enabled,
                found,
                "capability decided"
            );
        };
        let Some(kernel) = configuration.vmm.firecracker.kernel.as_deref() else {
            let why = "no proof ran: vmm.firecracker.kernel names no kernel";
            decided(HostCapability::FirecrackerVcpuResize, "auto", false, why);
            decided(HostCapability::FirecrackerMemoryDevice, "auto", false, why);
            self.set_vcpu_cgroup_proved(false);
            self.set_memory_device_proved(false);
            return;
        };
        match self.prove_vcpu_cgroup(kernel) {
            Ok(found) => {
                decided(HostCapability::FirecrackerVcpuResize, "auto", true, &found);
                self.set_vcpu_cgroup_proved(true);
            }
            Err(why) => {
                decided(HostCapability::FirecrackerVcpuResize, "auto", false, &why);
                self.set_vcpu_cgroup_proved(false);
            }
        }
        let choice = configuration.vmm.firecracker.memory_device;
        let (proved, found) = match choice {
            Choice::Off => (
                false,
                "turned off by vmm.firecracker.memory_device".to_owned(),
            ),
            Choice::Auto | Choice::On => memory_device_proof(self, kernel, configuration),
        };
        let shown = match choice {
            Choice::Auto => "auto",
            Choice::On => "on",
            Choice::Off => "off",
        };
        decided(
            HostCapability::FirecrackerMemoryDevice,
            shown,
            proved,
            &found,
        );
        self.set_memory_device_proved(proved);
        let (grow, shrink, found) = match configuration.vmm.tools_drive.as_deref() {
            Some(tools) => memory_hotplug_proof(self, kernel, tools, configuration),
            None => (
                false,
                false,
                "no proof ran: vmm.tools_drive names no tools drive".to_owned(),
            ),
        };
        decided(
            HostCapability::FirecrackerMemoryHotplug,
            "auto",
            grow,
            &found,
        );
        decided(
            HostCapability::FirecrackerMemoryUnplug,
            "auto",
            grow && shrink,
            &found,
        );
        self.set_memory_hotplug_proved(grow, shrink);
    }
}

/// The memory device proof's answer. One that held is kept in the system directory for the same
/// files on the same host kernel; any other runs the proof again at the next start.
fn memory_device_proof(
    driver: &FirecrackerDriver,
    kernel: &std::path::Path,
    configuration: &NodeConfiguration,
) -> (bool, String) {
    use agentrun_vmm_firecracker::proofs;
    let config = driver.config();
    let dir = configuration.node.system_dir.join("proofs");
    let file = dir.join("memory-device.json");
    let key = match proofs::host_answer_key(&[&config.binary, kernel]) {
        Ok(key) => key,
        Err(error) => {
            return (
                false,
                format!("the binary or kernel is unreadable: {error}"),
            );
        }
    };
    if let Some(kept) = proofs::kept_answer(&file, &key)
        && kept.proved
    {
        return (true, format!("kept: {}", kept.found));
    }
    let answer = proofs::memory_device(&config.binary, kernel, &dir.join("memory-device"));
    let _ = std::fs::remove_dir_all(dir.join("memory-device"));
    let found = match answer {
        Ok(found) => found,
        Err(why) => return (false, why),
    };
    let kept = proofs::KeptProof {
        key,
        proved: true,
        found: found.clone(),
    };
    if let Err(error) = proofs::keep_answer(&file, &kept) {
        tracing::warn!(%error, "the memory device proof's answer is not kept");
    }
    (true, found)
}

/// The memory hotplug proofs' answer: whether a step plugged, whether it unplugged, and what was
/// found. It is kept as the memory device proof's is, and so is a guest kernel's refusal.
fn memory_hotplug_proof(
    driver: &FirecrackerDriver,
    kernel: &std::path::Path,
    tools: &std::path::Path,
    configuration: &NodeConfiguration,
) -> (bool, bool, String) {
    use agentrun_vmm_firecracker::proofs;
    let config = driver.config();
    let dir = configuration.node.system_dir.join("proofs");
    let file = dir.join("memory-hotplug.json");
    let key = match proofs::host_answer_key(&[&config.binary, kernel, tools]) {
        Ok(key) => key,
        Err(error) => {
            return (
                false,
                false,
                format!("the binary, kernel or tools drive is unreadable: {error}"),
            );
        }
    };
    // A kept answer records the unplug as `found`'s first word: `shrink` or `grow`.
    if let Some(kept) = proofs::kept_answer(&file, &key) {
        let shrink = kept.proved && kept.found.starts_with("shrink:");
        let found = kept
            .found
            .split_once(": ")
            .map_or(kept.found.as_str(), |(_, found)| found);
        return (kept.proved, shrink, format!("kept: {found}"));
    }
    let answer = proofs::memory_hotplug(&config.binary, kernel, tools, &dir.join("memory-hotplug"));
    let _ = std::fs::remove_dir_all(dir.join("memory-hotplug"));
    if !answer.is_final {
        return (answer.grow, answer.shrink, answer.found);
    }
    let word = if answer.shrink { "shrink" } else { "grow" };
    let kept = proofs::KeptProof {
        key,
        proved: answer.grow,
        found: format!("{word}: {}", answer.found),
    };
    if let Err(error) = proofs::keep_answer(&file, &kept) {
        tracing::warn!(%error, "the memory hotplug proofs' answer is not kept");
    }
    (answer.grow, answer.shrink, answer.found)
}

/// The Cloud Hypervisor driver's settings of the node file and the host.
pub fn cloud_hypervisor_config(
    inputs: &BackendInputs<'_>,
) -> Result<agentrun_vmm_cloud_hypervisor::CloudHypervisorConfig> {
    let configuration = inputs.configuration;
    let settings = &configuration.vmm.cloud_hv;
    let host = inputs.host()?;
    let binary = settings
        .binary
        .clone()
        .ok_or_else(|| DaemonError::refused("vmm.cloud_hv.binary is required"))?;
    let version =
        BinaryVersion::read(&binary).map_err(boxed("read the Cloud Hypervisor binary"))?;
    let mut config = agentrun_vmm_cloud_hypervisor::CloudHypervisorConfig::new(
        &configuration.node.system_dir,
        &binary,
        version,
        inputs.owner_key.clone(),
        host.kvm_abi,
        inputs.cgroups(),
        inputs.account(BackendKind::CloudHypervisor, host),
    );
    config
        .apply_capabilities(inputs.capabilities)
        .map_err(boxed("qualify the Cloud Hypervisor binary"))?;
    if let Some(abi) = landlock_abi(inputs.capabilities) {
        config.ruleset.landlock_abi = abi;
    }
    config.guest_mark = guest_mark(configuration, BackendKind::CloudHypervisor)?;
    config.kernel.clone_from(&settings.kernel);
    config.ruleset.read_only_dirs = inputs.read_only_dirs(settings.kernel.as_deref());
    if settings.runtime.is_uefi() {
        apply_uefi_runtime(&mut config, configuration)?;
    }
    // A VMM spawned before its VM is known gets its own directory in each delta root, and a
    // start lays its VM out in one of them.
    config.ruleset.delta_roots = inputs.delta_roots();
    config.host_cpu_identity.clone_from(&host.cpu_identity);
    // A node with a catalog writes its CPU profiles in a directory of its run directory, which
    // a host reset clears with the KVM they were rendered against.
    if configuration.cpu.has_catalog() {
        config.cpu_profile_dir = Some(
            configuration
                .node
                .run_dir
                .join(agentrun_vmm_cloud_hypervisor::cpu_profile::PROFILE_DIR),
        );
    }
    config.netns_path.clone_from(&inputs.netns);
    config.disk_queues = settings.disk_queues;
    config.guest_disk_read_ahead_kib = settings.guest_disk_read_ahead_kib;
    config.guest_flush = settings.guest_flush;
    config.overhead = memory_overhead(configuration, false);
    config.settle_wait = std::time::Duration::from_millis(configuration.local_cow.settle_wait_ms);
    config.burst_restores_at = settings.burst_restores_at;
    config.timeouts = Timeouts::cloud_hypervisor(std::time::Duration::from_millis(
        settings.api_ready_timeout_ms,
    ));
    let processes = inputs.process_stock(BackendKind::CloudHypervisor)?;
    config.pool = inputs.pool(&processes);
    config.ready_leaves = processes.ready_leaves as usize;
    // Only a guest of the node's kernel has a balloon: a stocked VMM of another starts no thread for
    // one.
    config.balloon_free_page_reporting =
        configuration.machine.balloon_free_page_reporting && !settings.runtime.is_uefi();
    config.given_back_huge_pages = configuration.machine.given_back_huge_pages;
    config.max_sandbox_connections =
        u64::from(configuration.network.ingress.max_sandbox_connections);
    Ok(config)
}

/// The directory of the desktop guests' display directories, under the run directory (a memory
/// filesystem).
pub const DISPLAY_DIR: &str = "display";

/// Takes a UEFI runtime (`vmm.cloud_hv.runtime`) into the driver's settings: its firmware,
/// checked once here (read only to everyone, of the runtime's size and SHA-256) and handed to
/// the driver with its directory read only to the VMM; from the runtime's launch profile, the
/// address bits and a desktop guest's display directory. A runtime that needs TSC scaling is
/// refused on a host whose KVM scales no TSC.
fn apply_uefi_runtime(
    config: &mut agentrun_vmm_cloud_hypervisor::CloudHypervisorConfig,
    configuration: &NodeConfiguration,
) -> Result<()> {
    let settings = &configuration.vmm.cloud_hv;
    let runtime = agentrun_node::node_runtime(&settings.runtime)
        .map_err(boxed("read vmm.cloud_hv.runtime"))?;
    let agentrun_artifact_format::Boot::Uefi { firmware, .. } = runtime.boot else {
        return Err(DaemonError::refused(
            "vmm.cloud_hv.runtime boots no UEFI firmware",
        ));
    };
    let path = settings.firmware.as_ref().ok_or_else(|| {
        DaemonError::refused("vmm.cloud_hv.firmware is required by a uefi runtime")
    })?;
    agentrun_node::check_firmware(path, &firmware).map_err(boxed("check vmm.cloud_hv.firmware"))?;
    let profile = runtime
        .check_launch()
        .map_err(boxed("the launch profile of vmm.cloud_hv.runtime"))?;
    if profile.tsc_scaling && !config.tsc_control {
        return Err(DaemonError::refused(format!(
            "a {} runtime starts only where KVM scales the guest's TSC, and this host's does not",
            profile.name
        )));
    }
    config.firmware = Some(path.clone());
    if let Some(dir) = path.parent()
        && !config
            .ruleset
            .read_only_dirs
            .iter()
            .any(|known| known == dir)
    {
        config.ruleset.read_only_dirs.push(dir.to_path_buf());
    }
    config.max_phys_bits = profile.address_bits;
    if profile.desktop {
        // Each VMM maps its framebuffer from its own directory here.
        let display_dir = configuration.node.run_dir.join(DISPLAY_DIR);
        std::fs::create_dir_all(&display_dir)
            .map_err(|error| DaemonError::io("create", &display_dir, error))?;
        config.ruleset.display_dir = Some(display_dir.clone());
        config.desktop = Some(agentrun_vmm_cloud_hypervisor::config::DesktopSettings {
            framebuffer_bytes: profile.framebuffer_bytes,
            display_dir,
        });
    }
    Ok(())
}

impl Backend for CloudHypervisorDriver {
    const KIND: BackendKind = BackendKind::CloudHypervisor;
    const MEMORY_FILE: &'static str = agentrun_vmm_cloud_hypervisor::restore::MEMORY_FILE;
    const LAYERED_MEMORY: bool = true;

    fn metric_collections() -> &'static [&'static dyn agentrun_metrics::Collection] {
        static COLLECTIONS: [&dyn agentrun_metrics::Collection; 3] = [
            &agentrun_vmm_driver::pool_metrics::METRICS,
            &agentrun_vmm_driver::slow_steps::METRICS,
            &agentrun_vmm_cloud_hypervisor::advice::METRICS,
        ];
        &COLLECTIONS
    }

    fn compose(inputs: &BackendInputs<'_>) -> Result<Self> {
        let config = cloud_hypervisor_config(inputs)?;
        inputs.make_cgroups(Self::KIND)?;
        let host = cloud_hypervisor_host(&inputs.netns)?;
        CloudHypervisorDriver::new(config, host)
            .map_err(boxed("compose the Cloud Hypervisor driver"))
    }

    /// The vCPU resize's facts, found with no VM, and the memory resize proof, which boots one
    /// on the node's kernel; each VM is checked against what they proved from then on.
    fn run_start_proofs(&self, configuration: &NodeConfiguration) {
        let decided = |capability: &str, enabled: bool, found: &str| {
            tracing::info!(
                process = "control",
                capability,
                choice = "auto",
                enabled,
                found,
                "capability decided"
            );
        };
        let memory = match self.config().kernel.as_deref() {
            Some(kernel) => cloud_hypervisor_memory_proof(self, kernel, configuration),
            None => MemoryAnswer::failed("no proof ran: vmm.cloud_hv.kernel names no kernel"),
        };
        let facts = self.resize_facts(&memory);
        match facts.vcpu_resize() {
            Ok(found) => decided(CLOUD_HYPERVISOR_VCPU_RESIZE, true, &found),
            Err(why) => decided(CLOUD_HYPERVISOR_VCPU_RESIZE, false, &why),
        }
        decided(CLOUD_HYPERVISOR_MEMORY_HOTPLUG, memory.grow, &memory.found);
        decided(
            CLOUD_HYPERVISOR_MEMORY_UNPLUG,
            memory.grow && memory.shrink,
            &memory.found,
        );
        if let Some(hint) = memory.hint() {
            tracing::warn!(found = %memory.found, "{hint}");
        }
        self.set_proofs(cloud_hypervisor_proofs(&facts));
    }
}

/// The names a Cloud Hypervisor node logs its resize proofs' decisions under.
const CLOUD_HYPERVISOR_VCPU_RESIZE: &str = "cloud_hypervisor_vcpu_resize";
const CLOUD_HYPERVISOR_MEMORY_HOTPLUG: &str = "cloud_hypervisor_memory_hotplug";
const CLOUD_HYPERVISOR_MEMORY_UNPLUG: &str = "cloud_hypervisor_memory_unplug";

/// The memory resize proof's answer on Cloud Hypervisor, kept in the system directory as
/// Firecracker's memory hotplug proofs' is.
fn cloud_hypervisor_memory_proof(
    driver: &CloudHypervisorDriver,
    kernel: &Path,
    configuration: &NodeConfiguration,
) -> MemoryAnswer {
    use agentrun_vmm_driver::proofs::{KeptProof, host_answer_key, keep_answer, kept_answer};
    let file = configuration
        .node
        .system_dir
        .join("proofs")
        .join("cloud-hypervisor-memory-resize.json");
    let key = match host_answer_key(&[&driver.config().binary, kernel]) {
        Ok(key) => key,
        Err(error) => {
            return MemoryAnswer::failed(format!("the binary or kernel is unreadable: {error}"));
        }
    };
    // A kept answer records the unplug as `found`'s first word: `shrink` or `grow`.
    if let Some(kept) = kept_answer(&file, &key) {
        let found = kept
            .found
            .split_once(": ")
            .map_or(kept.found.as_str(), |(_, found)| found);
        return MemoryAnswer {
            grow: kept.proved,
            shrink: kept.proved && kept.found.starts_with("shrink:"),
            found: format!("kept: {found}"),
            is_final: true,
        };
    }
    let answer = driver.prove_memory_resize(kernel);
    if answer.is_final {
        let word = if answer.shrink { "shrink" } else { "grow" };
        let kept = KeptProof {
            key,
            proved: answer.grow,
            found: format!("{word}: {}", answer.found),
        };
        if let Err(error) = keep_answer(&file, &kept) {
            tracing::warn!(%error, "the memory resize proof's answer is not kept");
        }
    }
    answer
}

#[cfg(target_os = "linux")]
fn cloud_hypervisor_host(
    netns: &Path,
) -> Result<Arc<dyn agentrun_vmm_cloud_hypervisor::host::ChHost>> {
    let host = agentrun_vmm_cloud_hypervisor::linux::LinuxHost::new(netns)
        .map_err(|error| DaemonError::io("open the VMMs' namespace", netns, error))?;
    Ok(Arc::new(host))
}

#[cfg(not(target_os = "linux"))]
fn cloud_hypervisor_host(
    _netns: &Path,
) -> Result<Arc<dyn agentrun_vmm_cloud_hypervisor::host::ChHost>> {
    Err(crate::error::UnsupportedSnafu {
        what: "Cloud Hypervisor",
    }
    .build())
}

/// Opens the node's empty network namespace, making it at the node's first start.
pub fn vmm_namespace(configuration: &NodeConfiguration) -> Result<PathBuf> {
    let node = agentrun_identity::NodeId::parse(&configuration.node.node_id)
        .map_err(boxed("read node.node_id"))?;
    let name = agentrun_net::HostNames::new(node).isolated_namespace();
    // Off Linux there are no network namespaces: the make refuses.
    #[cfg(target_os = "linux")]
    let made = agentrun_net::sys::NetNamespace::open_or_create(&name);
    #[cfg(not(target_os = "linux"))]
    let made = agentrun_net::sys::NetNamespace::create(&name);
    made.map_err(boxed("make the VMMs' network namespace"))?;
    Ok(PathBuf::from("/run/netns").join(name))
}

#[cfg(test)]
#[path = "backend.test.rs"]
mod tests;
