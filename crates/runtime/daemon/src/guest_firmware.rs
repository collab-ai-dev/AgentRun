//! What a node whose guests boot UEFI firmware needs, one line each in the doctor's report: the
//! start refuses the host for the same reasons, one at a time and only once it is under way.

use std::path::Path;

use agentrun_artifact_format::Boot;
use agentrun_capability::{GuestLine, GuestState, HostCapability, Prober};
use agentrun_node_config::NodeConfiguration;
use agentrun_vmm_cloud_hypervisor::features::{BinaryVersion, DESKTOP_FEATURES};

use crate::backend::DISPLAY_DIR;

/// The lines of `configuration`; none where its guests boot the node's kernel.
pub fn lines(configuration: &NodeConfiguration, prober: &dyn Prober) -> Vec<GuestLine> {
    lines_on(configuration, prober, &in_memory)
}

/// [`lines`], with `in_memory` saying whether a path lies on a memory filesystem, where that can
/// be told.
fn lines_on(
    configuration: &NodeConfiguration,
    prober: &dyn Prober,
    in_memory: &dyn Fn(&Path) -> Option<bool>,
) -> Vec<GuestLine> {
    let settings = &configuration.vmm.cloud_hv;
    if !settings.runtime.is_uefi() {
        return Vec::new();
    }
    let line = |what, (state, found)| GuestLine { what, state, found };
    let runtime = match agentrun_node::node_runtime(&settings.runtime) {
        Ok(runtime) => runtime,
        Err(error) => {
            return vec![line("runtime", (GuestState::Refused, error.to_string()))];
        }
    };
    let profile = runtime.profile();
    let mut lines = vec![
        line(
            "runtime",
            match runtime.check_launch() {
                Ok(profile) => (GuestState::Passed, profile.name.to_owned()),
                Err(error) => (GuestState::Refused, error.to_string()),
            },
        ),
        line("firmware", firmware(settings.firmware.as_deref(), &runtime)),
        line("agent disk", agent_disk(configuration)),
        line(
            "guest kernel",
            (
                GuestState::NotApplicable,
                "these guests boot firmware: no kernel is read, and no proof boots one".to_owned(),
            ),
        ),
    ];
    if profile.tsc_scaling {
        let probe = prober.probe(HostCapability::KvmTscControl);
        lines.push(line("TSC scaling", judged(probe.present, probe.found)));
    }
    if profile.fixed_shape {
        let machine = &configuration.machine;
        let (vcpus, memory_mib) = (machine.default_vcpus, machine.default_mem_mib);
        let admitted = runtime.admits_shape(vcpus, memory_mib);
        lines.push(line(
            "machine default",
            match admitted {
                Ok(()) => (
                    GuestState::Passed,
                    format!("{vcpus} vCPUs and {memory_mib} MiB, the runtime's one shape"),
                ),
                Err(why) => (GuestState::Refused, why),
            },
        ));
    }
    if profile.desktop {
        lines.push(line(
            "desktop devices",
            desktop_devices(settings.binary.as_deref()),
        ));
        let dir = configuration.node.run_dir.join(DISPLAY_DIR);
        lines.push(line("display directory", display_dir(&dir, in_memory)));
    }
    lines
}

fn judged(passed: bool, found: String) -> (GuestState, String) {
    let state = if passed {
        GuestState::Passed
    } else {
        GuestState::Refused
    };
    (state, found)
}

/// The firmware file against the runtime: its mode, its size and its digest.
fn firmware(
    path: Option<&Path>,
    runtime: &agentrun_artifact_format::Runtime,
) -> (GuestState, String) {
    let (Some(path), Boot::Uefi { firmware, .. }) = (path, &runtime.boot) else {
        return judged(false, "vmm.cloud_hv.firmware names none".to_owned());
    };
    match agentrun_node::check_firmware(path, firmware) {
        Ok(()) => judged(
            true,
            format!(
                "{}: read only, {} bytes, of the runtime's sha256",
                path.display(),
                firmware.size_bytes
            ),
        ),
        Err(error) => judged(false, error.to_string()),
    }
}

/// The node's own agent disk against its attestation; a node that names none boots those its
/// templates' versions pin.
fn agent_disk(configuration: &NodeConfiguration) -> (GuestState, String) {
    if configuration.vmm.tools_drive.is_none() {
        return (
            GuestState::NotApplicable,
            "vmm.tools_drive names none: each registered version pins its own".to_owned(),
        );
    }
    match crate::control::guest_kit(configuration, crate::backend::BackendKind::CloudHypervisor) {
        Ok(Some(kit)) => judged(
            true,
            format!(
                "{}: an agent of wire {}",
                kit.tools.image.path, kit.tools.agent_wire
            ),
        ),
        Ok(None) => judged(false, "vmm.tools_drive names none".to_owned()),
        Err(error) => judged(false, with_causes(&error)),
    }
}

/// The text of `error` and of each cause under it: the outermost says only what was tried.
pub(crate) fn with_causes(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(under) = cause {
        text.push_str(": ");
        text.push_str(&under.to_string());
        cause = under.source();
    }
    text
}

/// Whether the VMM binary has every device of a desktop guest.
fn desktop_devices(binary: Option<&Path>) -> (GuestState, String) {
    let Some(binary) = binary else {
        return judged(false, "vmm.cloud_hv.binary names none".to_owned());
    };
    let missing = match BinaryVersion::read(binary) {
        Ok(version) => version.missing(DESKTOP_FEATURES).join(", "),
        Err(error) => return judged(false, error.to_string()),
    };
    if missing.is_empty() {
        judged(true, DESKTOP_FEATURES.join(", "))
    } else {
        judged(
            false,
            format!("{} lacks the features {missing}", binary.display()),
        )
    }
}

/// Whether the guests' screens lie in memory. On a disk they work, and every change of a screen
/// is written to it.
fn display_dir(dir: &Path, in_memory: &dyn Fn(&Path) -> Option<bool>) -> (GuestState, String) {
    // The start makes the directory: until then its filesystem is the one it will be made on.
    let there = dir.ancestors().find(|dir| dir.exists()).unwrap_or(dir);
    match in_memory(there) {
        Some(true) => judged(true, format!("{}: in memory", dir.display())),
        Some(false) => (
            GuestState::Warned,
            format!(
                "{} is on a disk, which every change of a guest's screen is written to: \
                 node.run_dir belongs on a memory filesystem",
                dir.display()
            ),
        ),
        None => (
            GuestState::Warned,
            format!("{}: its filesystem is not known", dir.display()),
        ),
    }
}

/// Whether `path` lies on a filesystem that keeps its files in memory.
#[cfg(target_os = "linux")]
fn in_memory(path: &Path) -> Option<bool> {
    let kind = rustix::fs::statfs(path).ok()?.f_type;
    // The kinds of tmpfs and ramfs.
    Some(kind == 0x0102_1994 || kind == 0x8584_58f6)
}

/// Linux alone names the kind of a filesystem by a number.
#[cfg(not(target_os = "linux"))]
fn in_memory(_path: &Path) -> Option<bool> {
    None
}

#[cfg(test)]
#[path = "guest_firmware.test.rs"]
mod tests;
