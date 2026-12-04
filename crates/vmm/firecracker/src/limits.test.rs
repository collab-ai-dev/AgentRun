use agentrun_domain::{SandboxLimits, TokenRate};

use super::*;

fn rate(bytes: Option<u64>, ops: Option<u64>, burst: u32) -> TokenRate {
    TokenRate::new(bytes, ops, burst).unwrap()
}

#[test]
fn a_bucket_holds_its_burst_of_rate() {
    let limiter = limiter(rate(Some(1 << 20), Some(100), 4));
    assert_eq!(
        limiter.bandwidth,
        TokenBucket {
            size: 4 << 20,
            refill_time: 4000
        }
    );
    assert_eq!(
        limiter.ops,
        TokenBucket {
            size: 400,
            refill_time: 4000
        }
    );
    let bytes_only = super::limiter(rate(Some(10), None, 1));
    assert_eq!(bytes_only.ops, TokenBucket::EMPTY);
}

#[test]
fn a_boot_names_a_limiter_only_where_the_sandbox_has_one() {
    assert_eq!(disk_at_boot(&SandboxLimits::UNLIMITED), None);
    let limits = SandboxLimits::new(Some(rate(Some(1), None, 1)), None);
    assert!(disk_at_boot(&limits).is_some());
    assert_eq!(egress_at_boot(&limits), None);
}

#[test]
fn a_restore_writes_every_limiter_whole() {
    let had = SandboxLimits::new(Some(rate(Some(5), None, 1)), Some(rate(None, Some(7), 2)));
    let none = SandboxLimits::UNLIMITED;
    // Only the checkpoint had them: each is written empty.
    assert_eq!(disk_at_restore(&had, &none), Some(RateLimiter::EMPTY));
    assert_eq!(egress_at_restore(&had, &none), Some(RateLimiter::EMPTY));
    // Neither has them: no request.
    assert_eq!(disk_at_restore(&none, &none), None);
    // The sandbox's own wins.
    let mine = SandboxLimits::new(Some(rate(Some(9), None, 1)), None);
    assert_eq!(
        disk_at_restore(&none, &mine).unwrap().bandwidth,
        TokenBucket {
            size: 9,
            refill_time: 1000
        }
    );
}
