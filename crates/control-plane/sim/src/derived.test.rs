//! The run's derived state: its clock is the run's, and where `AGENTRUN_TEST_REDIS_URL` names a
//! server, the Redis beside it answers the same and is left as it was found.

use super::*;
use crate::exec::poll_once;
use crate::workload::{SimConfig, Workload};
use crate::{Report, Simulation};

const URL_VARIABLE: &str = "AGENTRUN_TEST_REDIS_URL";

fn url(test: &str) -> Option<String> {
    let url = std::env::var(URL_VARIABLE).ok();
    if url.is_none() {
        eprintln!("{test}: not run: {URL_VARIABLE} names no Redis server");
    }
    url
}

fn now<T>(call: impl Future<Output = T>) -> T {
    poll_once(call).expect("a call of a run's derived state never waits")
}

fn round(clock: &SimClock, fence: u64, lease_ms: i64) -> QuotaRound {
    QuotaRound {
        fence,
        lease_until_ms: clock.now_i64() + lease_ms,
        margin_ms: 5_000,
        trusted_ms: 60_000,
    }
}

fn ask(ceiling: u64, charges: u64) -> QuotaAsk {
    QuotaAsk {
        ceiling,
        charges,
        returned: 0,
    }
}

fn pass(clock: &SimClock, ms: u64) {
    clock.advance_to(clock.now().plus(ms));
}

/// What a counter goes through, by the run's clock.
fn a_life(derived: &SimDerived, clock: &SimClock) {
    let key = format!("{}:quota:t", derived.prefix());
    let full = |ceiling| now(derived.quota_acquire(&key, ask(ceiling, 1))).unwrap();
    assert_eq!(full(2), QuotaAnswer::Charged(1));
    assert_eq!(full(2), QuotaAnswer::Charged(2));
    assert_eq!(full(2), QuotaAnswer::Full);
    // Nobody counted it in time.
    pass(clock, 61_000);
    assert_eq!(full(2), QuotaAnswer::Uncounted);
    // A reconcile is believed for a minute.
    let counts = [(key.clone(), 1)];
    assert!(now(derived.quota_overwrite(&counts, round(clock, 7, 15_000))).unwrap());
    assert_eq!(full(2), QuotaAnswer::Charged(2));
    assert_eq!(full(2), QuotaAnswer::Full);
    pass(clock, 59_000);
    assert_eq!(full(2), QuotaAnswer::Full);
    pass(clock, 2_000);
    assert_eq!(full(2), QuotaAnswer::Uncounted);
    // Too near the end of the tenure, and by an older one.
    assert!(!now(derived.quota_overwrite(&counts, round(clock, 7, 4_000))).unwrap());
    assert!(!now(derived.quota_overwrite(&counts, round(clock, 6, 15_000))).unwrap());
    assert_eq!(derived.quota_used(&key), 2);
    assert_eq!(now(derived.quota_return(&key, 5)).unwrap(), 0);
    assert_eq!(derived.quota_used(&key), 0);
}

#[test]
fn a_counters_trust_ends_by_the_runs_clock() {
    let clock = SimClock::new();
    a_life(&SimDerived::new(clock.clone()), &clock);
}

#[test]
fn an_outage_fails_every_call_until_it_ends() {
    let derived = SimDerived::new(SimClock::new());
    let key = format!("{}:quota:t", derived.prefix());
    derived.set_outage(true);
    assert!(now(derived.quota_acquire(&key, ask(1, 1))).is_err());
    derived.set_outage(false);
    assert!(now(derived.quota_acquire(&key, ask(1, 1))).is_ok());
    derived.lose();
    assert_eq!(derived.quota_used(&key), 0);
}

fn keys(url: &str, pattern: &str) -> Vec<String> {
    let mut conn = redis::Client::open(url).unwrap().get_connection().unwrap();
    redis::cmd("KEYS").arg(pattern).query(&mut conn).unwrap()
}

#[test]
fn redis_goes_through_the_same_life_and_keeps_nothing_of_it() {
    let Some(url) = url("redis_goes_through_the_same_life") else {
        return;
    };
    let clock = SimClock::new();
    let derived = SimDerived::beside(clock.clone(), &url).unwrap();
    let mine = format!("{}:*", derived.prefix());
    // Another user of the database, whose key the run must not lose.
    let other = format!("another-{}", derived.prefix());
    let mut conn = redis::Client::open(url.as_str())
        .unwrap()
        .get_connection()
        .unwrap();
    let _: () = redis::cmd("SET")
        .arg(&other)
        .arg(1)
        .query(&mut conn)
        .unwrap();
    a_life(&derived, &clock);
    assert_eq!(derived.take_differences(), Vec::<String>::new());
    assert_eq!(keys(&url, &mine).len(), 1);
    drop(derived);
    assert_eq!(keys(&url, &mine), Vec::<String>::new());
    assert_eq!(keys(&url, &other), vec![other.clone()]);
    let _: () = redis::cmd("DEL").arg(&other).query(&mut conn).unwrap();
}

#[test]
fn a_redis_that_holds_something_else_is_found() {
    let Some(url) = url("a_redis_that_holds_something_else_is_found") else {
        return;
    };
    let derived = SimDerived::beside(SimClock::new(), &url).unwrap();
    let key = format!("{}:quota:t", derived.prefix());
    now(derived.quota_acquire(&key, ask(9, 1))).unwrap();
    assert_eq!(derived.take_differences(), Vec::<String>::new());
    let mut conn = redis::Client::open(url).unwrap().get_connection().unwrap();
    let _: i64 = redis::cmd("HINCRBY")
        .arg(&key)
        .arg("used")
        .arg(1)
        .query(&mut conn)
        .unwrap();
    now(derived.quota_acquire(&key, ask(9, 1))).unwrap();
    let found = derived.take_differences().join("\n");
    assert!(
        found.contains("Charged(2)") && found.contains("Charged(3)"),
        "{found}"
    );
}

fn run(workload: Workload, redis_url: Option<String>) -> Report {
    let mut config = SimConfig::of(workload, 3);
    config.load = Duration::from_secs(20);
    config.settle = Duration::from_secs(60);
    config.check_every_step = false;
    config.servers.redis_url = redis_url;
    Simulation::new(config).unwrap().run().unwrap()
}

#[test]
fn a_run_beside_redis_is_the_run_without_it() {
    let Some(url) = url("a_run_beside_redis_is_the_run_without_it") else {
        return;
    };
    for workload in [Workload::Quota, Workload::Deadline] {
        let (alone, beside) = (run(workload, None), run(workload, Some(url.clone())));
        assert!(beside.passed(), "{beside}");
        assert_eq!(alone.digest, beside.digest);
    }
}
