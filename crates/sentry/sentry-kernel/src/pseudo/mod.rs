//! The sentry's own trees and devices: `/proc`, `/sys`, `/dev`, devpts and terminals with their
//! line discipline.
//!
//! **Owner: step S7 (I/O and pseudo files, with `io`).** It plugs in at [`register`], the view's
//! [`trees`] (the nodes of each tree, which the files subsystem's opens and lookups reach through
//! `kernel.fs.trees`), the spawn's hook [`spawn_terminal`] (step 8), the finish's
//! [`deliver_hangups`], and its parts of the state objects (`kernel.pseudo`: the first devpts
//! instance, the hang-up queue, the writable sysctls; `state.pseudo`: the controlling terminal).
//!
//! | Module | Holds |
//! |---|---|
//! | [`tty`] | A terminal's state and its line discipline |
//! | [`pty`] | devpts instances, the two sides of a terminal, job control, the terminal requests |
//! | [`dev`] | `/dev/null`, `zero`, `full`, `random`, `urandom` |
//! | [`proc`] | The renderings of `/proc` |
//! | [`trees`] | The nodes of `/proc`, `/sys`, `/dev` and devpts, and their open files |

pub mod dev;
pub mod devpts;
mod fdopen;
pub mod mem;
pub mod proc;
pub mod pty;
pub mod sysctl;
pub mod trees;
pub mod tty;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::context::ThreadContext;
use crate::kernel::Kernel;
use crate::lock::Lock;
use crate::platform::{Errno, Host, SysResult};
use crate::sys::CallTable;
use crate::task::Process;
use crate::task::cred::CAP_SYS_RESOURCE;

/// Registers the pseudo-file calls: none of their own; the trees are reached by opens.
pub(crate) fn register(_table: &mut CallTable) {}

/// The sentry-wide part, `kernel.pseudo`.
#[derive(Debug)]
pub struct KernelPart {
    /// The first devpts instance (`/dev/pts`).
    pub devpts: Arc<pty::Devpts>,
    /// The devpts instances the mounts of `devpts` made.
    pub instances: devpts::Instances,
    /// The hang-ups the masters' last closes queued.
    pub hangups: Arc<pty::Hangups>,
    /// The host and domain names, as `/proc/sys/kernel` shows them.
    pub names: Lock<(Vec<u8>, Vec<u8>)>,
    nr_open: AtomicU64,
    mount_max: AtomicU64,
    max_map_count: AtomicU64,
    /// The key limits and the user namespaces' limit.
    pub values: sysctl::Values,
    /// The change sources of the host name, the domain name and every other sysctl.
    pub host_name: Arc<crate::change::ChangeSource>,
    pub domain_name: Arc<crate::change::ChangeSource>,
    pub sysctls: Arc<crate::change::ChangeSource>,
}

impl KernelPart {
    pub fn new(_host: &Arc<dyn Host>) -> SysResult<KernelPart> {
        let hangups = Arc::new(pty::Hangups::default());
        Ok(KernelPart {
            devpts: pty::Devpts::new(pty::Options::first(), Arc::clone(&hangups)),
            instances: devpts::Instances::default(),
            hangups,
            names: Lock::with_class((b"localhost".to_vec(), b"(none)".to_vec()), "pseudo names"),
            nr_open: AtomicU64::new(1_048_576),
            mount_max: AtomicU64::new(100_000),
            max_map_count: AtomicU64::new(65_530),
            values: sysctl::Values::default(),
            host_name: Arc::default(),
            domain_name: Arc::default(),
            sysctls: Arc::default(),
        })
    }

    /// The value of a writable numeric sysctl.
    pub fn sysctl_value(&self, path: &[u8]) -> u64 {
        match path {
            b"fs/nr_open" => self.nr_open.load(Ordering::Relaxed),
            b"fs/mount-max" => self.mount_max.load(Ordering::Relaxed),
            _ => self.max_map_count.load(Ordering::Relaxed),
        }
    }

    /// A write of a writable sysctl: effective uid 0 alone (`EPERM` at the write); a number is
    /// the write's first word, in its range, else `EINVAL`. The names, the key limits and the
    /// user namespaces' limit are the sysctl module's.
    pub fn write_sysctl(&self, ctx: &ThreadContext, path: &[u8], data: &[u8]) -> SysResult<usize> {
        if let Some(r) = sysctl::write(ctx, path, data) {
            return r;
        }
        if ctx.thread.creds.get().euid != 0 {
            return Err(Errno::EPERM);
        }
        match path {
            b"fs/nr_open" | b"fs/mount-max" | b"vm/max_map_count" => {
                let text = std::str::from_utf8(data).map_err(|_| Errno::EINVAL)?;
                let word = text.split_whitespace().next().ok_or(Errno::EINVAL)?;
                let v: u64 = word.parse().map_err(|_| Errno::EINVAL)?;
                let (cell, range) = match path {
                    b"fs/nr_open" => (&self.nr_open, 64..=2_147_483_584),
                    b"fs/mount-max" => (&self.mount_max, 1..=u64::from(u32::MAX)),
                    _ => (&self.max_map_count, 0..=i32::MAX as u64),
                };
                if !range.contains(&v) {
                    return Err(Errno::EINVAL);
                }
                cell.store(v, Ordering::Relaxed);
                Ok(data.len())
            }
            _ => Err(Errno::EIO),
        }
    }
}

/// The process's part, `process.pseudo`.
#[derive(Debug, Default)]
pub struct ProcessPart {}

/// The part under the process's state lock, `state.pseudo`.
#[derive(Debug, Default)]
pub struct StatePart {
    /// The controlling terminal; a fork's child inherits it.
    pub tty: Option<Arc<tty::Terminal>>,
}

/// The thread's part, `thread.pseudo`.
#[derive(Debug, Default)]
pub struct ThreadPart {}

/// The context's part, `ctx.pseudo`.
#[derive(Debug, Default)]
pub struct ContextPart {}

/// The trees the view reaches: the kernel's maker sets them in `kernel.fs`.
pub fn trees() -> Arc<dyn crate::fs::trees::Trees> {
    Arc::new(trees::PseudoTrees)
}

/// Sends the queued terminal hang-ups, holding no lock.
pub fn deliver_hangups(kernel: &Kernel) {
    kernel.pseudo.hangups.deliver(kernel);
}

/// Step 8 of a spawn with a terminal: makes its node of (rows, columns) in the first devpts
/// instance, sets it as the process's controlling terminal, and makes the process its session's
/// foreground group.
pub fn spawn_terminal(kernel: &Kernel, process: &Arc<Process>, size: (u16, u16)) -> SysResult<()> {
    pty::make_spawn_terminal(kernel, process, &kernel.pseudo.devpts, size).map(|_| ())
}

/// The inode of a tree node: the FNV-1a 64 of its canonical path, at least 2.
pub fn inode(path: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in path {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h.max(2)
}

/// Whether a caller may lower `oom_score_adj` below the floor.
pub fn may_lower_oom(ctx: &ThreadContext) -> bool {
    ctx.thread.creds.get().has(CAP_SYS_RESOURCE)
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
