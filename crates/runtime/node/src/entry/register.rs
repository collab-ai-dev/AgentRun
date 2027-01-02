//! Templates on the node: a node-configured template's registration.
//!
//! A name is an alias for one identity, the backend and the root's manifest digest: registering
//! other content under a held name is a conflict, the same content is idempotent. A name is 1 to
//! 128 bytes of `[A-Za-z0-9_.-]`. A registration checks that the backend is the linked one, the
//! guest runtime the node's, the root an overlay upper, the start's argv not empty and with no
//! empty argument, no mount declared, the root's size above zero, and that a device-only VM
//! specification (1 vCPU, 1 MiB) passes the driver. The manifest is read at registration only,
//! from an absolute path within its size bound, and the lowers' manifests from the files their
//! digests name beside it, in attach order. Each image is decoded once into the decoded store
//! from the objects the manifests name in the same directory (a complete-local origin, as
//! `agentrun-remote-image encode-overlay` writes it). The registration saves the row, then holds
//! the template, whose record survives a restart.
//!
//! The VM is the node's guest kit: its runtime, its tools drive, its kernel and base command
//! line, its default size; the template contributes its root and its overlay stack.

use std::borrow::Cow;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{
    ArtifactKind, DiskChainDocument, MAX_CHAIN_DOCUMENT_BYTES, MAX_MANIFEST_BYTES, Manifest,
    RootRole,
};
use agentrun_domain::{BootShape, SandboxClass, SandboxLimits, Size};
use agentrun_guest_wire::boot::{ClosedSockets, SENTRY_NETWORK_NAMESPACES, SentryArguments};
use agentrun_identity::{ContentDigest, ObjectDigest};
use agentrun_node_store::{BodyCodec, TemplateRow, WriterUse};
use agentrun_vmm_driver::validate::check_description;
use agentrun_vmm_driver::{Driver, KernelFeatures};
use agentrun_vmm_ir::{
    BlockSize, DiskAtime, GuestRuntime, HostPath, HostProofs, ImageFile, OverlayStack,
    OverlayTransport, Root, RootBacking, RootLayout, ToolsDrive, VmDescription, VmSpec,
};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::subsystems::{HeadDisk, ResolvedTemplate, TemplateHead, TemplateHooks, chain_documents};

/// The longest template name.
const NAME_MAX_BYTES: usize = 128;

/// The node's guest kit: what every VM of a node-configured template boots with besides its
/// root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestKit {
    /// The one guest runtime the node boots.
    pub runtime: GuestRuntime,
    /// The runtime spelled as a root's, where the node's guests boot UEFI: the one a whole disk
    /// boots under.
    pub root_runtime: Option<agentrun_artifact_format::Runtime>,
    /// The tools drive: the image a Linux guest boots from (a UEFI guest's agent disk), and its
    /// agent's wire.
    pub tools: ToolsDrive,
    /// The drive of a start with the SDK daemon, where the node has one: [`GuestKit::for_start`]
    /// puts it in the place of `tools`.
    pub sdk: Option<ConfiguredDrive>,
    /// The guest kernel of a kernel-booted guest.
    pub kernel: Option<HostPath>,
    /// The node's base command line.
    pub boot_args: String,
    /// The kernel features the node keeps; a cold boot's line turns the others off.
    pub kernel_features: KernelFeatures,
    /// The size a boot that names none runs at.
    pub default_size: Size,
    /// The access-time mode of the guest's writable disks.
    pub disk_atime: DiskAtime,
    /// Whether the guest reports its free pages.
    pub free_page_hinting: bool,
    /// The guest's network profile.
    pub network_adapter_profile_version: u32,
    /// The sentry revision the tools drive's attestation names, where the drive carries a
    /// sentry.
    pub sentry_revision: Option<String>,
    /// The switcher revision the kernel's attestation names, where its kernel carries the
    /// switcher.
    pub switcher_revision: Option<String>,
}

impl GuestKit {
    /// Holds the kit's drives in the tools pool under `data_dir`, where its guests open them: a
    /// file put at a configured path later changes no guest.
    pub fn hold_in_pool(&mut self, data_dir: &Path) -> Result<()> {
        let sdk = self.sdk.as_mut().map(|sdk| &mut sdk.tools);
        for drive in std::iter::once(&mut self.tools).chain(sdk) {
            crate::entry::pushed_tools::hold_configured(data_dir, drive)?;
        }
        Ok(())
    }

    /// The kit with the revisions its tools drive's sentry and its kernel's switcher carry.
    pub fn with_sentry(
        mut self,
        sentry_revision: Option<String>,
        switcher_revision: Option<String>,
    ) -> GuestKit {
        self.sentry_revision = sentry_revision;
        self.switcher_revision = switcher_revision;
        self
    }

    /// The kit with `sdk`, the drive of its starts with the SDK daemon.
    pub fn with_sdk(mut self, sdk: Option<ConfiguredDrive>) -> GuestKit {
        self.sdk = sdk;
        self
    }

    /// The kit as a start boots it: with its SDK drive where the start asks for the SDK daemon
    /// (`envd`), and its plain one otherwise; none where the node has no SDK drive.
    pub fn for_start(&self, envd: bool) -> Option<Cow<'_, GuestKit>> {
        if !envd {
            return Some(Cow::Borrowed(self));
        }
        let sdk = self.sdk.as_ref()?;
        Some(Cow::Owned(GuestKit {
            tools: sdk.tools.clone(),
            sentry_revision: sdk.sentry_revision.clone(),
            ..self.clone()
        }))
    }

    /// Whether a sentry guest that boots `kernel` runs here, `Err` with why not. The node's own
    /// kernel is judged with the node's own drive. A version's kernel is another: the store pinned
    /// it with the version's drive, both of one sentry, whatever this node's file names.
    pub fn serves_sentry_on(&self, kernel: Option<&HostPath>) -> std::result::Result<(), String> {
        if kernel.is_some() && kernel != self.kernel.as_ref() {
            return Ok(());
        }
        self.serves_sentry()
    }

    /// Whether the kit serves a sentry guest: a drive that carries a sentry, an attested
    /// kernel whose switcher revision is the sentry's, and an x86_64 Linux guest. `Err` with
    /// why not.
    pub fn serves_sentry(&self) -> std::result::Result<(), String> {
        if self.runtime.os != agentrun_vmm_ir::GuestOs::Linux
            || self.runtime.architecture != agentrun_vmm_ir::GuestArch::X86_64
        {
            return Err("a sentry guest is an x86_64 Linux guest".to_owned());
        }
        let Some(sentry) = &self.sentry_revision else {
            return Err("the node's tools drive carries no sentry".to_owned());
        };
        match &self.switcher_revision {
            Some(switcher) if switcher == sentry => Ok(()),
            Some(switcher) => Err(format!(
                "the kernel's switcher revision {switcher} is not the sentry's {sentry}"
            )),
            None => Err("the node's kernel is not attested with a switcher".to_owned()),
        }
    }
    /// The kit the node file gives a node of `backend` whose guests are of `architecture`,
    /// booting `tools`: [`GuestBase::of_node_file`] with the tools drive.
    pub fn of_node_file(
        control: &agentrun_node_config::ControlSection<'_>,
        backend: agentrun_node_config::Backend,
        architecture: agentrun_vmm_ir::GuestArch,
        tools: ToolsDrive,
    ) -> Result<GuestKit> {
        Ok(GuestBase::of_node_file(control, backend, architecture)?.with_tools(tools))
    }
}

/// What every VM the node builds boots with besides its root and its tools: the node's guest
/// runtime, kernel and base command line, its default size and its disks' access-time mode. A
/// node-configured template adds the node's tools drive; a registered template the tools image
/// and kernel its version pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestBase {
    /// The node's guest runtime.
    pub runtime: GuestRuntime,
    /// The node's runtime spelled as a root's, where its guests boot UEFI: the one runtime a
    /// whole disk boots under on this node.
    pub root_runtime: Option<agentrun_artifact_format::Runtime>,
    /// The node's own kernel, which a version that pins none boots.
    pub kernel: Option<HostPath>,
    /// The node's base command line.
    pub boot_args: String,
    /// The backend's kernel features (`vmm.<backend>.kernel_features`): what a cold boot's line
    /// keeps on.
    pub kernel_features: KernelFeatures,
    /// The size a boot that names none runs at.
    pub default_size: Size,
    /// The access-time mode of the guest's writable disks.
    pub disk_atime: DiskAtime,
    /// Whether the guest reports its free pages.
    pub free_page_hinting: bool,
    /// The guest's network profile.
    pub network_adapter_profile_version: u32,
}

/// The base command line of a guest whose node file names none: no console (a serial console's
/// every byte is a VM exit), a reboot that ends the VMM, no keyboard probe, no timer check, no
/// RAID autodetection, no audit, and a quiet boot. It names no root on either backend: each
/// driver renders the tools drive as the guest's read-only root.
pub const DEFAULT_BOOT_ARGS: &str = "console=off reboot=k panic=1 i8042.dumbkbd no_timer_check noreplace-smp raid=noautodetect audit=0 quiet";

impl GuestBase {
    /// The base the node file gives a node of `backend` whose guests are of `architecture`:
    /// the backend's runtime, kernel, base command line and kernel features, the machine's
    /// default size and free page reporting, the template section's access-time mode
    /// (`noatime` where it names none). A base command line that names an argument the node
    /// renders is refused.
    pub fn of_node_file(
        control: &agentrun_node_config::ControlSection<'_>,
        backend: agentrun_node_config::Backend,
        architecture: agentrun_vmm_ir::GuestArch,
    ) -> Result<GuestBase> {
        let vmm = control.vmm;
        if backend == agentrun_node_config::Backend::CloudHv && vmm.cloud_hv.runtime.is_uefi() {
            return GuestBase::of_uefi(control);
        }
        // Only Firecracker's section names another kernel-booted system than Linux.
        let (os, kernel, boot_args, features) = match backend {
            agentrun_node_config::Backend::CloudHv => (
                agentrun_vmm_ir::GuestOs::Linux,
                vmm.cloud_hv.kernel.as_ref(),
                vmm.cloud_hv.boot_args.clone(),
                vmm.cloud_hv.kernel_features,
            ),
            _ => (
                match vmm.firecracker.runtime.platform.os {
                    agentrun_node_config::GuestOs::Linux => agentrun_vmm_ir::GuestOs::Linux,
                    agentrun_node_config::GuestOs::Android => agentrun_vmm_ir::GuestOs::Android,
                    other => {
                        return Err(invalid(format!(
                            "Firecracker boots no {} guest",
                            other.as_str()
                        )));
                    }
                },
                vmm.firecracker.kernel.as_ref(),
                vmm.firecracker.boot_args.clone(),
                vmm.firecracker.kernel_features,
            ),
        };
        let boot_args = boot_args.unwrap_or_else(|| DEFAULT_BOOT_ARGS.to_owned());
        agentrun_guest_wire::boot::base_command_line(&boot_args, false)
            .map_err(|error| invalid(format!("the node's base command line: {error}")))?;
        let machine = control.machine;
        let default_size = Size::new(machine.default_vcpus, machine.default_mem_mib)
            .map_err(|error| invalid(error.to_string()))?;
        let disk_atime = match control.template.disk_atime.as_deref() {
            None | Some("noatime") => DiskAtime::Noatime,
            Some("relatime") => DiskAtime::Relatime,
            Some(other) => return Err(invalid(format!("template.disk_atime {other}"))),
        };
        Ok(GuestBase {
            runtime: GuestRuntime {
                os,
                architecture,
                boot: agentrun_vmm_ir::GuestBoot::LinuxKernel,
            },
            root_runtime: None,
            kernel: kernel.map(|path| host_path(path)).transpose()?,
            boot_args,
            kernel_features: KernelFeatures {
                cpu_mitigations: features.cpu_mitigations,
                lockup_detector: features.lockup_detector,
                selinux: features.selinux,
                debugfs: features.debugfs,
                pv_spinlocks: features.pv_spinlocks,
            },
            default_size,
            disk_atime,
            free_page_hinting: machine.balloon_free_page_reporting,
            network_adapter_profile_version: 1,
        })
    }

    /// The base of a node of Cloud Hypervisor whose guests boot UEFI (`vmm.cloud_hv.runtime`):
    /// the runtime spelled as a root's, which must have a launch profile, no kernel and no base
    /// command line, and the machine's default size (a macOS runtime's one shape).
    fn of_uefi(control: &agentrun_node_config::ControlSection<'_>) -> Result<GuestBase> {
        let root_runtime = node_runtime(&control.vmm.cloud_hv.runtime)?;
        let machine = control.machine;
        let default_size = Size::new(machine.default_vcpus, machine.default_mem_mib)
            .map_err(|error| invalid(error.to_string()))?;
        let disk_atime = match control.template.disk_atime.as_deref() {
            None | Some("noatime") => DiskAtime::Noatime,
            Some("relatime") => DiskAtime::Relatime,
            Some(other) => return Err(invalid(format!("template.disk_atime {other}"))),
        };
        Ok(GuestBase {
            runtime: GuestRuntime {
                os: root_runtime.platform.os.into(),
                architecture: root_runtime.platform.architecture.into(),
                boot: agentrun_vmm_ir::GuestBoot::Uefi,
            },
            root_runtime: Some(root_runtime),
            kernel: None,
            boot_args: String::new(),
            kernel_features: KernelFeatures::default(),
            default_size,
            disk_atime,
            free_page_hinting: machine.balloon_free_page_reporting,
            network_adapter_profile_version: 1,
        })
    }

    /// The runtime a root boots under on this node, as a root names it.
    pub fn runtime_of_roots(&self) -> agentrun_artifact_format::Runtime {
        use agentrun_artifact_format::{Architecture, Boot, Os, Platform, Runtime};
        self.root_runtime.unwrap_or(Runtime {
            platform: Platform {
                os: match self.runtime.os {
                    agentrun_vmm_ir::GuestOs::Linux => Os::Linux,
                    agentrun_vmm_ir::GuestOs::Android => Os::Android,
                    agentrun_vmm_ir::GuestOs::Windows => Os::Windows,
                    agentrun_vmm_ir::GuestOs::Macos => Os::Macos,
                },
                architecture: match self.runtime.architecture {
                    agentrun_vmm_ir::GuestArch::X86_64 => Architecture::X86_64,
                    agentrun_vmm_ir::GuestArch::Aarch64 => Architecture::Aarch64,
                },
            },
            boot: Boot::LinuxKernel,
        })
    }

    /// What a cold-booted guest of this base keeps of each kernel feature, as the node's start
    /// logs it: off, kept, named by the base, or absent on this architecture.
    pub fn kernel_features_kept(&self) -> String {
        self.kernel_features.summary(&self.runtime, &self.boot_args)
    }

    /// The kit of this base booting `tools`.
    pub fn with_tools(self, tools: ToolsDrive) -> GuestKit {
        GuestKit {
            runtime: self.runtime,
            root_runtime: self.root_runtime,
            tools,
            sdk: None,
            kernel: self.kernel,
            boot_args: self.boot_args,
            kernel_features: self.kernel_features,
            default_size: self.default_size,
            disk_atime: self.disk_atime,
            free_page_hinting: self.free_page_hinting,
            network_adapter_profile_version: self.network_adapter_profile_version,
            sentry_revision: None,
            switcher_revision: None,
        }
    }
}

/// The runtime a node file's UEFI runtime (`vmm.cloud_hv.runtime`) names, spelled as a root's:
/// Windows or macOS on x86_64, its firmware by content, its sectors and its shape. One with no
/// launch profile is refused.
pub fn node_runtime(
    settings: &agentrun_node_config::RuntimeSettings,
) -> Result<agentrun_artifact_format::Runtime> {
    use agentrun_artifact_format::{
        Architecture, Boot, Firmware, Os, Platform, Runtime, SectorGeometry, VmShape,
    };
    let os = match settings.platform.os {
        agentrun_node_config::GuestOs::Windows => Os::Windows,
        agentrun_node_config::GuestOs::Macos => Os::Macos,
        other => {
            return Err(invalid(format!(
                "a uefi runtime is Windows or macOS, not {}",
                other.as_str()
            )));
        }
    };
    if settings.architecture() != "x86_64" {
        return Err(invalid("a uefi runtime is of x86_64"));
    }
    let boot = &settings.boot;
    let firmware = boot
        .firmware
        .as_ref()
        .ok_or_else(|| invalid("a uefi runtime names its firmware"))?;
    let sha256 = ObjectDigest::parse(&format!("sha256:{}", firmware.sha256))
        .map_err(|error| invalid(format!("the firmware's sha256: {error}")))?;
    let disk = boot
        .disk
        .ok_or_else(|| invalid("a uefi runtime names its disk sectors"))?;
    let runtime = Runtime {
        platform: Platform {
            os,
            architecture: Architecture::X86_64,
        },
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256,
                size_bytes: firmware.size_bytes,
            },
            disk: SectorGeometry {
                logical_sector_bytes: disk.logical_sector_bytes,
                physical_sector_bytes: disk.physical_sector_bytes,
            },
            vm_shape: boot.vm_shape.map(|shape| VmShape {
                vcpus: shape.vcpus,
                memory_mib: shape.memory_mib,
            }),
        },
    };
    runtime
        .validate()
        .and_then(|()| runtime.check_launch())
        .map_err(|error| invalid(format!("the node's runtime: {error}")))?;
    Ok(runtime)
}

/// Checks the firmware at `path` against the runtime's `firmware`: read only to everyone, of
/// its size, and hashing to its SHA-256. The node checks it once at its start, off every
/// create's path.
pub fn check_firmware(path: &Path, firmware: &agentrun_artifact_format::Firmware) -> Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let meta = fs::metadata(path).map_err(io("read", path))?;
    if !meta.is_file() {
        return Err(invalid(format!(
            "the firmware {} is not a file",
            path.display()
        )));
    }
    if meta.permissions().mode() & 0o222 != 0 {
        return Err(invalid(format!(
            "the firmware {} is writable: it is read only to everyone",
            path.display()
        )));
    }
    if meta.len() != firmware.size_bytes {
        return Err(invalid(format!(
            "the firmware {} is {} bytes, not the runtime's {}",
            path.display(),
            meta.len(),
            firmware.size_bytes
        )));
    }
    let (digest, _) = file_sha256(path)?;
    if digest != *firmware.sha256.as_bytes() {
        return Err(invalid(format!(
            "the firmware {} does not hash to the runtime's sha256",
            path.display()
        )));
    }
    Ok(())
}

/// The sentry arguments a start's `sentry` and `sentry_options` ask for: none for a start
/// without the sentry. Options without the sentry, and a branch barrier without mitigations,
/// are invalid.
pub fn sentry_of(start: Option<&serde_json::Value>) -> Result<Option<SentryArguments>> {
    let Some(start) = start else {
        return Ok(None);
    };
    let sentry = start.get("sentry").and_then(serde_json::Value::as_bool) == Some(true);
    let options = match start.get("sentry_options") {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => Some(
            serde_json::from_value::<agentrun_internal_api::models::TemplateSentryOptions>(
                value.clone(),
            )
            .map_err(|error| invalid(format!("a start's sentry_options: {error}")))?,
        ),
    };
    if !sentry {
        if options.is_some() {
            return Err(invalid("sentry_options are named only with sentry: true"));
        }
        return Ok(None);
    }
    sentry_arguments(&options.unwrap_or_default()).map(Some)
}

/// The sentry arguments of a guest whose start asks for the sentry with `options`. A branch
/// barrier without mitigations is invalid.
pub fn sentry_arguments(
    options: &agentrun_internal_api::models::TemplateSentryOptions,
) -> Result<SentryArguments> {
    let network_namespaces = options.network_namespaces_max;
    if network_namespaces.is_some_and(|n| n > SENTRY_NETWORK_NAMESPACES) {
        return Err(invalid("network_namespaces_max is 0 to 64"));
    }
    let arguments = SentryArguments {
        cpu_mitigations: options.cpu_mitigations.unwrap_or(false),
        indirect_branch_barrier: options.indirect_branch_barrier.unwrap_or(false),
        user_namespace: options.user_namespace.unwrap_or(false),
        landlock_file_rules: options.landlock_file_rules.unwrap_or(true),
        tenant_root: options.tenant_root.unwrap_or(true),
        randomize_kstack_offset: options.randomize_kstack_offset.unwrap_or(false),
        init_on_alloc: options.init_on_alloc.unwrap_or(false),
        closed: ClosedSockets {
            multicast: options.multicast == Some(false),
            urgent_data: options.urgent_data == Some(false),
            congestion_control: options.congestion_control == Some(false),
            socket_timestamps: options.socket_timestamps == Some(false),
        },
        network_namespaces,
    };
    if arguments.indirect_branch_barrier && !arguments.cpu_mitigations {
        return Err(invalid(
            "an indirect branch barrier needs cpu_mitigations: the kernel gives none without them",
        ));
    }
    Ok(arguments)
}

/// The boot line of a sentry guest: the node's base line less every argument the sentry owns,
/// then the sentry's own, in their order.
pub fn sentry_boot_line(base: &str, sentry: &SentryArguments) -> Result<String> {
    let mut words: Vec<&str> = agentrun_guest_wire::boot::base_command_line(base, true)
        .map_err(|error| invalid(format!("the node's base command line: {error}")))?;
    let own = sentry.words();
    words.extend(own.iter().map(String::as_str));
    Ok(words.join(" "))
}

/// The application a template's start declares, as the agent takes it: the start's command
/// (its user, its directory, its supervision), its readiness check and its stop; none for a
/// start with no argv. The start's own environment is delivered as the sandbox's defaults, so
/// the command names none.
pub fn application_of(
    start: &serde_json::Value,
) -> Result<Option<agentrun_guest_wire::operations::StartApplicationRequest>> {
    use serde_json::json;
    let Some(argv) = start
        .get("argv")
        .filter(|argv| argv.as_array().is_some_and(|items| !items.is_empty()))
    else {
        return Ok(None);
    };
    let Some(readiness) = start.get("readiness") else {
        return Err(invalid("a start that runs a command names its readiness"));
    };
    let mut command = json!({ "argv": argv });
    if let Some(cwd) = start.get("cwd").filter(|cwd| !cwd.is_null()) {
        command["cwd"] = cwd.clone();
    }
    match start.get("user").and_then(serde_json::Value::as_str) {
        None | Some("root") => {}
        Some(user) => command["run_as"] = json!({ "kind": "user", "name": user }),
    }
    let mut supervision = serde_json::Map::new();
    if let Some(liveness) = start.get("liveness").filter(|value| !value.is_null()) {
        supervision.insert("liveness".to_owned(), liveness.clone());
    }
    if let Some(restart) = start.get("restart").filter(|value| !value.is_null()) {
        supervision.insert("restart".to_owned(), restart.clone());
    }
    if !supervision.is_empty() {
        command["supervision"] = serde_json::Value::Object(supervision);
    }
    let timeout_secs = readiness
        .get("timeout_secs")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| invalid("a start's readiness names its timeout_secs"))?;
    let mut request = json!({
        "command": command,
        "readiness": {
            "probe": readiness.get("probe").cloned().unwrap_or(serde_json::Value::Null),
            "period_ms": readiness.get("period_ms").cloned().unwrap_or(serde_json::Value::Null),
            "timeout_ms": timeout_secs.saturating_mul(1_000),
        },
    });
    if let Some(stop) = start.get("stop").filter(|value| !value.is_null()) {
        request["stop"] = stop.clone();
    }
    serde_json::from_value(request)
        .map(Some)
        .map_err(|error| invalid(format!("a start's application: {error}")))
}

/// Which hooks a template's start declares, as the node's record of the template holds them:
/// each point the start names a hook at; none without a start.
pub fn declared_hooks(start: Option<&serde_json::Value>) -> Result<TemplateHooks> {
    let Some(start) = start else {
        return Ok(TemplateHooks::default());
    };
    let hooks = hooks_of(start)?.and_then(|hooks| serde_json::to_value(hooks).ok());
    let declared = |point: &str| {
        hooks
            .as_ref()
            .is_some_and(|hooks| hooks.get(point).is_some_and(|hook| !hook.is_null()))
    };
    Ok(TemplateHooks {
        before_checkpoint: declared("before_checkpoint"),
        after_restore: declared("after_restore"),
    })
}

/// The hooks a template's start declares, as the agent takes them: with the start's user,
/// directory and environment; none for a start that declares no hook.
pub fn hooks_of(
    start: &serde_json::Value,
) -> Result<Option<agentrun_guest_wire::operations::SetHooksRequest>> {
    use serde_json::json;
    let Some(hooks) = start
        .get("hooks")
        .and_then(serde_json::Value::as_object)
        .filter(|hooks| hooks.values().any(|hook| !hook.is_null()))
    else {
        return Ok(None);
    };
    let mut request = json!({ "env": start_environment(start) });
    if let Some(cwd) = start.get("cwd").filter(|cwd| !cwd.is_null()) {
        request["cwd"] = cwd.clone();
    }
    match start.get("user").and_then(serde_json::Value::as_str) {
        None | Some("root") => {}
        Some(user) => request["run_as"] = json!({ "kind": "user", "name": user }),
    }
    for (point, hook) in hooks.iter().filter(|(_, hook)| !hook.is_null()) {
        request[point.as_str()] = hook.clone();
    }
    serde_json::from_value(request)
        .map(Some)
        .map_err(|error| invalid(format!("a start's hooks: {error}")))
}

/// The environment a start's `env` gives every sandbox of the template.
pub fn start_environment(start: &serde_json::Value) -> std::collections::BTreeMap<String, String> {
    start
        .get("env")
        .and_then(serde_json::Value::as_object)
        .map(|env| {
            env.iter()
                .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// The node's own tools drive as its attestation names it: the drive and its agent's wire, and
/// the sentry revision it carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfiguredDrive {
    /// The drive.
    pub tools: ToolsDrive,
    /// The sentry revision the drive carries, where it carries a sentry.
    pub sentry_revision: Option<String>,
}

impl ConfiguredDrive {
    /// Refuses this drive as the node's plain one (`vmm.tools_drive`) where it holds the SDK
    /// daemon.
    pub fn check_plain(&self) -> Result<()> {
        match &self.tools.envd {
            None => Ok(()),
            Some(release) => Err(invalid(format!(
                "{} holds the SDK daemon {}: vmm.tools_drive_envd names such a drive, and \
                 vmm.tools_drive one without it",
                self.tools.image.path.as_path().display(),
                release.version
            ))),
        }
    }

    /// Refuses this drive as the node's SDK one (`vmm.tools_drive_envd`) where it holds no
    /// daemon, or one that the node was not tested with.
    pub fn check_sdk(&self) -> Result<()> {
        let path = self.tools.image.path.as_path().display();
        match &self.tools.envd {
            None => Err(invalid(format!(
                "{path} holds no SDK daemon: vmm.tools_drive names such a drive, and \
                 vmm.tools_drive_envd one with it"
            ))),
            Some(release) => crate::envd::check_release(release, &path.to_string()),
        }
    }
}

/// The SHA-256 of a file's bytes, in lowercase hexadecimal, and its length.
fn file_sha256(path: &Path) -> Result<([u8; 32], u64)> {
    use sha2::Digest as _;
    let mut file = fs::File::open(path).map_err(io("open", path))?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut length = 0u64;
    loop {
        let read = file.read(&mut buffer).map_err(io("read", path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        length += read as u64;
    }
    Ok((hasher.finalize().into(), length))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// The attestation file beside `path`: `<path>.manifest`.
fn attestation_of(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".manifest");
    PathBuf::from(name)
}

/// The most bytes an attestation holds.
const MAX_ATTESTATION_BYTES: usize = 64 << 10;

/// Reads the node's own tools drive at `path` for guests of `runtime`: its attestation
/// (`<path>.manifest`) and its bytes, which must hash to the digest the attestation names. A
/// kernel-booted guest's is a Linux tools drive, and a drive that carries a sentry names a
/// revision above 0; a UEFI guest's is its system's agent disk, under the system's label and
/// GUIDs, of an agent wire the node speaks.
pub fn read_tools_drive(path: &Path, runtime: &GuestRuntime) -> Result<ConfiguredDrive> {
    let manifest = attestation_of(path);
    let text = read_bounded(&manifest, MAX_ATTESTATION_BYTES, "a tools attestation")?;
    let text = String::from_utf8(text).map_err(|_| {
        invalid(format!(
            "the attestation {} is not UTF-8",
            manifest.display()
        ))
    })?;
    let attestation = agentrun_guest_wire::ToolsAttestation::parse(&text)
        .map_err(|error| invalid(format!("the attestation {}: {error}", manifest.display())))?;
    if runtime.boot == agentrun_vmm_ir::GuestBoot::Uefi {
        return read_agent_disk(path, runtime, &attestation);
    }
    let agentrun_guest_wire::attestation::ToolsAttestation::Drive(drive) = &attestation else {
        return Err(invalid(format!(
            "{} is not a Linux tools drive: a kernel-booted guest boots no agent disk",
            path.display()
        )));
    };
    let (digest, size_bytes) = file_sha256(path)?;
    attestation
        .check_image_digest(&hex(&digest))
        .map_err(|error| invalid(format!("the tools drive {}: {error}", path.display())))?;
    let sentry_revision = match &drive.sentry {
        None => None,
        Some(sentry) => {
            let revision = sentry.revision.parse::<u64>().ok().filter(|r| *r > 0);
            if revision.is_none() {
                return Err(invalid(format!(
                    "the tools drive {} carries a sentry of revision {:?}: a revision is above 0",
                    path.display(),
                    sentry.revision
                )));
            }
            Some(sentry.revision.clone())
        }
    };
    Ok(ConfiguredDrive {
        tools: ToolsDrive {
            image: ImageFile {
                path: host_path(path)?,
                digest: ObjectDigest::from_bytes(digest),
                size_bytes,
            },
            agent_wire: agentrun_artifact_format::AgentVersion {
                major: drive.agent_wire_version.major,
                minor: drive.agent_wire_version.minor,
            },
            envd: drive
                .envd
                .as_ref()
                .map(|envd| agentrun_vmm_ir::EnvdRelease {
                    version: envd.version.clone(),
                    commit: envd.commit.clone(),
                }),
        },
        sentry_revision,
    })
}

/// [`read_tools_drive`] of a UEFI guest's agent disk, its attestation read.
fn read_agent_disk(
    path: &Path,
    runtime: &GuestRuntime,
    attestation: &agentrun_guest_wire::ToolsAttestation,
) -> Result<ConfiguredDrive> {
    let agentrun_guest_wire::ToolsAttestation::AgentDisk(disk) = attestation else {
        return Err(invalid(format!(
            "{} is a Linux tools drive: a {} guest boots its system's agent disk",
            path.display(),
            runtime.os.as_str()
        )));
    };
    disk.check_system(runtime.os.as_str()).map_err(|error| {
        invalid(format!(
            "{} is not the {} agent disk: {error}",
            path.display(),
            runtime.os.as_str()
        ))
    })?;
    let (digest, size_bytes) = file_sha256(path)?;
    attestation
        .check_image_digest(&hex(&digest))
        .map_err(|error| invalid(format!("the agent disk {}: {error}", path.display())))?;
    Ok(ConfiguredDrive {
        tools: ToolsDrive {
            image: ImageFile {
                path: host_path(path)?,
                digest: ObjectDigest::from_bytes(digest),
                size_bytes,
            },
            agent_wire: agentrun_artifact_format::AgentVersion {
                major: disk.agent_wire_version.major,
                minor: disk.agent_wire_version.minor,
            },
            envd: None,
        },
        sentry_revision: None,
    })
}

/// The switcher revision a kernel's attestation (`<kernel>.manifest`) names: none for a kernel
/// with no attestation or one that names `none`. An attestation whose `kernel_sha256` is not
/// the kernel's, or whose revision is not a whole number above 0, fails.
pub fn kernel_switcher(kernel: &Path) -> Result<Option<String>> {
    let manifest = attestation_of(kernel);
    if !manifest.exists() {
        return Ok(None);
    }
    let text = read_bounded(&manifest, MAX_ATTESTATION_BYTES, "a kernel attestation")?;
    let text = String::from_utf8(text).map_err(|_| {
        invalid(format!(
            "the attestation {} is not UTF-8",
            manifest.display()
        ))
    })?;
    let mut fields = std::collections::BTreeMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| invalid(format!("{}: {line:?} is not key=value", manifest.display())))?;
        fields.insert(key.trim().to_owned(), value.trim().to_owned());
    }
    if fields.get("schema_version").map(String::as_str) != Some("1") {
        return Err(invalid(format!(
            "{}: schema_version is not 1",
            manifest.display()
        )));
    }
    let named = fields
        .get("kernel_sha256")
        .ok_or_else(|| invalid(format!("{}: no kernel_sha256", manifest.display())))?;
    let (digest, _) = file_sha256(kernel)?;
    if *named != hex(&digest) {
        return Err(invalid(format!(
            "the kernel {} does not hash to its attestation's kernel_sha256",
            kernel.display()
        )));
    }
    match fields.get("switcher_revision").map(String::as_str) {
        None | Some("none") => Ok(None),
        Some(text) if text.parse::<u64>().is_ok_and(|revision| revision > 0) => {
            Ok(Some(text.to_owned()))
        }
        Some(text) => Err(invalid(format!(
            "{}: a switcher revision {text:?} is a whole number above 0 or none",
            manifest.display()
        ))),
    }
}

/// A registration of a node-configured template.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateRegistration {
    /// The template's name.
    pub name: String,
    /// The backend it runs on, as the node's capabilities spell it.
    pub backend: String,
    /// The absolute path of its root's manifest.
    pub manifest: PathBuf,
    /// Its mount slots.
    pub mounts: Vec<serde_json::Value>,
    /// The scratch disks its sandboxes are expected to mount, each `{size_bytes, fs}`: the node
    /// builds their bases with the registration.
    pub scratch_disks: Vec<serde_json::Value>,
    /// Its start, in the public start's shape.
    pub start: Option<serde_json::Value>,
}

/// What names a template's content: its backend and its root's manifest digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemplateIdentity {
    /// The backend.
    pub backend: String,
    /// The root's manifest digest.
    pub root: ContentDigest,
}

/// What a registration answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegisterOutcome {
    /// The name now holds the template.
    Registered(TemplateIdentity),
    /// The name held the same content already.
    Held(TemplateIdentity),
    /// The name holds other content.
    Conflict {
        /// What the name holds.
        held: TemplateIdentity,
    },
}

/// The row a registration saves.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct RegisteredRow {
    identity: TemplateIdentity,
    manifest: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<serde_json::Value>,
    /// The live mounts each create of the template binds.
    #[serde(default, skip_serializing_if = "is_unslotted")]
    slots: agentrun_domain::MountSlots,
}

fn is_unslotted(slots: &agentrun_domain::MountSlots) -> bool {
    slots.as_slice().is_empty()
}

/// One image of the root, decoded into the decoded store.
#[derive(Clone, Debug)]
struct Decoded {
    path: PathBuf,
    digest: ObjectDigest,
    size: u64,
}

/// The root a manifest names: its writable disk, and the images under it.
#[derive(Clone, Debug)]
struct ConfiguredRoot {
    upper: (Manifest, DiskChainDocument),
    kind: ConfiguredKind,
}

#[derive(Clone, Debug)]
enum ConfiguredKind {
    /// An overlay upper: its lowers in attach order and its direct subtrees.
    Overlay {
        lowers: Vec<(Manifest, DiskChainDocument)>,
        direct: Vec<String>,
        runtime: Option<agentrun_artifact_format::Runtime>,
    },
    /// A firmware guest's whole disk.
    WholeDisk {
        runtime: agentrun_artifact_format::Runtime,
    },
}

impl ConfiguredRoot {
    fn lowers(&self) -> &[(Manifest, DiskChainDocument)] {
        match &self.kind {
            ConfiguredKind::Overlay { lowers, .. } => lowers,
            ConfiguredKind::WholeDisk { .. } => &[],
        }
    }

    /// How the root lies on its VM's disk on the node of `kit`: refused where it is another
    /// runtime's.
    fn shape(&self, kit: &GuestKit) -> Result<RootShape> {
        let (direct, runtime) = match &self.kind {
            ConfiguredKind::WholeDisk { runtime } => {
                let (_, sectors) =
                    super::registered::whole_disk_vm(runtime, kit.root_runtime.as_ref())?;
                return Ok(RootShape::WholeDisk { sectors });
            }
            ConfiguredKind::Overlay {
                direct, runtime, ..
            } => (direct, runtime),
        };
        // A node whose guests boot UEFI boots whole disks alone.
        if kit.runtime.boot == agentrun_vmm_ir::GuestBoot::Uefi {
            return Err(infeasible(
                "an overlay root boots a Linux kernel: this node's guests boot UEFI",
            ));
        }
        // A root that names no runtime is a Linux guest's, of the node's architecture.
        let wanted = match runtime {
            None => GuestRuntime::linux(kit.runtime.architecture),
            Some(runtime) => GuestRuntime {
                os: runtime.platform.os.into(),
                architecture: runtime.platform.architecture.into(),
                boot: match runtime.boot {
                    agentrun_artifact_format::Boot::LinuxKernel => {
                        agentrun_vmm_ir::GuestBoot::LinuxKernel
                    }
                    agentrun_artifact_format::Boot::Uefi { .. } => agentrun_vmm_ir::GuestBoot::Uefi,
                },
            },
        };
        if wanted != kit.runtime {
            return Err(infeasible("the root's guest runtime is not the node's"));
        }
        Ok(RootShape::Overlay {
            direct: direct.clone(),
        })
    }
}

/// How a template's root lies on its VM's disk.
#[derive(Clone, Debug)]
enum RootShape {
    /// The upper of an overlay over read-only images, with its direct subtrees.
    Overlay { direct: Vec<String> },
    /// The guest's own disk, in its sectors.
    WholeDisk { sectors: BlockSize },
}

fn invalid(what: impl Into<String>) -> EngineError {
    EngineError::invalid(what)
}

fn infeasible(what: &str) -> EngineError {
    EngineError::refused(agentrun_launch::Refusal::new(
        agentrun_launch::RefusalCode::NodeInfeasible,
        what,
    ))
}

fn unsupported(what: impl Into<String>) -> EngineError {
    EngineError::Unsupported {
        what: what.into(),
        location: snafu::location!(),
    }
}

fn io<'a>(what: &'static str, path: &'a Path) -> impl FnOnce(std::io::Error) -> EngineError + 'a {
    move |error| EngineError::Io {
        what,
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    }
}

/// Checks a template name: 1 to 128 bytes of `[A-Za-z0-9_.-]`.
pub fn check_template_name(name: &str) -> Result<()> {
    let fits = !name.is_empty()
        && name.len() <= NAME_MAX_BYTES
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'));
    if fits {
        Ok(())
    } else {
        Err(invalid(
            "a template name is 1 to 128 bytes of [A-Za-z0-9_.-]",
        ))
    }
}

/// Checks a start that names a command as every other template's start is checked: `env` may be
/// left out here. One without a command is a guest whose application the platform does not start.
fn check_start(start: Option<&serde_json::Value>) -> Result<()> {
    let Some(start) = start.filter(|start| start.get("argv").is_some()) else {
        return Ok(());
    };
    let mut whole = start.clone();
    if let Some(fields) = whole.as_object_mut() {
        fields
            .entry("env")
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    }
    let whole =
        serde_json::from_value(whole).map_err(|e| invalid(format!("a template's start: {e}")))?;
    agentrun_domain::check_template_start(&whole).map_err(|e| invalid(e.to_string()))
}

/// Reads at most `bound` bytes of `path`; a longer file is refused.
fn read_bounded(path: &Path, bound: usize, what: &str) -> Result<Vec<u8>> {
    let file = fs::File::open(path).map_err(io("open a template's file", path))?;
    let mut bytes = Vec::new();
    file.take(u64::try_from(bound).unwrap_or(u64::MAX).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(io("read a template's file", path))?;
    if bytes.len() > bound {
        return Err(invalid(format!("{what} is above {bound} bytes")));
    }
    Ok(bytes)
}

/// The manifest at `path`, which its directory names by its digest where `expected` says so.
fn read_manifest(path: &Path, expected: Option<ContentDigest>) -> Result<Manifest> {
    let bytes = read_bounded(path, MAX_MANIFEST_BYTES, "a manifest")?;
    let frozen = Manifest::decode(&bytes)
        .map_err(|error| invalid(format!("the manifest {}: {error}", path.display())))?;
    if expected.is_some_and(|digest| digest != frozen.digest()) {
        return Err(invalid(format!(
            "the manifest {} is not the content its name digests",
            path.display()
        )));
    }
    let manifest = frozen.document().clone();
    if manifest.kind != ArtifactKind::Rootfs {
        return Err(invalid(format!(
            "the manifest {} names no root image",
            path.display()
        )));
    }
    Ok(manifest)
}

/// The disk chain document a manifest's `chain` blob names, from `dir`.
fn read_chain(dir: &Path, manifest: &Manifest) -> Result<DiskChainDocument> {
    let blob = manifest
        .blobs
        .iter()
        .find(|blob| blob.name == "chain")
        .ok_or_else(|| invalid("a root image's manifest names no chain"))?;
    let path = dir.join(blob.digest.to_string());
    let bytes = read_bounded(&path, MAX_CHAIN_DOCUMENT_BYTES, "a disk chain document")?;
    if ObjectDigest::of_bytes(&bytes) != blob.digest {
        return Err(invalid(format!(
            "the chain {} is not the content its manifest names",
            path.display()
        )));
    }
    let document = DiskChainDocument::decode(&bytes)
        .map_err(|error| invalid(format!("the chain {}: {error}", path.display())))?;
    Ok(document.into_parts().0)
}

/// The root the manifest at `path` names: a whole disk, or an overlay upper, its layers and, over
/// two or more, its image of metadata, each read from the file its digest names in the same
/// directory; and the manifest's bytes.
fn read_root(path: &Path) -> Result<(ContentDigest, ConfiguredRoot, Vec<u8>)> {
    let dir = path
        .parent()
        .ok_or_else(|| invalid("a manifest path names its directory"))?;
    let bytes = read_bounded(path, MAX_MANIFEST_BYTES, "a manifest")?;
    let root_digest = Manifest::decode(&bytes)
        .map_err(|error| invalid(format!("the manifest {}: {error}", path.display())))?
        .digest();
    let upper = read_manifest(path, None)?;
    let upper_chain = read_chain(dir, &upper)?;
    let (layers, metadata, direct, runtime) = match &upper_chain.root {
        RootRole::OverlayUpper {
            layers,
            metadata,
            direct,
            runtime,
        } => (layers.clone(), *metadata, direct.clone(), *runtime),
        RootRole::WholeDisk { runtime } => {
            let kind = ConfiguredKind::WholeDisk { runtime: *runtime };
            let upper = (upper, upper_chain);
            return Ok((root_digest, ConfiguredRoot { upper, kind }, bytes));
        }
        other => {
            return Err(invalid(format!(
                "a template root is an overlay upper or a whole disk, not `{}`",
                other.kind()
            )));
        }
    };
    let mut lowers = Vec::with_capacity(layers.len() + 1);
    if let Some(metadata) = metadata {
        let manifest = read_manifest(&dir.join(metadata.to_string()), Some(metadata))?;
        let chain = read_chain(dir, &manifest)?;
        if chain.root
            != (RootRole::OverlayMetadata {
                layers: layers.clone(),
            })
        {
            return Err(invalid(
                "the image of metadata is not over the upper's layers",
            ));
        }
        lowers.push((manifest, chain));
    }
    for layer in &layers {
        let manifest = read_manifest(&dir.join(layer.to_string()), Some(*layer))?;
        let chain = read_chain(dir, &manifest)?;
        if chain.root != RootRole::OverlayLower {
            return Err(invalid("a layer the upper names is not an overlay lower"));
        }
        lowers.push((manifest, chain));
    }
    Ok((
        root_digest,
        ConfiguredRoot {
            upper: (upper, upper_chain),
            kind: ConfiguredKind::Overlay {
                lowers,
                direct,
                runtime,
            },
        },
        bytes,
    ))
}

/// The decoded store's name of the image of `document`.
fn decoded_name(document: &DiskChainDocument) -> String {
    chain_documents::decoded_name(document.assembly_digest().as_bytes())
}

/// The data directory among `shards` whose decoded store holds the image of `document`.
fn held_image<'a>(shards: &'a [PathBuf], document: &DiskChainDocument) -> Option<&'a Path> {
    crate::entry::home::held_in(shards, &decoded_name(document), document.virtual_size)
}

/// The image of `document`: read in place where a shard of `shards` holds it, else decoded (its
/// objects in `dir`) into the decoded store of its `home`.
fn decode_homed(
    shards: &[PathBuf],
    home: &Path,
    dir: &Path,
    document: &DiskChainDocument,
) -> Result<Decoded> {
    let data_dir = held_image(shards, document).unwrap_or(home);
    decode_image(data_dir, dir, document)
}

/// Decodes `document` (its objects in `dir`) into the decoded store of `data_dir`, once.
fn decode_image(data_dir: &Path, dir: &Path, document: &DiskChainDocument) -> Result<Decoded> {
    let store = data_dir.join("decoded");
    fs::create_dir_all(&store).map_err(io("create the decoded store", &store))?;
    let path = store.join(decoded_name(document));
    super::decoded::hold(&path, document.virtual_size, None, || {
        let layers: Vec<PathBuf> = document
            .lowers
            .iter()
            .map(|layer| dir.join(layer.name.to_string()))
            .collect();
        super::decoded::decode_chain(document, &layers, &path)
    })?;
    Ok(Decoded {
        path,
        digest: document.subject,
        size: document.virtual_size,
    })
}

/// The root's file and every read-only image a template's VM names.
pub(crate) fn images_of(spec: &VmSpec) -> impl Iterator<Item = &HostPath> {
    let root = match &spec.root {
        Root::Block { backing, .. } => backing.attach_path(),
        Root::Pmem { image } => &image.path,
    };
    std::iter::once(root).chain(
        spec.overlay
            .iter()
            .flat_map(|o| o.images.iter().map(|i| &i.path)),
    )
}

/// Whether every read-only image and the root's file a template's VM names is on disk.
fn images_present(spec: &VmSpec) -> bool {
    images_of(spec).all(|path| fs::metadata(path.as_path()).is_ok())
}

fn host_path(path: &Path) -> Result<HostPath> {
    HostPath::from_path(path).map_err(|error| invalid(error.to_string()))
}

/// The template's VM: the kit's runtime, tools drive and default size, its writable disk over
/// `upper`, as `shape` says, and its lowers over `transport`.
fn template_spec(
    kit: &GuestKit,
    upper: &Decoded,
    lowers: &[Decoded],
    shape: RootShape,
    size: Size,
    sentry: bool,
    transport: OverlayTransport,
) -> Result<VmSpec> {
    let boot = BootShape::at_create(size, None, None).map_err(|e| invalid(e.to_string()))?;
    let images = lowers
        .iter()
        .map(|image| {
            Ok(ImageFile {
                path: host_path(&image.path)?,
                digest: image.digest,
                size_bytes: image.size,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let (layout, block_size, overlay) = match shape {
        RootShape::Overlay { direct } => (
            RootLayout::OverlayUpper,
            BlockSize::B4096,
            Some(OverlayStack {
                images,
                direct,
                transport,
                served: std::collections::BTreeMap::new(),
            }),
        ),
        RootShape::WholeDisk { sectors } => (RootLayout::WholeDisk, sectors, None),
    };
    Ok(VmSpec {
        runtime: kit.runtime,
        boot,
        size,
        cpu_template: ObjectDigest::from_bytes([0; 32]),
        limits: SandboxLimits::UNLIMITED,
        priority: SandboxClass::LatencySensitive,
        root: Root::Block {
            layout,
            backing: RootBacking::LocalChain {
                writer: host_path(&upper.path)?,
                size_bytes: upper.size,
            },
            block_size,
        },
        tools: kit.tools.clone(),
        overlay,
        data_disks: Vec::new(),
        filesystems: Vec::new(),
        nics: Vec::new(),
        metadata_service: false,
        free_page_hinting: kit.free_page_hinting,
        disk_atime: kit.disk_atime,
        dev_shm_mib: None,
        sentry,
        // A template's VM keeps no versions of its root; a create of a sandbox says so.
        root_keeps_versions: false,
    })
}

/// The backend a node file's template names, as the node's capabilities spell it.
fn configured_backend(backend: agentrun_node_config::Backend) -> &'static str {
    match backend {
        agentrun_node_config::Backend::Firecracker => "firecracker",
        agentrun_node_config::Backend::CloudHv => "cloud-hypervisor",
        agentrun_node_config::Backend::Simulated => "simulated",
        agentrun_node_config::Backend::Auto => "auto",
    }
}

/// The registrations the node file's `[template.artifacts]` names, by name: each with its
/// remote root's manifest, its mount slots and its start.
pub fn configured_registrations(
    settings: &agentrun_node_config::TemplateSettings,
) -> Vec<std::result::Result<TemplateRegistration, String>> {
    settings
        .artifacts
        .iter()
        .map(|(name, template)| {
            let Some(root) = &template.remote_rootfs else {
                return Err(format!("template {name} names no remote root"));
            };
            let mounts = template
                .mounts
                .iter()
                .map(serde_json::to_value)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|error| format!("template {name}'s mounts: {error}"))?;
            let scratch_disks = template
                .scratch_disks
                .iter()
                .map(serde_json::to_value)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|error| format!("template {name}'s scratch disks: {error}"))?;
            let start = template
                .start
                .as_ref()
                .map(serde_json::to_value)
                .transpose()
                .map_err(|error| format!("template {name}'s start: {error}"))?;
            Ok(TemplateRegistration {
                name: name.clone(),
                backend: configured_backend(template.backend).to_owned(),
                manifest: root.manifest_path.clone(),
                mounts,
                scratch_disks,
                start,
            })
        })
        .collect()
}

impl<D: Driver + 'static> Engine<D> {
    /// Takes note of the templates the node file names, before the node serves: until
    /// [`Engine::register_configured`] has ended with one, who asks for it is told to retry.
    pub fn expect_configured(&self, settings: &agentrun_node_config::TemplateSettings) {
        self.core
            .registering
            .lock()
            .extend(settings.artifacts.keys().cloned());
    }

    /// Registers every template the node file's `[template.artifacts]` names, once its inventory
    /// ended: a template that does not register (its root gone, its name held by other content)
    /// is skipped with a warning, and the node serves on. Answers how many the node holds.
    pub fn register_configured(&self, settings: &agentrun_node_config::TemplateSettings) -> usize {
        let mut held = 0;
        for (name, registration) in settings
            .artifacts
            .keys()
            .zip(configured_registrations(settings))
        {
            held += usize::from(self.register_one_configured(registration));
            self.core.registering.lock().remove(name);
        }
        held
    }

    /// Whether the node holds the template of `registration` now.
    fn register_one_configured(
        &self,
        registration: std::result::Result<TemplateRegistration, String>,
    ) -> bool {
        let registration = match registration {
            Ok(registration) => registration,
            Err(reason) => {
                tracing::warn!(%reason, "a configured template is skipped");
                return false;
            }
        };
        match self.register_template(&registration) {
            Ok(RegisterOutcome::Registered(_) | RegisterOutcome::Held(_)) => return true,
            Ok(RegisterOutcome::Conflict { held }) => tracing::warn!(
                template = %registration.name,
                held = %held.root,
                "a configured template's name holds other content: it is skipped"
            ),
            Err(error) => tracing::warn!(
                template = %registration.name,
                %error,
                "a configured template does not register: it is skipped"
            ),
        }
        false
    }

    /// The mount slots a node-configured template's registration kept: none for another
    /// template.
    pub(crate) fn template_slots(&self, name: &str) -> agentrun_domain::MountSlots {
        self.core
            .store
            .node()
            .read(|view| view.template(name))
            .ok()
            .flatten()
            .and_then(|row| row.body.decode::<RegisteredRow>("templates").ok())
            .map(|saved| saved.slots)
            .unwrap_or_default()
    }

    /// The start a node-configured template's registration kept, where it kept one.
    pub(crate) fn template_start(&self, name: &str) -> Option<serde_json::Value> {
        let row = self
            .core
            .store
            .node()
            .read(|view| view.template(name))
            .ok()
            .flatten()?;
        let saved: RegisteredRow = row.body.decode("templates").ok()?;
        saved.start
    }

    /// Registers a node-configured template: checked, its images decoded, its row saved, then
    /// held. The same content under its name answers what it holds; other content a conflict. The
    /// bases of the scratch disks that the registration declares stand once it answers.
    pub fn register_template(
        &self,
        registration: &TemplateRegistration,
    ) -> Result<RegisterOutcome> {
        let scratch = super::slots::check_scratch_disks(&registration.scratch_disks)?;
        let outcome = self.hold_registration(registration)?;
        if !matches!(outcome, RegisterOutcome::Conflict { .. }) {
            self.prepare_scratch_bases(&scratch);
        }
        Ok(outcome)
    }

    fn hold_registration(&self, registration: &TemplateRegistration) -> Result<RegisterOutcome> {
        let core = &self.core;
        core.check_alive()?;
        check_template_name(&registration.name)?;
        let backend = core.driver.capabilities().backend.as_str();
        if registration.backend != backend {
            return Err(invalid(format!(
                "backend {} is not the node's linked backend {backend}",
                registration.backend
            )));
        }
        check_start(registration.start.as_ref())?;
        let sentry = sentry_of(registration.start.as_ref())?;
        let slots = super::slots::check_slots(&registration.mounts)?;
        if !registration.manifest.is_absolute() {
            return Err(invalid("a template's manifest path is absolute"));
        }
        let kit = core
            .settings
            .guest
            .as_ref()
            .ok_or_else(|| unsupported("a template registration: the node has no guest kit"))?;
        let envd = crate::envd::asked(registration.start.as_ref());
        let kit = &*kit.for_start(envd).ok_or_else(|| {
            infeasible(
                "a start with the SDK daemon: the node has no drive for it (vmm.tools_drive_envd)",
            )
        })?;
        // A sentry start needs a backend that runs the switcher and the kit's tools pairing.
        let boot_args = match &sentry {
            None => kit.boot_args.clone(),
            Some(arguments) => {
                if !matches!(backend, "firecracker" | "cloud-hypervisor") {
                    return Err(infeasible("a sentry guest: this backend offers none"));
                }
                kit.serves_sentry().map_err(|why| infeasible(&why))?;
                sentry_boot_line(&kit.boot_args, arguments)?
            }
        };
        let (root_digest, root, manifest_bytes) = read_root(&registration.manifest)?;
        let identity = TemplateIdentity {
            backend: backend.to_owned(),
            root: root_digest,
        };
        let held = core
            .store
            .node()
            .read(|view| view.template(&registration.name))
            .context(StoreSnafu)?;
        if let Some(row) = &held {
            let saved: RegisteredRow = row.body.decode("templates").context(StoreSnafu)?;
            if saved.identity != identity {
                return Ok(RegisterOutcome::Conflict {
                    held: saved.identity,
                });
            }
            // A held template whose images are gone (a decoded store emptied) is decoded again,
            // and so is one whose tools drive is no longer the node's for its start.
            let whole = core
                .assembly
                .resolve_template(&registration.name)
                .is_ok_and(|template| {
                    template.spec.tools == kit.tools && images_present(&template.spec)
                })
                && (!core.serves_held(registration)
                    || (core.assembly.template_chains(&registration.name)).is_some());
            if whole {
                return Ok(RegisterOutcome::Held(identity));
            }
        }
        let shape = root.shape(kit)?;
        let dir = registration
            .manifest
            .parent()
            .ok_or_else(|| invalid("a manifest path names its directory"))?;
        // The template's upper and lowers are decoded in its home; an image a shard holds
        // already is read in place.
        let shards = core.settings.shard_dirs();
        let home = core.image_home(&root.upper.1);
        let decoded = decode_homed(&shards, &home, dir, &root.upper.1).and_then(|upper| {
            if upper.size == 0 {
                return Err(invalid("a template's writable disk is above 0 bytes"));
            }
            let lowers = root
                .lowers()
                .iter()
                .map(|(_, document)| decode_homed(&shards, &home, dir, document))
                .collect::<Result<Vec<_>>>()?;
            Ok((upper, lowers))
        });
        core.homes.decoded(&decoded_name(&root.upper.1));
        let (upper, lowers) = decoded?;
        let device_only = Size::new(1, 1).map_err(|e| invalid(e.to_string()))?;
        let probe = template_spec(
            kit,
            &upper,
            &lowers,
            shape.clone(),
            device_only,
            sentry.is_some(),
            crate::entry::registered::image_transport(&core.settings),
        )?;
        let probe = VmDescription::new(probe).map_err(|error| invalid(error.to_string()))?;
        check_description(&probe, core.driver.capabilities(), &HostProofs::ALL)
            .map_err(|error| unsupported(error.to_string()))?;
        let spec = template_spec(
            kit,
            &upper,
            &lowers,
            shape,
            kit.default_size,
            sentry.is_some(),
            crate::entry::registered::image_transport(&core.settings),
        )?;
        VmDescription::new(spec.clone()).map_err(|error| invalid(error.to_string()))?;
        let identity_value =
            serde_json::to_value(&identity).map_err(|error| EngineError::Record {
                what: "a template's identity",
                error,
                location: snafu::location!(),
            })?;
        let template = ResolvedTemplate {
            reference: registration.name.clone(),
            identity: Some(identity_value),
            spec,
            disk_mib: upper.size.div_ceil(1 << 20),
            kernel: kit.kernel.clone(),
            boot_args,
            hooks: declared_hooks(registration.start.as_ref())?,
            agent_wire: kit.tools.agent_wire.major,
            network_adapter_profile_version: kit.network_adapter_profile_version,
        };
        let row = TemplateRow {
            name: registration.name.clone(),
            registered_at_ms: core.now_ms(),
            body: BodyCodec::json(
                "templates",
                &RegisteredRow {
                    identity: identity.clone(),
                    manifest: registration.manifest.clone(),
                    start: registration.start.clone(),
                    slots,
                },
            )
            .context(StoreSnafu)?,
        };
        // The name's row is read again in the writing transaction: a registration of other
        // content that saved first wins, and this one answers the conflict.
        let raced = core
            .store
            .node()
            .write(WriterUse::TemplatePulls, |txn| {
                if let Some(saved) = txn.template(&registration.name)? {
                    let saved: RegisteredRow = saved.body.decode("templates")?;
                    if saved.identity != identity {
                        return Ok(Some(saved.identity));
                    }
                }
                txn.put_template(&row)?;
                Ok(None)
            })
            .context(StoreSnafu)?;
        if let Some(held) = raced {
            return Ok(RegisterOutcome::Conflict { held });
        }
        let chains = (core.serves_held(registration))
            .then(|| told_here(&core.settings.data_dir, &root_digest, &root))
            .transpose()?;
        core.assembly
            .install_pulled(&template, Some(&upper.path), chains)
            .map_err(|error| Core::<D>::subsystem("start assembly", "hold a template", error))?;
        // A peer reads the template's objects by its root manifest, whose blobs the remote
        // process binds from these bytes.
        core.held.learn(
            ObjectDigest::from_bytes(*root_digest.as_bytes()),
            std::iter::empty(),
            Some(&manifest_bytes),
        );
        Ok(match held {
            Some(_) => RegisterOutcome::Held(identity),
            None => RegisterOutcome::Registered(identity),
        })
    }
}

impl<D: Driver + 'static> Core<D> {
    /// Whether boots of the template of `registration` stand on the devices that serve it: the node
    /// serves what it holds, and the remote process reads the template's objects where they lie.
    /// Not on a node with a durable origin. A disk that stands on such a device goes there with its
    /// template's layers by name alone, and the origin has none of these.
    fn serves_held(&self, registration: &TemplateRegistration) -> bool {
        self.settings.serve_held_images
            && self.settings.durable_origin.is_none()
            && (registration.manifest.parent())
                .is_some_and(|dir| self.settings.template_dirs.iter().any(|held| held == dir))
    }
}

/// The chains of `root`, whose manifest is `digest`, told to the node of `data_dir`: their objects
/// lie beside the manifest.
fn told_here(
    data_dir: &Path,
    digest: &ContentDigest,
    root: &ConfiguredRoot,
) -> Result<TemplateHead> {
    let copies = std::collections::BTreeMap::new();
    let held = chain_documents::HeldAt {
        origin: "",
        copies: &copies,
    };
    let images = std::iter::once(&root.upper)
        .chain(root.lowers())
        .map(|(_, document)| {
            let document = (document.clone().freeze())
                .map_err(|error| invalid(format!("a template's chain: {error}")))?;
            let assembly = chain_documents::tell(data_dir, document.bytes(), held)?;
            Ok(chain_documents::assembly_text(&assembly))
        })
        .collect::<Result<_>>()?;
    Ok(TemplateHead {
        source: digest.to_string(),
        disk: HeadDisk::Chain,
        images,
        copies,
        here: true,
    })
}

#[cfg(test)]
#[path = "register.test.rs"]
pub(crate) mod tests;
