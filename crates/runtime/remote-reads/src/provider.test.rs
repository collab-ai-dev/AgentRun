use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use tokio::time::Instant;

use super::*;

fn key(n: u8) -> ProviderKey {
    ProviderKey {
        endpoint: format!("{n:064x}"),
        instance: format!("node{n}/i"),
    }
}

#[test]
fn splitmix64_matches_its_reference_sequence() {
    let mut rng = SplitMix64::new(0);
    assert_eq!(rng.next_u64(), 0xe220_a839_7b1d_cdaf);
    assert_eq!(rng.next_u64(), 0x6e78_9e6a_a1b9_65f4);
    assert_eq!(rng.next_u64(), 0x06c4_5d18_8009_454f);
}

#[test]
fn cost_grows_with_bytes_in_flight_and_latency_and_falls_with_weight() {
    let now = Instant::now();
    let a = Arc::new(ProviderRecord::new(key(1), 1));
    // Unknown latency is neutral: 1 ms.
    assert_eq!(a.cost(), 1000.0);
    let read = a.start(64 << 10, now).unwrap();
    assert_eq!(a.cost(), 2000.0);
    a.finish(
        read,
        ProviderOutcome::Served { granted: Some(8) },
        now + Duration::from_millis(4),
    );
    assert_eq!(a.latency_us(), Some(4000));
    assert_eq!(a.cost(), 4000.0);
    // The average moves an eighth of the way to each new sample.
    let read = a.start(1, now).unwrap();
    a.finish(
        read,
        ProviderOutcome::Served { granted: Some(8) },
        now + Duration::from_millis(12),
    );
    assert_eq!(a.latency_us(), Some(4000 - 500 + 1500));
    a.set_weight(5);
    assert_eq!(a.cost(), 1000.0);
    // A latency under 1 ms counts as 1 ms.
    let fast = Arc::new(ProviderRecord::new(key(2), 1));
    let read = fast.start(0, now).unwrap();
    fast.finish(
        read,
        ProviderOutcome::Served { granted: Some(8) },
        now + Duration::from_micros(10),
    );
    assert_eq!(fast.cost(), 1000.0);
}

#[test]
fn a_failure_cools_down_doubling_to_thirty_seconds() {
    let t0 = Instant::now();
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let mut at = t0;
    for expected in [1u64, 2, 4, 8, 16, 30, 30] {
        let read = record.start(1, at).unwrap();
        record.finish(read, ProviderOutcome::Failed, at);
        assert!(!record.available(
            false,
            at + Duration::from_secs(expected) - Duration::from_millis(1)
        ));
        assert!(record.available(false, at + Duration::from_secs(expected)));
        at += Duration::from_secs(expected);
    }
    // A success resets the failures.
    let read = record.start(1, at).unwrap();
    record.finish(read, ProviderOutcome::Served { granted: Some(8) }, at);
    let read = record.start(1, at).unwrap();
    record.finish(read, ProviderOutcome::Failed, at);
    assert!(record.available(false, at + Duration::from_secs(1)));
    // What fails together is one failure.
    let at = at + Duration::from_secs(1);
    let burst: Vec<_> = (0..8).map(|_| record.start(1, at).unwrap()).collect();
    for read in burst {
        record.finish(read, ProviderOutcome::Failed, at);
    }
    assert!(!record.available(false, at + Duration::from_millis(1_999)));
    assert!(record.available(false, at + Duration::from_secs(2)));
}

/// A provider that never answers first loses its place in guests' races, for longer each time, and
/// keeps its place in every other read; any answer of it ends that.
#[test]
fn a_provider_that_is_always_outrun_is_asked_behind_the_others() {
    let mut at = Instant::now();
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    for _ in 1..OUTRUN_AFTER {
        record.outran(at);
        assert!(!record.is_outrun(at));
    }
    for expected in [1u64, 2, 4, 8, 16, 30, 30] {
        // Those that were under way together count once.
        for _ in 0..5 {
            record.outran(at);
        }
        let end = at + Duration::from_secs(expected);
        assert!(record.is_outrun(end - Duration::from_millis(1)));
        assert!(!record.is_outrun(end));
        assert!(record.available(true, at) && record.available(false, at));
        assert!(!record.cooled(at));
        at = end;
    }
    record.outran(at);
    assert!(record.is_outrun(at));
    let read = record.start(1, at).unwrap();
    record.finish(read, ProviderOutcome::Served { granted: Some(8) }, at);
    assert!(!record.is_outrun(at));
    record.outran(at);
    assert!(!record.is_outrun(at));
}

#[test]
fn busy_passes_over_for_a_hundred_milliseconds_and_background_busy_only_for_background() {
    let t0 = Instant::now();
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let read = record.start(1, t0).unwrap();
    record.finish(
        read,
        ProviderOutcome::Busy {
            background: true,
            granted: Some(8),
        },
        t0,
    );
    assert!(record.available(false, t0));
    assert!(!record.available(true, t0 + Duration::from_millis(99)));
    assert!(record.available(true, t0 + Duration::from_millis(100)));
    let read = record.start(1, t0).unwrap();
    record.finish(
        read,
        ProviderOutcome::Busy {
            background: false,
            granted: Some(8),
        },
        t0,
    );
    assert!(!record.available(false, t0 + Duration::from_millis(50)));
    assert!(record.available(false, t0 + BUSY_PASS));
}

#[test]
fn reads_in_flight_stop_at_the_grant_without_a_round_trip() {
    let now = Instant::now();
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let mut held: Vec<_> = (0..8).map(|_| record.start(1, now).unwrap()).collect();
    assert!(record.start(1, now).is_none(), "8 before the first answer");
    let first = held.pop().unwrap();
    record.finish(first, ProviderOutcome::Served { granted: Some(2) }, now);
    // Seven still in flight, past the grant of 2.
    assert!(record.start(1, now).is_none());
    held.truncate(1);
    assert!(record.start(1, now).is_some());
    // A dropped read gives its place back.
    drop(held);
}

#[test]
fn the_choice_takes_the_cheaper_of_two_draws() {
    let now = Instant::now();
    let providers = Providers::new();
    let cheap = providers.record(&key(1), 10);
    let dear = providers.record(&key(2), 1);
    assert!(Arc::ptr_eq(&cheap, &providers.record(&key(1), 99)));
    let candidates = vec![Arc::clone(&dear), Arc::clone(&cheap)];
    let mut choice = ProviderChoice::new(7);
    for _ in 0..20 {
        assert_eq!(choice.choose(&candidates, false, now), Some(1));
    }
    // With many candidates the dearest is never chosen.
    let many: Vec<_> = (0..10)
        .map(|n| providers.record(&key(10 + n), u32::from(n) + 1))
        .collect();
    for _ in 0..200 {
        assert_ne!(choice.choose(&many, false, now), Some(0));
    }
    // An unavailable provider is never chosen; none available answers none.
    let read = cheap.start(1, now).unwrap();
    cheap.finish(read, ProviderOutcome::Failed, now);
    assert_eq!(choice.choose(&candidates, false, now), Some(0));
    let read = dear.start(1, now).unwrap();
    dear.finish(read, ProviderOutcome::Failed, now);
    assert_eq!(choice.choose(&candidates, false, now), None);
    assert!(choice.order(&candidates, false, now).is_empty());
}

#[test]
fn bytes_in_flight_spread_two_readers_over_equal_providers() {
    let now = Instant::now();
    let providers = Providers::new();
    let candidates: Vec<_> = (0..2).map(|n| providers.record(&key(n), 1)).collect();
    let mut first = ProviderChoice::new(1);
    let pick = first.choose(&candidates, false, now).unwrap();
    let _read = candidates[pick].start(4 << 20, now).unwrap();
    let mut second = ProviderChoice::new(2);
    assert_eq!(second.choose(&candidates, false, now), Some(1 - pick));
    let order = second.order(&candidates, false, now);
    assert_eq!(order, vec![1 - pick, pick]);
}

/// An end that no wait of these tests reaches.
fn far() -> Instant {
    Instant::now() + Duration::from_secs(60)
}

/// An answer that states no grant leaves the last one; a provider that grants nothing is asked by
/// one read at a time, whose answer says when it grants again.
#[test]
fn a_grant_stands_until_the_next_one_and_one_of_nothing_is_probed() {
    let now = Instant::now();
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let answered = |granted, most: usize| {
        let read = record.start(1, now).unwrap();
        record.finish(read, ProviderOutcome::Served { granted }, now);
        let held: Vec<_> = (0..most).map(|_| record.start(1, now)).collect();
        assert!(held.iter().all(Option::is_some), "{granted:?}");
        assert!(record.start(1, now).is_none(), "{granted:?}");
    };
    answered(None, 8);
    answered(Some(32), 32);
    answered(None, 32);
    answered(Some(0), 1);
    answered(Some(4), 4);
}

const SERVED: ProviderOutcome = ProviderOutcome::Served {
    granted: Some(INITIAL_CONCURRENCY),
};

#[tokio::test(start_paused = true)]
async fn a_background_read_waits_for_a_place_at_the_provider_it_leads_with() {
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let asked = Instant::now();
    let mut held: Vec<_> = (0..INITIAL_CONCURRENCY)
        .map(|_| record.start(1, asked).unwrap())
        .collect();
    assert!(record.start(1, asked).is_none());

    let waiting = tokio::spawn({
        let record = Arc::clone(&record);
        async move { record.start_waiting(1, far()).await }
    });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!waiting.is_finished());
    record.finish(held.pop().unwrap(), SERVED, Instant::now());
    let read = waiting.await.unwrap();
    assert!(read.is_some());
    assert_eq!(asked.elapsed(), Duration::from_millis(20));

    // A read that is dropped gives its place back too.
    drop(read);
    assert!(record.start_waiting(1, Instant::now()).await.is_some());

    // A provider that failed is not waited for.
    record.finish(held.pop().unwrap(), ProviderOutcome::Failed, Instant::now());
    let asked = Instant::now();
    assert!(record.start_waiting(1, far()).await.is_none());
    assert_eq!(asked.elapsed(), Duration::ZERO);
}

#[tokio::test(start_paused = true)]
async fn a_wait_lasts_while_the_provider_serves_and_a_second_at_most() {
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let wait = |record: &Arc<ProviderRecord>, end: Instant| {
        let record = Arc::clone(record);
        async move {
            let asked = Instant::now();
            assert!(record.start_waiting(1, end).await.is_none());
            asked.elapsed()
        }
    };
    // Each place that comes free is taken at once by a read that waits on nothing.
    let mut held: Vec<_> = (0..INITIAL_CONCURRENCY)
        .map(|_| record.start(1, Instant::now()).unwrap())
        .collect();
    assert_eq!(wait(&record, far()).await, PLACE_WAIT);
    let soon = Duration::from_millis(30);
    assert_eq!(wait(&record, Instant::now() + soon).await, soon);

    let mut serve = |record: &Arc<ProviderRecord>| {
        record.finish(held.remove(0), SERVED, Instant::now());
        held.push(record.start(1, Instant::now()).unwrap());
    };
    let waiting = tokio::spawn(wait(&record, far()));
    tokio::time::sleep(Duration::from_millis(200)).await;
    serve(&record);
    assert_eq!(
        waiting.await.unwrap(),
        Duration::from_millis(200) + PLACE_WAIT
    );
    let waiting = tokio::spawn(wait(&record, far()));
    for _ in 0..9 {
        tokio::time::sleep(Duration::from_millis(150)).await;
        serve(&record);
    }
    assert_eq!(waiting.await.unwrap(), MAX_PLACE_WAIT);
}

#[tokio::test(start_paused = true)]
async fn waiting_reads_hold_no_more_than_a_busy_provider_admitted() {
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let mut held: Vec<_> = (0..4)
        .map(|_| record.start(1, Instant::now()).unwrap())
        .collect();
    let busy = ProviderOutcome::Busy {
        background: true,
        granted: Some(32),
    };
    // Two of the four were too many: two are what it took.
    record.finish(held.pop().unwrap(), busy, Instant::now());
    record.finish(held.pop().unwrap(), busy, Instant::now());
    let asked = Instant::now();
    assert!(record.start_waiting(1, far()).await.is_none());
    assert_eq!(asked.elapsed(), PLACE_WAIT);
    // A read something waits on is not held to it.
    drop(record.start(1, Instant::now()).unwrap());

    // One read served makes room for its successor and one more.
    let served = ProviderOutcome::Served { granted: Some(32) };
    record.finish(held.pop().unwrap(), served, Instant::now());
    let first = record.start_waiting(1, far()).await;
    let second = record.start_waiting(1, far()).await;
    assert!(first.is_some() && second.is_some());
    assert!(record.start_waiting(1, far()).await.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_waiting_read_starts_once_the_busy_pass_is_over() {
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let read = record.start(1, Instant::now()).unwrap();
    let busy = ProviderOutcome::Busy {
        background: true,
        granted: Some(32),
    };
    record.finish(read, busy, Instant::now());
    let asked = Instant::now();
    assert!(record.start_waiting(1, far()).await.is_some());
    assert_eq!(asked.elapsed(), BUSY_PASS);
}

#[test]
fn a_provider_that_lacks_an_object_is_not_asked_for_it_and_serves_its_others() {
    let now = Instant::now();
    let providers = Providers::new();
    let record = providers.record(&key(1), 1);
    let name = |n: u8| ObjectName::Content(agentrun_identity::ObjectDigest::of_bytes(&[n]));
    let lacks = |n: u8, at: Instant| {
        let read = record.start(1, at).unwrap();
        record.finish(read, ProviderOutcome::Lacks(name(n)), at);
    };
    for _ in 0..5 {
        lacks(1, now);
    }
    assert!(record.lacks(&name(1), now));
    assert!(!record.lacks(&name(2), now));
    assert!(record.available(false, now), "nothing is held against it");
    assert!(!record.lacks(&name(1), now + LACKS_FOR));

    // It remembers so many, the newest.
    for n in 0..=u8::try_from(LACKS_MOST).unwrap() {
        lacks(n, now);
    }
    assert!(!record.lacks(&name(0), now));
    assert!(record.lacks(&name(1), now));
}

#[test]
fn a_provider_nobody_asks_is_forgotten_and_one_in_use_is_not() {
    let start = Instant::now();
    let providers = Providers::new();
    for n in 0..200 {
        providers.record(&key(n), 1);
    }
    let held = providers.record(&key(0), 1);
    let read = providers.record(&key(1), 1);
    let half = start + FORGOTTEN_AFTER / 2;
    let one = read.start(1, half).unwrap();
    read.finish(one, ProviderOutcome::Failed, half);
    drop(read);
    providers.expire(start + FORGOTTEN_AFTER + Duration::from_secs(1));
    assert_eq!(providers.records.lock().len(), 2);
    assert!(Arc::ptr_eq(&held, &providers.record(&key(0), 1)));
}

/// One damaged object may be that object's fault; a second one is the peer's.
#[tokio::test(start_paused = true)]
async fn a_peer_that_serves_two_objects_damaged_is_passed_over_for_all() {
    let name = |n: u8| ObjectName::Content(agentrun_identity::ObjectDigest::from_bytes([n; 32]));
    let record = Arc::new(ProviderRecord::new(key(1), 1));
    let now = Instant::now();
    record.damaged(name(1), now);
    record.damaged(name(1), now);
    assert!(record.lacks(&name(1), now + DAMAGED_FOR / 2));
    assert!(!record.lacks(&name(1), now + DAMAGED_FOR));
    assert!(!record.lacks(&name(2), now));
    assert!(record.available(false, now));
    record.damaged(name(2), now);
    assert!(!record.available(false, now) && record.cooled(now));
    // A read that ends well takes nothing of it back.
    let read = record.start(1, now).unwrap();
    record.finish(read, ProviderOutcome::Served { granted: None }, now);
    assert!(!record.available(false, now));
    assert!(record.available(false, now + DISTRUSTED_FOR));
    // Two damaged objects long apart are not two within the time.
    let later = now + DISTRUSTED_FOR;
    record.damaged(name(3), later);
    assert!(record.available(false, later));
}

/// A provider that filled up since its first hint is no more preferred than its last one says.
#[test]
fn each_hint_states_the_headroom_anew() {
    let providers = Providers::new();
    let key = key(7);
    let record = providers.record(&key, 100);
    let roomy = record.cost();
    assert!(Arc::ptr_eq(&record, &providers.record(&key, 1)));
    assert!((record.cost() / roomy - 100.0).abs() < 1e-6);
}
