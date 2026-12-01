//! A sandbox's ceilings as Firecracker rate limiters: each a token bucket holding `burst_secs` of
//! its rate, refilled over `burst_secs`.
//!
//! A boot names a limiter only where the sandbox has a bucket. A restore writes every limiter
//! whole: a bucket the sandbox does not have is written empty, so a checkpoint's limits never
//! outlive it; where neither the checkpoint nor the sandbox has one, no request is sent.

use agentrun_domain::{SandboxLimits, TokenRate};

use crate::api::model::{RateLimiter, TokenBucket};

/// The bucket of a rate: `rate × burst_secs` tokens refilled every `burst_secs` seconds.
fn bucket(rate: Option<u64>, burst_secs: u32) -> TokenBucket {
    match rate {
        Some(rate) => TokenBucket {
            size: rate.saturating_mul(u64::from(burst_secs)),
            refill_time: u64::from(burst_secs).saturating_mul(1000),
        },
        None => TokenBucket::EMPTY,
    }
}

/// The limiter of a token rate.
pub fn limiter(rate: TokenRate) -> RateLimiter {
    RateLimiter {
        bandwidth: bucket(rate.bytes_per_sec(), rate.burst_secs()),
        ops: bucket(rate.operations_per_sec(), rate.burst_secs()),
    }
}

/// The disk limiter a boot names on each writable drive, where the sandbox limits its disk.
pub fn disk_at_boot(limits: &SandboxLimits) -> Option<RateLimiter> {
    limits.disk().map(limiter)
}

/// The egress limiter a boot names on each NIC, where the sandbox limits its egress.
pub fn egress_at_boot(limits: &SandboxLimits) -> Option<RateLimiter> {
    limits.egress().map(limiter)
}

/// What a restore writes: the sandbox's limiter, or an empty one where only the checkpoint had a
/// bucket; none where neither has one.
fn at_restore(saved: Option<TokenRate>, sandbox: Option<TokenRate>) -> Option<RateLimiter> {
    match (saved, sandbox) {
        (_, Some(rate)) => Some(limiter(rate)),
        (Some(_), None) => Some(RateLimiter::EMPTY),
        (None, None) => None,
    }
}

/// The disk limiter a restore writes on each writable drive.
pub fn disk_at_restore(saved: &SandboxLimits, sandbox: &SandboxLimits) -> Option<RateLimiter> {
    at_restore(saved.disk(), sandbox.disk())
}

/// The egress limiter a restore writes on each NIC.
pub fn egress_at_restore(saved: &SandboxLimits, sandbox: &SandboxLimits) -> Option<RateLimiter> {
    at_restore(saved.egress(), sandbox.egress())
}

#[cfg(test)]
#[path = "limits.test.rs"]
mod tests;
