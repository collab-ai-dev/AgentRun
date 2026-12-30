//! A sandbox's class mapped to its VM's priority.
//!
//! | Class | CPU share | `oom_score_adj` | Guest reclaim age |
//! |---|---|---|---|
//! | `latency_sensitive` | Weighted by vCPUs | 500 | 30 s |
//! | `best_effort` | `cpu.idle` | 900 | 5 s |
//!
//! The share is applied by the pool thread once the guest answered or 2 s after the claim; the
//! OOM score on the claimed process, on the create's path, only where it differs from the one a
//! stock's build gave it; the reclaim age on a cold boot's command line or in a restored best-effort guest's
//! hello. Priority and limits are outside a checkpoint's compatibility: a restore takes those of
//! the sandbox it starts.

use std::time::Duration;

use agentrun_domain::SandboxClass;

use super::cgroup::{CpuShare, owed_share};

/// The OOM score of a VMM as it is spawned: the kernel's default.
pub const SPAWNED_OOM_SCORE_ADJ: i32 = 0;

/// The OOM score that a stock's build gives its VMM: the one of the default class, so that a claim
/// of that class writes nothing. Each write takes one lock of the whole kernel.
pub const STOCK_OOM_SCORE_ADJ: i32 = 500;

/// A VM's priority.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Priority {
    pub share: CpuShare,
    pub oom_score_adj: i32,
    pub reclaim_age: Duration,
}

impl Priority {
    /// The priority of a class at a vCPU count.
    pub fn of(class: SandboxClass, vcpus: u32) -> Self {
        let (oom_score_adj, reclaim_age) = match class {
            SandboxClass::LatencySensitive => (500, Duration::from_secs(30)),
            SandboxClass::BestEffort => (900, Duration::from_secs(5)),
        };
        Priority {
            share: owed_share(class, vcpus),
            oom_score_adj,
            reclaim_age,
        }
    }

    /// The OOM score to write on the claimed process, where it differs from `current`.
    pub fn oom_score_write(&self, current: i32) -> Option<i32> {
        (self.oom_score_adj != current).then_some(self.oom_score_adj)
    }
}

#[cfg(test)]
#[path = "priority.test.rs"]
mod tests;
