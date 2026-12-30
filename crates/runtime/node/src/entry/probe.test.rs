use super::*;
use crate::engine::Access;
use crate::testing::FakeNode;

const PERIOD: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(1);

#[test]
fn a_pace_asks_each_member_once_in_a_period_and_never_all_at_once() {
    for population in [0, 1, 4, 59, 60, 61, 4_096] {
        let mut pace = Pace::default();
        let mut asked = 0;
        let mut most = 0;
        for _ in 0..PERIOD.as_secs() {
            let due = pace.due(population, TICK, PERIOD);
            pace.asked(due, PERIOD);
            asked += due;
            most = most.max(due);
        }
        assert_eq!(asked, population, "{population} guests in one period");
        assert!(most <= population.div_ceil(60), "{population}: {most}");
    }
}

#[test]
fn a_round_that_asked_fewer_owes_the_rest_but_no_guest_twice() {
    let mut pace = Pace::default();
    let first = pace.due(120, TICK, PERIOD);
    assert_eq!(first, 2);
    pace.asked(1, PERIOD);
    assert_eq!(pace.due(120, TICK, PERIOD), 3);
    // Two periods with nobody asked: what is owed is one question each.
    for _ in 0..120 {
        pace.due(120, TICK, PERIOD);
    }
    assert_eq!(pace.due(120, TICK, PERIOD), 120);
    // A population that shrank owes for those left.
    assert_eq!(pace.due(10, TICK, PERIOD), 10);
}

#[test]
fn the_longest_unasked_guest_is_asked_first() {
    let node = FakeNode::new();
    let engine = node.engine();
    let guests: std::collections::BTreeSet<_> = (0..3).map(|_| node.create()).collect();
    let mut asked = std::collections::BTreeSet::new();
    for _ in 0..3 {
        let next = engine.agents_to_ask(1);
        assert_eq!(engine.probe_agents(1), 1);
        asked.insert(next[0].sandbox_id);
    }
    assert_eq!(
        asked, guests,
        "each was asked once before one was asked again"
    );
}

#[test]
fn a_guest_that_is_held_is_not_asked_and_its_silence_is_no_miss() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    let backend = engine.get(id).unwrap().backend_id().unwrap();
    let target = engine.agents_to_ask(1).remove(0);
    let held = engine.core.lock(id, Access::Mutate).unwrap();
    assert_eq!(engine.probe_agents(16), 0, "a capture may hold it still");
    // One that was asked just before says nothing either while it is held.
    node.host.set_silent(backend, true);
    engine.core.probes.lock().entry(id).or_default().asking = true;
    note_agent(&engine.core, &target, false);
    assert_eq!(engine.probe_state(&id).misses, 0);
    drop(held);
    assert_eq!(engine.probe_agents(16), 1);
    assert_eq!(engine.probe_state(&id).misses, 1);
}

#[test]
fn a_guest_is_silent_since_the_first_check_it_missed() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = node.create();
    let backend = engine.get(id).unwrap().backend_id().unwrap();
    node.host.set_silent(backend, true);
    engine.probe_agents(16);
    let first = engine.core.probes.lock()[&id].first_miss_ms.unwrap();
    std::thread::sleep(Duration::from_millis(5));
    engine.probe_agents(16);
    engine.probe_agents(16);
    assert_eq!(engine.probe_state(&id).unresponsive_since_ms, Some(first));
}

#[test]
fn no_more_agents_are_asked_at_once_than_the_bound() {
    let asked = Arc::new(AtomicUsize::new(0));
    let mut places: Vec<_> = (0..PROBE_CONCURRENCY)
        .map(|_| Asking::enter(&asked).unwrap())
        .collect();
    assert!(Asking::enter(&asked).is_none());
    places.pop();
    assert!(Asking::enter(&asked).is_some());
    drop(places);
    assert_eq!(asked.load(Ordering::Acquire), 0);
}
