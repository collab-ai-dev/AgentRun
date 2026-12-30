//! A sandbox's ceilings as Firecracker rate limiters: each a token bucket holding `burst_secs` of
//! its rate, refilled over `burst_secs`.
//!
//! A boot names a limiter only where the sandbox has a bucket. A restore writes whole each
//! limiter the sandbox has otherwise than the checkpoint: a bucket the sandbox does not have is
//! written empty, so a checkpoint's limits never outlive it. Where the checkpoint's bucket is the
//! sandbox's, or neither has one, it sends no request: Firecracker restores a device's limiter
//! with the device, and its bucket fills for the time since the checkpoint. A live change writes
//! every limiter either side has.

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

/// What a live change writes: the new limiter, or an empty one where only the old limits had a
/// bucket; none where neither has one.
fn at_change(from: Option<TokenRate>, to: Option<TokenRate>) -> Option<RateLimiter> {
    match (from, to) {
        (_, Some(rate)) => Some(limiter(rate)),
        (Some(_), None) => Some(RateLimiter::EMPTY),
        (None, None) => None,
    }
}

/// What a restore writes: as a live change, but nothing where the checkpoint's bucket is the
/// sandbox's (the device's limiter came back with it).
fn at_restore(saved: Option<TokenRate>, sandbox: Option<TokenRate>) -> Option<RateLimiter> {
    if saved == sandbox {
        return None;
    }
    at_change(saved, sandbox)
}

/// The disk limiter a restore writes on each writable drive.
pub fn disk_at_restore(saved: &SandboxLimits, sandbox: &SandboxLimits) -> Option<RateLimiter> {
    at_restore(saved.disk(), sandbox.disk())
}

/// The egress limiter a restore writes on each NIC.
pub fn egress_at_restore(saved: &SandboxLimits, sandbox: &SandboxLimits) -> Option<RateLimiter> {
    at_restore(saved.egress(), sandbox.egress())
}

/// The disk limiter a live change writes on each writable drive.
pub fn disk_at_change(from: &SandboxLimits, to: &SandboxLimits) -> Option<RateLimiter> {
    at_change(from.disk(), to.disk())
}

/// The egress limiter a live change writes on each NIC.
pub fn egress_at_change(from: &SandboxLimits, to: &SandboxLimits) -> Option<RateLimiter> {
    at_change(from.egress(), to.egress())
}

#[cfg(test)]
#[path = "limits.test.rs"]
mod tests;
