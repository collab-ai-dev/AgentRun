//! The 16 resource limits of a process.

use crate::platform::{Errno, SysResult};

pub const RLIMIT_CPU: u32 = 0;
pub const RLIMIT_FSIZE: u32 = 1;
pub const RLIMIT_DATA: u32 = 2;
pub const RLIMIT_STACK: u32 = 3;
pub const RLIMIT_CORE: u32 = 4;
pub const RLIMIT_RSS: u32 = 5;
pub const RLIMIT_NPROC: u32 = 6;
pub const RLIMIT_NOFILE: u32 = 7;
pub const RLIMIT_MEMLOCK: u32 = 8;
pub const RLIMIT_AS: u32 = 9;
pub const RLIMIT_LOCKS: u32 = 10;
pub const RLIMIT_SIGPENDING: u32 = 11;
pub const RLIMIT_MSGQUEUE: u32 = 12;
pub const RLIMIT_NICE: u32 = 13;
pub const RLIMIT_RTPRIO: u32 = 14;
pub const RLIMIT_RTTIME: u32 = 15;
/// The number of resources.
pub const RLIMITS: usize = 16;
/// No limit.
pub const RLIM_INFINITY: u64 = u64::MAX;

/// One limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rlimit {
    pub soft: u64,
    pub hard: u64,
}

/// A process's limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rlimits(pub [Rlimit; RLIMITS]);

impl Rlimits {
    /// The first limits: the launcher's for all 16, but `RLIMIT_NICE` and `RLIMIT_RTPRIO`, which
    /// are 0 for every tenant: a tenant thread is a thread of the sentry and must not run ahead of
    /// the guest's own processes.
    pub fn first(launcher: [(u64, u64); RLIMITS]) -> Rlimits {
        let mut r = Rlimits(launcher.map(|(soft, hard)| Rlimit { soft, hard }));
        r.0[RLIMIT_NICE as usize] = Rlimit { soft: 0, hard: 0 };
        r.0[RLIMIT_RTPRIO as usize] = Rlimit { soft: 0, hard: 0 };
        r
    }

    /// Sets one limit: a resource out of range, or a soft limit above the hard, answers `EINVAL`.
    pub fn set(&mut self, resource: u32, soft: u64, hard: u64) -> SysResult<()> {
        if soft > hard {
            return Err(Errno::EINVAL);
        }
        let slot = self.0.get_mut(resource as usize).ok_or(Errno::EINVAL)?;
        *slot = Rlimit { soft, hard };
        Ok(())
    }

    /// One limit; a resource out of range reads as unlimited.
    pub fn get(&self, resource: u32) -> Rlimit {
        self.0.get(resource as usize).copied().unwrap_or(Rlimit {
            soft: RLIM_INFINITY,
            hard: RLIM_INFINITY,
        })
    }
}

impl Default for Rlimits {
    fn default() -> Rlimits {
        Rlimits(
            [Rlimit {
                soft: RLIM_INFINITY,
                hard: RLIM_INFINITY,
            }; RLIMITS],
        )
    }
}
