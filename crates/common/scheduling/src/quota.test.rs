use super::*;

#[test]
fn an_off_quota_admits_everything() {
    let off = ApproximateQuota::default();
    assert_eq!(off.mode, QuotaMode::Off);
    assert_eq!(off.acquire(u64::MAX), QuotaDecision::Admit);
    assert_eq!(off.unavailable(), QuotaDecision::Admit);
}

#[test]
fn an_acquire_is_bounded_by_limit_and_margin() {
    let quota = ApproximateQuota {
        mode: QuotaMode::Approx,
        limit: 10,
        margin: 2,
        degrade: RedisDegrade::LocalRateLimit,
    };
    assert_eq!(quota.bound(), 12);
    assert_eq!(quota.acquire(0), QuotaDecision::Admit);
    assert_eq!(quota.acquire(11), QuotaDecision::Admit);
    assert_eq!(quota.acquire(12), QuotaDecision::Exceeded);
    let zero = ApproximateQuota {
        limit: 0,
        margin: 0,
        ..quota
    };
    assert_eq!(zero.acquire(0), QuotaDecision::Exceeded);
    let huge = ApproximateQuota {
        limit: u64::MAX,
        margin: 5,
        ..quota
    };
    assert_eq!(huge.bound(), u64::MAX);
}

#[test]
fn an_unavailable_counter_follows_the_degradation() {
    let local = ApproximateQuota {
        mode: QuotaMode::Approx,
        limit: 10,
        margin: 0,
        degrade: RedisDegrade::LocalRateLimit,
    };
    assert_eq!(local.unavailable(), QuotaDecision::LocalRateLimit);
    let closed = ApproximateQuota {
        degrade: RedisDegrade::FailClosed,
        ..local
    };
    assert_eq!(closed.unavailable(), QuotaDecision::Unavailable);
    assert_eq!(
        serde_json::to_string(&RedisDegrade::LocalRateLimit).unwrap(),
        "\"local_rate_limit\""
    );
    assert_eq!(
        serde_json::from_str::<QuotaMode>("\"approx\"").unwrap(),
        QuotaMode::Approx
    );
}

#[test]
fn a_token_bucket_refills_at_its_rate_up_to_its_burst() {
    let mut bucket = TokenBucket::new(10, 2, UnixMs(0));
    assert!(bucket.try_take(UnixMs(0)));
    assert!(bucket.try_take(UnixMs(0)));
    assert!(!bucket.try_take(UnixMs(0)));
    // 10 a second: one token every 100 ms.
    assert!(!bucket.try_take(UnixMs(99)));
    assert!(bucket.try_take(UnixMs(100)));
    assert_eq!(bucket.available(UnixMs(10_000)), 2);
    // An instant before the last refill adds nothing.
    let mut bucket = TokenBucket::new(1, 1, UnixMs(5_000));
    assert!(bucket.try_take(UnixMs(5_000)));
    assert!(!bucket.try_take(UnixMs(1_000)));
    assert!(bucket.try_take(UnixMs(6_000)));
}
