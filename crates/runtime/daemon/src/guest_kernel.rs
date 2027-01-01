//! Whether the guest kernel the node file names can run this node's guests: judged once, before
//! any start-up proof boots a guest on it.
//!
//! A kernel is judged by the configuration its recipe publishes beside it (`<kernel>.config`).
//! The kernel of a tools release is not judged here: its release attests the kind of node it
//! boots on, and a node takes only the one of its own kind.

use std::path::{Path, PathBuf};

use agentrun_node_config::{GuestOs, NodeConfiguration};

use crate::backend::BackendKind;

/// The options a kernel needs to run under `kvm_pvm`.
const PVM_OPTIONS: [&str; 2] = ["CONFIG_PVM_GUEST=y", "CONFIG_X86_PIE=y"];

/// The options an Android guest's kernel needs beside those of every guest.
const ANDROID_OPTIONS: [&str; 4] = [
    "CONFIG_ANDROID_BINDERFS=y",
    "CONFIG_ANDROID_BINDER_FREEZE_VPID=y",
    "CONFIG_MEMFD_ASHMEM_COMPAT=y",
    "CONFIG_BLK_DEV_WRITE_MOUNTED=y",
];

/// Whether this host's KVM is `kvm_pvm`.
pub fn is_pvm_host() -> bool {
    Path::new("/sys/module/kvm_pvm").exists()
}

/// Why a node of `configuration` over the backend `kind` runs no guest on a host whose KVM is
/// `kvm_pvm` where `pvm`; none where its guest kernel fits. A node of Linux guests that names no
/// kernel boots those of its templates' tools releases alone.
pub fn refusal(kind: BackendKind, configuration: &NodeConfiguration, pvm: bool) -> Option<String> {
    if kind != BackendKind::Firecracker {
        return None;
    }
    let settings = &configuration.vmm.firecracker;
    let android = settings.runtime.platform.os == GuestOs::Android;
    let (needs, recipe) = match (android, pvm) {
        (true, true) => {
            return Some(
                "an Android node cannot run on a PVM host: no Android kernel is built for PVM"
                    .to_owned(),
            );
        }
        (true, false) => (&ANDROID_OPTIONS[..], "android-x86_64"),
        (false, true) => (&PVM_OPTIONS[..], "pvm-x86_64"),
        (false, false) => return None,
    };
    let guests = if android { "Android guests" } else { "PVM" };
    let Some(kernel) = settings.kernel.as_deref() else {
        return android.then(|| {
            "an Android node needs vmm.firecracker.kernel: no tools release holds an Android kernel"
                .to_owned()
        });
    };
    let beside = configuration_of(kernel);
    let text = match std::fs::read_to_string(&beside) {
        Ok(text) => text,
        Err(error) => {
            return Some(format!(
                "a kernel for {guests} needs its configuration beside it at {}: {error}",
                beside.display()
            ));
        }
    };
    let missing = missing(&text, needs);
    (!missing.is_empty()).then(|| {
        format!(
            "vmm.firecracker.kernel {} was not built for {guests}: its configuration lacks {}; \
             build it with scripts/guest/build-kernel.sh --recipe {recipe}",
            kernel.display(),
            missing.join(", ")
        )
    })
}

/// The configuration a recipe publishes beside the kernel file itself, which the node file may
/// name by a link.
fn configuration_of(kernel: &Path) -> PathBuf {
    let file = std::fs::canonicalize(kernel).unwrap_or_else(|_| kernel.to_owned());
    let mut name = file.into_os_string();
    name.push(".config");
    PathBuf::from(name)
}

/// The options of `needs` that the kernel configuration `text` does not turn on.
fn missing(text: &str, needs: &[&'static str]) -> Vec<&'static str> {
    let is_on = |option: &str| text.lines().any(|line| line.trim_end() == option);
    needs
        .iter()
        .copied()
        .filter(|option| !is_on(option))
        .collect()
}

#[cfg(test)]
#[path = "guest_kernel.test.rs"]
mod tests;
