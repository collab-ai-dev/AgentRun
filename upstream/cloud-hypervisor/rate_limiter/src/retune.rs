// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A limiter's buckets replaced while it runs.
//!
//! A retune replaces both buckets with the ones given, which start full as a
//! limiter built with them would; a bucket given as `None` limits nothing,
//! so a retune with neither frees the limiter. A blocked limiter keeps its
//! armed timer: the request that went past the old budget waits out the debt
//! it made under the old limit, then the new buckets apply. Arming the timer
//! again would reset its expiry count, and the event loop that was already
//! told of an expiry would then read nothing, which its handler takes for an
//! error.

use std::sync::PoisonError;

use crate::{RateLimiter, TokenBucket};

impl RateLimiter {
    /// Replaces both buckets, each starting full; `None` limits nothing of
    /// that kind.
    pub fn retune(&self, bandwidth: Option<TokenBucket>, ops: Option<TokenBucket>) {
        let mut inner = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        inner.bandwidth = bandwidth;
        inner.ops = ops;
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Duration;

    use crate::{RateLimiter, TokenBucket, TokenType};

    #[test]
    fn a_retune_with_no_bucket_frees_the_limiter() {
        let limiter = RateLimiter::new(1000, 0, 1000, 10, 0, 1000).unwrap();
        assert!(limiter.consume(1000, TokenType::Bytes));
        limiter.retune(None, None);
        assert!(limiter.consume(u64::MAX / 2, TokenType::Bytes));
        assert!(limiter.consume(u64::MAX / 2, TokenType::Ops));
        assert!(!limiter.is_blocked());
    }

    #[test]
    fn a_new_bucket_starts_full() {
        let limiter = RateLimiter::new(100, 0, 1000, 0, 0, 0).unwrap();
        // Drain the bucket to nothing without going past it.
        assert!(limiter.consume(100, TokenType::Bytes));
        limiter.retune(TokenBucket::new(5000, 0, 1000), None);
        assert!(limiter.consume(5000, TokenType::Bytes));
        assert!(!limiter.consume(4000, TokenType::Bytes));
        assert!(limiter.is_blocked());
    }

    #[test]
    fn a_limit_is_set_where_there_was_none() {
        let limiter = RateLimiter::new(0, 0, 0, 0, 0, 0).unwrap();
        assert!(limiter.consume(1 << 40, TokenType::Bytes));
        limiter.retune(None, TokenBucket::new(2, 0, 1000));
        // Bytes stay free.
        assert!(limiter.consume(1 << 40, TokenType::Bytes));
        assert!(limiter.consume(2, TokenType::Ops));
        assert!(!limiter.consume(1, TokenType::Ops));
    }

    #[test]
    fn a_blocked_limiter_waits_out_its_timer_then_takes_the_new_buckets() {
        let limiter = RateLimiter::new(1000, 0, 1000, 0, 0, 0).unwrap();
        assert!(limiter.consume(1000, TokenType::Bytes));
        // Short of budget: the limiter blocks for its refill interval.
        assert!(!limiter.consume(1000, TokenType::Bytes));
        assert!(limiter.is_blocked());

        limiter.retune(None, None);
        // The armed timer still holds the limiter until it fires.
        assert!(limiter.is_blocked());
        assert!(!limiter.consume(1, TokenType::Bytes));

        thread::sleep(Duration::from_millis(150));
        limiter.event_handler().unwrap();
        assert!(!limiter.is_blocked());
        assert!(limiter.consume(1 << 40, TokenType::Bytes));
    }
}
