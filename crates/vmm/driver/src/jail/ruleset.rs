//! The filesystem ruleset: every VMM is held to a Landlock ruleset of its own, applied in the
//! spawn child before `exec`. Landlock is required: a kernel below ABI 4 fails host
//! qualification, and no setting runs a VMM without a ruleset. The ruleset uses the kernel's ABI
//! up to 6 (from ABI 6, abstract Unix sockets and signals are scoped too).
//!
//! This module plans the ruleset: the ABI, the access rights it handles (everything the ABI
//! knows, so whatever no rule grants is denied) and each path's grant. It grants no TCP port: a VMM
//! speaks over Unix sockets, vsock and its TAP queues alone. The ruleset reaches no
//! `/proc`: a pagemap is passed as a descriptor the node opened.

use std::path::PathBuf;

use crate::error::{DriverError, Result};
use crate::jail::run_dir::VMM_SUBDIR;

/// The lowest Landlock ABI a host may run VMMs on.
pub const MIN_LANDLOCK_ABI: u32 = 4;
/// The highest Landlock ABI the ruleset uses.
pub const MAX_LANDLOCK_ABI: u32 = 6;

/// Landlock's filesystem access rights.
pub mod access {
    pub const EXECUTE: u64 = 1 << 0;
    pub const WRITE_FILE: u64 = 1 << 1;
    pub const READ_FILE: u64 = 1 << 2;
    pub const READ_DIR: u64 = 1 << 3;
    pub const REMOVE_DIR: u64 = 1 << 4;
    pub const REMOVE_FILE: u64 = 1 << 5;
    pub const MAKE_CHAR: u64 = 1 << 6;
    pub const MAKE_DIR: u64 = 1 << 7;
    pub const MAKE_REG: u64 = 1 << 8;
    pub const MAKE_SOCK: u64 = 1 << 9;
    pub const MAKE_FIFO: u64 = 1 << 10;
    pub const MAKE_BLOCK: u64 = 1 << 11;
    pub const MAKE_SYM: u64 = 1 << 12;
    /// ABI 2.
    pub const REFER: u64 = 1 << 13;
    /// ABI 3.
    pub const TRUNCATE: u64 = 1 << 14;
    /// ABI 5.
    pub const IOCTL_DEV: u64 = 1 << 15;

    /// The rights a rule on a file (not a directory) may hold.
    pub const FILE: u64 = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE | IOCTL_DEV;
}

/// Landlock's network access rights (ABI 4).
pub mod net {
    pub const BIND_TCP: u64 = 1 << 0;
    pub const CONNECT_TCP: u64 = 1 << 1;
}

/// Landlock's scopes (ABI 6).
pub mod scope {
    pub const ABSTRACT_UNIX_SOCKET: u64 = 1 << 0;
    pub const SIGNAL: u64 = 1 << 1;
}

/// The ruleset's ABI on a kernel that offers `kernel_abi`: refused below 4, at most 6.
pub fn negotiate(kernel_abi: u32) -> Result<u32> {
    if kernel_abi < MIN_LANDLOCK_ABI {
        return Err(DriverError::unsupported(
            "host.landlock",
            format!("Landlock ABI {kernel_abi} is below {MIN_LANDLOCK_ABI}"),
        ));
    }
    Ok(kernel_abi.min(MAX_LANDLOCK_ABI))
}

/// The filesystem rights an ABI handles.
pub const fn handled_fs(abi: u32) -> u64 {
    let mut rights = (1 << 13) - 1;
    if abi >= 2 {
        rights |= access::REFER;
    }
    if abi >= 3 {
        rights |= access::TRUNCATE;
    }
    if abi >= 5 {
        rights |= access::IOCTL_DEV;
    }
    rights
}

/// The scopes an ABI restricts.
pub const fn scoped(abi: u32) -> u64 {
    if abi >= 6 {
        scope::ABSTRACT_UNIX_SOCKET | scope::SIGNAL
    } else {
        0
    }
}

/// What one VMM's ruleset grants.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RulesetInputs {
    /// The VMM binary: execute.
    pub vmm_binary: PathBuf,
    /// Directories read only: the guest kernels, the tools store, the decoded store and the
    /// assembled images of each data directory, and the first data directory's scratch bases.
    pub read_only_dirs: Vec<PathBuf>,
    /// Devices opened: `/dev/kvm`; `/dev/urandom` (Cloud Hypervisor); `/dev/userfaultfd` where
    /// the node pages guests.
    pub devices: Vec<PathBuf>,
    /// The VM's run directory: read and write, the `ioctl`s of the device nodes the node makes in
    /// it, files made only in `vmm/`.
    pub run_dir: PathBuf,
    /// The VM's delta directory, on the checkpoint's filesystem: read and write its own files
    /// (a capture's outputs the node links into its `capture/`, a restore's checkpoint files
    /// linked in), and the `ioctl`s of the device nodes there (each served device's alias, a
    /// restore's memory device). It makes no file there.
    pub delta_dir: Option<PathBuf>,
    /// The VMM's directories in the other delta roots, granted as its delta directory: a VMM
    /// spawned before its VM is known gets `vms/<backend id>` in every root.
    pub other_delta_dirs: Vec<PathBuf>,
    /// Where the VMM makes a capture's files itself, `capture/` of each of its delta directories:
    /// as its delta directory, and files made there too. The node lends each to the VMM's account
    /// only while a capture's request runs. Cloud Hypervisor's alone: a Firecracker VMM opens
    /// the outputs the node links in, which its delta directory's grant covers, and leaves this
    /// empty.
    pub capture_dirs: Vec<PathBuf>,
    /// The VM's own display directory, a desktop guest's (Cloud Hypervisor): read and write.
    pub display_dir: Option<PathBuf>,
}

/// One rule: a path beneath which the rights hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathRule {
    pub path: PathBuf,
    pub access: u64,
    /// Whether the path is a directory (a file's rule holds only file rights).
    pub directory: bool,
}

/// One rule: a TCP port on which the rights hold; port 0 is a bind to a port the kernel chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortRule {
    pub port: u16,
    pub access: u64,
}

/// A planned ruleset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RulesetPlan {
    pub abi: u32,
    /// Every right the ruleset handles: what no rule grants is denied.
    pub handled_fs: u64,
    /// Every TCP right the ruleset handles. A VMM's handles both and grants no port, a second wall
    /// behind its empty network namespace.
    pub handled_net: u64,
    pub scoped: u64,
    pub rules: Vec<PathRule>,
    pub ports: Vec<PortRule>,
}

impl RulesetPlan {
    /// Plans the ruleset of one VMM at an ABI [`negotiate`] answered.
    pub fn new(abi: u32, inputs: &RulesetInputs) -> Self {
        use access::*;
        let handled = handled_fs(abi);
        let mut rules = Vec::new();
        let mut add = |path: &PathBuf, rights: u64, directory: bool| {
            let mut rights = rights & handled;
            if !directory {
                rights &= FILE;
            }
            rules.push(PathRule {
                path: path.clone(),
                access: rights,
                directory,
            });
        };
        add(&inputs.vmm_binary, EXECUTE | READ_FILE, false);
        for dir in &inputs.read_only_dirs {
            add(dir, READ_FILE | READ_DIR, true);
        }
        for device in &inputs.devices {
            add(device, READ_FILE | WRITE_FILE | IOCTL_DEV, false);
        }
        let use_rights = READ_FILE | WRITE_FILE | READ_DIR | TRUNCATE;
        // The node makes a node of each block device the VMM opens where its ruleset reaches it
        // (a Firecracker restore's memory device in the run directory; each served device's
        // alias, and a Cloud Hypervisor restore's memory device, in the delta directory), and the
        // VMM asks its size and identity by `ioctl`; the VMM itself makes no device node anywhere.
        add(&inputs.run_dir, use_rights | IOCTL_DEV, true);
        add(
            &inputs.run_dir.join(VMM_SUBDIR),
            use_rights | MAKE_REG | MAKE_SOCK,
            true,
        );
        for delta in inputs.delta_dir.iter().chain(&inputs.other_delta_dirs) {
            add(delta, use_rights | IOCTL_DEV, true);
        }
        for capture in &inputs.capture_dirs {
            add(capture, use_rights | IOCTL_DEV | MAKE_REG, true);
        }
        if let Some(display) = &inputs.display_dir {
            add(display, READ_FILE | WRITE_FILE | READ_DIR | TRUNCATE, true);
        }
        RulesetPlan {
            abi,
            handled_fs: handled,
            handled_net: net::BIND_TCP | net::CONNECT_TCP,
            scoped: scoped(abi),
            rules,
            ports: Vec::new(),
        }
    }

    /// The rights the ruleset grants beneath `path`: the union of every rule at or above it.
    pub fn granted(&self, path: &std::path::Path) -> u64 {
        self.rules
            .iter()
            .filter(|rule| path.starts_with(&rule.path))
            .fold(0, |rights, rule| rights | rule.access)
    }
}

#[cfg(test)]
#[path = "ruleset.test.rs"]
mod tests;
