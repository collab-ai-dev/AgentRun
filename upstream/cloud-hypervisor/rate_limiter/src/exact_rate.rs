// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A plain bucket gives its rate, whatever the pace of its requests: no
//! fraction of a token is lost between two calls, and an idle time fills it
//! once.

use std::time::Duration;

use crate::{BucketReduction, TokenBucket};

fn takes(bucket: &mut TokenBucket, tokens: u64) -> bool {
    bucket.reduce(tokens) == BucketReduction::Success
}

/// Lets `time` pass for `bucket`.
fn pass(bucket: &mut TokenBucket, time: Duration) {
    bucket.last_update -= time;
}

#[test]
fn an_operation_limit_loses_no_fraction() {
    // 1,000 operations a second, asked for faster than that by 1.1, 1.5, 2
    // and 10 times.
    for pace in [909u64, 667, 500, 100] {
        let mut bucket = TokenBucket::new(1000, 0, 1000).unwrap();
        let mut taken = 0u64;
        for _ in 0..10_000_000 / pace {
            taken += u64::from(takes(&mut bucket, 1));
            pass(&mut bucket, Duration::from_micros(pace));
        }
        // Ten seconds of the rate and the full bucket it began with, or all
        // that was asked for. The calls themselves take some time too.
        let given = (10_000 + 1000).min(10_000_000 / pace);
        assert!(
            taken + given / 100 >= given && taken <= given + given / 20,
            "{taken} of {given} operations, one each {pace} us"
        );
    }
}

#[test]
fn an_idle_time_fills_a_bucket_once() {
    let mut bucket = TokenBucket::new(1 << 40, 0, 1 << 40).unwrap();
    pass(&mut bucket, Duration::from_secs(30));
    assert!(takes(&mut bucket, 1 << 39));
    assert!(takes(&mut bucket, 1 << 39));
    assert!(!takes(&mut bucket, 1 << 30));
}
