// Copyright © 2026 AgentRun contributors
// SPDX-License-Identifier: Apache-2.0

//! A bucket holds what its rate gives, whatever the pace of its requests: an idle time fills it
//! once, and no fraction of a token is lost or won.
//!
//! The time between a snapshot and its restore is idle time too. A snapshot therefore keeps when
//! its bucket last saw activity on the host's wall clock, the one clock that goes on across
//! processes, hosts and boots. A copy of a snapshot taken long ago starts with a full bucket,
//! whatever the snapshot's own guest had spent; a guest that is saved and restored at once wins
//! nothing by it.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::TokenBucket;

/// The wall clock in nanoseconds since 1970: a `u64` lasts to the year 2554.
fn unix_ns_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_nanos()).ok())
        .unwrap_or(0)
}

/// The wall clock at `instant`, which has passed.
pub(super) fn unix_ns_of(instant: Instant) -> u64 {
    let elapsed = u64::try_from(instant.elapsed().as_nanos()).unwrap_or(u64::MAX);
    unix_ns_now().saturating_sub(elapsed)
}

impl TokenBucket {
    /// Has this bucket last seen activity at `unix_ns` on the wall clock, or now if that is still
    /// to come. A time that is too long ago for this process's clock leaves the bucket full.
    pub(super) fn idle_since(&mut self, unix_ns: u64) {
        let now = Instant::now();
        let idle = Duration::from_nanos(unix_ns_now().saturating_sub(unix_ns));
        self.last_update = match now.checked_sub(idle) {
            Some(last_update) => last_update,
            None => {
                self.budget = self.size;
                now
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use utils::time::MockClock;

    use super::*;
    use crate::rate_limiter::BucketReduction;
    use crate::snapshot::Persist;

    fn takes(bucket: &mut TokenBucket, tokens: u64) -> bool {
        bucket.reduce(tokens) == BucketReduction::Success
    }

    #[test]
    fn an_idle_time_fills_a_bucket_once() {
        let clock = MockClock::new();
        let mut bucket = TokenBucket::new_mocked(100, 0, 1000, &clock).unwrap();
        clock.advance(Duration::from_secs(30));
        for _ in 0..10 {
            assert!(takes(&mut bucket, 10));
        }
        assert!(!takes(&mut bucket, 1));
        clock.advance(Duration::from_millis(10));
        assert!(takes(&mut bucket, 1));
        assert!(!takes(&mut bucket, 1));
    }

    #[test]
    fn the_time_a_bucket_was_full_is_no_credit() {
        let clock = MockClock::new();
        let mut bucket = TokenBucket::new_mocked(100, 0, 1000, &clock).unwrap();
        assert!(takes(&mut bucket, 40));
        // The bucket is full again after 400 ms, and idle for 500 more.
        clock.advance(Duration::from_millis(900));
        assert!(takes(&mut bucket, 100));
        assert!(!takes(&mut bucket, 1));
        clock.advance(Duration::from_millis(9));
        assert!(!takes(&mut bucket, 1));
        clock.advance(Duration::from_millis(1));
        assert!(takes(&mut bucket, 1));
    }

    #[test]
    fn a_request_larger_than_the_bucket_waits_from_a_full_one() {
        let clock = MockClock::new();
        let mut bucket = TokenBucket::new_mocked(100, 0, 1000, &clock).unwrap();
        clock.advance(Duration::from_secs(30));
        assert_eq!(
            bucket.reduce(150),
            BucketReduction::OverConsumption(Duration::from_millis(500))
        );
        assert!(!takes(&mut bucket, 1));
    }

    #[test]
    fn a_steady_demand_gets_the_rate_and_one_bucket() {
        // A size and a pace that divide nothing evenly.
        for (size, tokens, pace) in [
            (100u64, 7u64, 1_300_007u64),
            (1000, 1, 600_011),
            (3, 1, 99_991),
        ] {
            let clock = MockClock::new();
            let mut bucket = TokenBucket::new_mocked(size, 0, 1000, &clock).unwrap();
            let mut taken = 0;
            let mut passed = Duration::ZERO;
            let step = Duration::from_nanos(pace);
            while passed < Duration::from_secs(2) {
                while takes(&mut bucket, tokens) {
                    taken += tokens;
                }
                clock.advance(step);
                passed += step;
            }
            let given = size + size * 2;
            assert!(
                taken <= given && taken + tokens + size / 100 >= given,
                "{taken} of {given} tokens"
            );
        }
    }

    /// A restore of a bucket saved with nothing left, `ago` after the save.
    fn restored(refill_ms: u64, ago: Duration) -> TokenBucket {
        let mut bucket = TokenBucket::new(1_000, 0, refill_ms).unwrap();
        assert!(takes(&mut bucket, 1_000));
        bucket.last_update -= ago;
        TokenBucket::restore((), &bucket.save()).unwrap()
    }

    #[test]
    fn a_bucket_restored_long_after_its_save_is_full_once() {
        let mut bucket = restored(1_000_000, Duration::from_secs(1_000));
        assert!(takes(&mut bucket, 1_000));
        assert!(!takes(&mut bucket, 10));
    }

    #[test]
    fn a_bucket_restored_at_once_wins_nothing() {
        let mut bucket = restored(1_000_000, Duration::ZERO);
        assert!(!takes(&mut bucket, 10));
        // A tenth of the time to fill it.
        let mut bucket = restored(1_000_000, Duration::from_secs(100));
        assert!(!takes(&mut bucket, 110));
        assert!(takes(&mut bucket, 100));
    }

    #[test]
    fn a_time_long_ago_or_still_to_come_is_no_error() {
        let mut bucket = restored(1_000_000, Duration::ZERO);
        bucket.idle_since(1);
        assert!(takes(&mut bucket, 1_000));
        bucket.idle_since(u64::MAX);
        assert!(!takes(&mut bucket, 10));
    }
}
