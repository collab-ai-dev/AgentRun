// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! vCPU threads in a cgroup the process's parent prepared.
//!
//! A move of a thread into a cgroup by another process write-locks the host-wide
//! `cgroup_threadgroup_rwsem`, which every fork and exit takes; a thread that writes `0` to a
//! threaded cgroup's `cgroup.threads` moves itself without it (Linux 6.0 or later). The parent
//! lends the process a descriptor of that file, open for writing (`--vcpu-cgroup-fd <N>`); once
//! `PUT /vcpu-cgroup {"confine": true}` asked for it before a boot or a load, each vCPU thread's
//! first action on its VM, before its seccomp filter and its first `KVM_RUN`, is that write. A
//! failed move aborts the process: no guest instruction runs outside the cgroup. The descriptor is
//! never closed: the kernel checks each move against the credentials it was opened with.

use std::os::fd::RawFd;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::logger::error;

/// `CGROUP2_SUPER_MAGIC`.
const CGROUP2_SUPER_MAGIC: i64 = 0x6367_7270;

static DESCRIPTOR: OnceLock<RawFd> = OnceLock::new();
static CONFINED: AtomicBool = AtomicBool::new(false);

/// Errors of the vCPU cgroup.
#[derive(Debug, thiserror::Error, displaydoc::Display, PartialEq, Eq)]
pub enum VcpuCgroupError {
    /// --vcpu-cgroup-fd {0}: not a descriptor number above 2
    BadNumber(String),
    /// --vcpu-cgroup-fd {0}: fstatfs: {1}
    Statfs(RawFd, String),
    /// --vcpu-cgroup-fd {0}: not a file of a cgroup v2 filesystem
    NotCgroup2(RawFd),
    /// --vcpu-cgroup-fd {0}: F_GETFL: {1}
    Flags(RawFd, String),
    /// --vcpu-cgroup-fd {0}: opened read-only
    ReadOnly(RawFd),
    /// --vcpu-cgroup-fd was given twice
    Twice,
    /// The process was started without a vCPU cgroup descriptor (--vcpu-cgroup-fd)
    NoDescriptor,
    /// Only {{"confine": true}} confines the vCPU threads
    NotConfine,
}

/// The body of `PUT /vcpu-cgroup`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VcpuCgroupConfig {
    /// Must be true: the vCPU threads move themselves into the cgroup.
    pub confine: bool,
}

/// Takes the descriptor `value` names (`--vcpu-cgroup-fd`): a file of a cgroup v2 filesystem,
/// not opened read-only.
pub fn set_descriptor(value: &str) -> Result<(), VcpuCgroupError> {
    let fd = value
        .parse::<RawFd>()
        .ok()
        .filter(|fd| *fd > 2 && value.bytes().all(|b| b.is_ascii_digit()))
        .ok_or_else(|| VcpuCgroupError::BadNumber(value.to_string()))?;
    // SAFETY: fstatfs writes into the zeroed struct it is given.
    let mut stat: libc::statfs = unsafe { std::mem::zeroed() };
    // SAFETY: as above; the descriptor is checked by the call.
    if unsafe { libc::fstatfs(fd, &mut stat) } < 0 {
        return Err(VcpuCgroupError::Statfs(
            fd,
            std::io::Error::last_os_error().to_string(),
        ));
    }
    #[allow(clippy::unnecessary_cast)]
    if stat.f_type as i64 != CGROUP2_SUPER_MAGIC {
        return Err(VcpuCgroupError::NotCgroup2(fd));
    }
    // SAFETY: F_GETFL on a descriptor checked above.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(VcpuCgroupError::Flags(
            fd,
            std::io::Error::last_os_error().to_string(),
        ));
    }
    if flags & libc::O_ACCMODE == libc::O_RDONLY {
        return Err(VcpuCgroupError::ReadOnly(fd));
    }
    DESCRIPTOR.set(fd).map_err(|_| VcpuCgroupError::Twice)
}

/// `PUT /vcpu-cgroup`: every vCPU thread of the VM the process builds next moves itself into the
/// cgroup.
pub fn confine(config: &VcpuCgroupConfig) -> Result<(), VcpuCgroupError> {
    if !config.confine {
        return Err(VcpuCgroupError::NotConfine);
    }
    if DESCRIPTOR.get().is_none() {
        return Err(VcpuCgroupError::NoDescriptor);
    }
    CONFINED.store(true, Ordering::Release);
    Ok(())
}

/// Whether the vCPU threads move themselves into the cgroup.
pub fn confined() -> bool {
    CONFINED.load(Ordering::Acquire)
}

/// Moves the calling vCPU thread into the cgroup where the vCPUs are confined: its first action
/// on its VM. A failed move aborts the process.
pub fn move_current_thread() {
    if !confined() {
        return;
    }
    let Some(&fd) = DESCRIPTOR.get() else {
        return;
    };
    if let Err(err) = write_zero(fd) {
        error!("A vCPU thread failed to move itself into its cgroup: {err}; aborting");
        std::process::abort();
    }
}

fn write_zero(fd: RawFd) -> std::io::Result<()> {
    loop {
        // SAFETY: writes one byte from a static buffer to a descriptor the process keeps open.
        let ret = unsafe { libc::write(fd, b"0".as_ptr().cast(), 1) };
        match ret {
            1 => return Ok(()),
            0 => return Err(std::io::Error::from(std::io::ErrorKind::WriteZero)),
            _ => {
                let err = std::io::Error::last_os_error();
                if err.kind() != std::io::ErrorKind::Interrupted {
                    return Err(err);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsRawFd;

    use super::*;

    #[test]
    fn test_confine_needs_true() {
        assert_eq!(
            confine(&VcpuCgroupConfig { confine: false }),
            Err(VcpuCgroupError::NotConfine)
        );
    }

    #[test]
    fn test_config_refuses_unknown_fields() {
        serde_json::from_str::<VcpuCgroupConfig>(r#"{"confine": true, "x": 1}"#).unwrap_err();
        serde_json::from_str::<VcpuCgroupConfig>(r#"{}"#).unwrap_err();
        assert_eq!(
            serde_json::from_str::<VcpuCgroupConfig>(r#"{"confine": true}"#).unwrap(),
            VcpuCgroupConfig { confine: true }
        );
    }

    #[test]
    fn test_descriptor_checks() {
        for bad in ["", "1", "2", "-4", "x", "3 "] {
            assert!(matches!(
                set_descriptor(bad),
                Err(VcpuCgroupError::BadNumber(_))
            ));
        }
        assert!(matches!(
            set_descriptor("60000"),
            Err(VcpuCgroupError::Statfs(60000, _))
        ));
        let file = std::fs::File::open("/proc/self/stat").unwrap();
        assert_eq!(
            set_descriptor(&file.as_raw_fd().to_string()),
            Err(VcpuCgroupError::NotCgroup2(file.as_raw_fd()))
        );
        // A cgroup v2 file opened read-only is refused.
        if let Ok(file) = std::fs::File::open("/sys/fs/cgroup/cgroup.procs") {
            let fd = file.as_raw_fd();
            match set_descriptor(&fd.to_string()) {
                Err(VcpuCgroupError::ReadOnly(refused)) => assert_eq!(refused, fd),
                // A host on cgroup v1 has no cgroup v2 file there.
                Err(VcpuCgroupError::NotCgroup2(_)) => {}
                other => panic!("unexpected: {other:?}"),
            }
        }
    }

    #[test]
    fn test_move_without_confinement_does_nothing() {
        assert!(!confined());
        move_current_thread();
    }
}
