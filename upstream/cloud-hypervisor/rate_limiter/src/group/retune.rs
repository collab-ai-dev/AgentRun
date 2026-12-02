// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A group's buckets replaced while its handles run.

use super::RateLimiterGroup;
use crate::TokenBucket;

impl RateLimiterGroup {
    /// Replaces the group's buckets, each starting full, for every handle at
    /// once; `None` limits nothing of that kind. The group's limiter is
    /// shared under its lock, so the handles may be consuming meanwhile on
    /// their own threads.
    pub fn retune(&self, bandwidth: Option<TokenBucket>, ops: Option<TokenBucket>) {
        self.inner.rate_limiter.retune(bandwidth, ops);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;

    use crate::group::RateLimiterGroup;
    use crate::{TokenBucket, TokenType};

    #[test]
    fn every_handle_sees_the_new_buckets() {
        let group = RateLimiterGroup::new("test", TokenBucket::new(10, 0, 1000), None).unwrap();
        let first = group.new_handle().unwrap();
        let second = group.new_handle().unwrap();
        assert!(first.consume(10, TokenType::Bytes));

        group.retune(TokenBucket::new(1000, 0, 1000), None);
        assert!(second.consume(600, TokenType::Bytes));
        assert!(first.consume(400, TokenType::Bytes));

        group.retune(None, None);
        assert!(first.consume(1 << 40, TokenType::Bytes));
        assert!(second.consume(1 << 40, TokenType::Bytes));
    }

    #[test]
    fn a_retune_is_safe_while_handles_consume() {
        let group = Arc::new(RateLimiterGroup::new("test", None, None).unwrap());
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let handle = group.new_handle().unwrap();
                thread::spawn(move || {
                    for _ in 0..10_000 {
                        // A free limiter admits; a limited one may block, so
                        // only the call itself is exercised.
                        handle.consume(1, TokenType::Ops);
                    }
                })
            })
            .collect();
        for i in 0..1000 {
            if i % 2 == 0 {
                group.retune(None, TokenBucket::new(1 << 30, 0, 1000));
            } else {
                group.retune(None, None);
            }
        }
        for worker in workers {
            worker.join().unwrap();
        }
        group.retune(None, None);
        let handle = group.new_handle().unwrap();
        assert!(!handle.is_blocked());
    }
}
