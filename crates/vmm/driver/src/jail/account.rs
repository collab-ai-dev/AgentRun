//! The VMM account: a user and group of its own per VMM, above the ranges systemd gives people
//! and containers.

use crate::error::{DriverError, Result};

/// The default `vmm.<backend>.account_base`.
pub const DEFAULT_ACCOUNT_BASE: u32 = 1_879_048_192;

/// The group every VMM account joins (`account_group`).
pub const DEFAULT_ACCOUNT_GROUP: &str = "agentrun-vmm";

/// The VMM's file mode mask.
pub const VMM_UMASK: u32 = 0o077;

/// The core limit that keeps the kernel from writing a core: a VMM's core holds its guest's
/// memory.
pub const NO_CORE_LIMIT_BYTES: u64 = 1;

/// The accounts' settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountConfig {
    /// `vmm.<backend>.account_base`.
    pub base: u32,
    /// The group ID of `account_group`.
    pub group_gid: u32,
    /// The group ID of `/dev/kvm`.
    pub kvm_gid: u32,
    /// `vmm.<backend>.core_dumps`.
    pub core_dumps: bool,
}

/// One VMM's account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VmmAccount {
    pub uid: u32,
    pub gid: u32,
    /// The supplementary groups: `account_group` and `/dev/kvm`'s group.
    pub groups: [u32; 2],
    pub umask: u32,
    /// The core limit to set, where core dumps are off.
    pub core_limit: Option<u64>,
}

impl AccountConfig {
    /// The account of the VMM whose process ID is `pid`: the base plus the pid, for user and
    /// group alike.
    pub fn account(&self, pid: u32) -> Result<VmmAccount> {
        let Some(id) = self.base.checked_add(pid) else {
            return Err(DriverError::unsupported(
                "the VMM account",
                format!("account base {} plus pid {pid} overflows", self.base),
            ));
        };
        if id == u32::MAX {
            return Err(DriverError::unsupported(
                "the VMM account",
                "the account would be the invalid ID",
            ));
        }
        Ok(VmmAccount {
            uid: id,
            gid: id,
            groups: [self.group_gid, self.kvm_gid],
            umask: VMM_UMASK,
            core_limit: (!self.core_dumps).then_some(NO_CORE_LIMIT_BYTES),
        })
    }

    /// The pid an account was made for, where it is one of this base's.
    pub fn pid_of(&self, uid: u32) -> Option<u32> {
        uid.checked_sub(self.base).filter(|pid| *pid > 0)
    }

    /// Of the accounts that own files, those whose VMM is no longer running: what reclamation
    /// gives back at start.
    pub fn reclaimable(&self, owners: &[u32], running: impl Fn(u32) -> bool) -> Vec<u32> {
        let mut out: Vec<u32> = owners
            .iter()
            .copied()
            .filter(|uid| self.pid_of(*uid).is_some_and(|pid| !running(pid)))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// What sharing a file with the VMMs' group changes: the group it takes and the mode it takes,
/// each `None` where the file has it already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShareChange {
    pub group: Option<u32>,
    pub mode: Option<u32>,
}

impl ShareChange {
    /// Whether the file is left as it is.
    pub fn is_none(&self) -> bool {
        self.group.is_none() && self.mode.is_none()
    }
}

/// The change that shares a file of mode `mode` and group `gid` with the VMMs: the group
/// `group` (where one is given), and mode `0440` plus the owner's write bit where it had one, so a
/// sealed file keeps no write bit. A file a restore shared already, which later restores share
/// again, changes nothing: no inode lock and no journal write for the many restores of one file.
pub fn share_change(mode: u32, gid: u32, group: Option<u32>) -> ShareChange {
    let wanted = 0o440 | (mode & 0o200);
    ShareChange {
        group: group.filter(|group| *group != gid),
        mode: (mode & 0o7777 != wanted).then_some(wanted),
    }
}

/// Shares the file at `path` with the VMMs' group `group` (where given; `chown` changes its
/// group) as [`share_change`] says, reading its metadata once and leaving what is already right.
pub fn share_file(
    path: &std::path::Path,
    group: Option<u32>,
    chown: impl FnOnce(&std::path::Path, u32) -> std::io::Result<()>,
) -> std::io::Result<ShareChange> {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    let meta = std::fs::metadata(path)?;
    let change = share_change(meta.mode(), meta.gid(), group);
    if let Some(group) = change.group {
        chown(path, group)?;
    }
    if let Some(mode) = change.mode {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
    Ok(change)
}

#[cfg(test)]
#[path = "account.test.rs"]
mod tests;
