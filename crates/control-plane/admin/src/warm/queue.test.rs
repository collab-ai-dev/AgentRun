use proptest::prelude::*;

use super::*;

fn drain(queue: &mut Queue<u32>, turns: &mut Turns) -> Vec<(String, Stage, u32)> {
    let mut out = Vec::new();
    while let Some((tenant, stage, call)) = queue.take(turns) {
        out.push((tenant.to_string(), stage, call));
    }
    out
}

#[test]
fn a_lone_tenant_takes_every_place_and_two_share_them() {
    let mut turns = Turns::default();
    let mut queue = Queue::new(8, 2);
    for call in 0..20 {
        queue.push("a", Stage::Create, call);
    }
    assert_eq!(drain(&mut queue, &mut turns).len(), 8);
    queue.push("b", Stage::Create, 100);
    queue.ended("a", Stage::Create);
    let next = drain(&mut queue, &mut turns);
    assert_eq!(next, [("b".to_owned(), Stage::Create, 100)], "its turn");
}

#[test]
fn a_tenant_with_slow_calls_does_not_gather_the_places() {
    let mut turns = Turns::default();
    let mut queue = Queue::new(8, 2);
    for call in 0..100 {
        queue.push("slow", Stage::Create, call);
        queue.push("quick", Stage::Create, call);
    }
    let first = drain(&mut queue, &mut turns);
    assert_eq!(first.iter().filter(|(t, _, _)| t == "slow").count(), 4);
    // Those of one tenant alone end: the other keeps its share.
    for _ in 0..20 {
        queue.ended("quick", Stage::Create);
        let next = drain(&mut queue, &mut turns);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].0, "quick");
    }
}

#[test]
fn a_tenants_creates_wait_for_its_own_lists_and_kills_alone() {
    let mut turns = Turns::default();
    let mut queue = Queue::new(8, 2);
    queue.push("a", Stage::Create, 3);
    queue.push("a", Stage::List, 1);
    queue.push("b", Stage::Create, 4);
    let first = drain(&mut queue, &mut turns);
    let of = |t: &str, stage, call| (t.to_owned(), stage, call);
    assert_eq!(first, [of("a", Stage::List, 1), of("b", Stage::Create, 4)]);
    // The list names what goes, and its place is given back.
    queue.push("a", Stage::Kill, 2);
    queue.ended("a", Stage::List);
    assert_eq!(drain(&mut queue, &mut turns), [of("a", Stage::Kill, 2)]);
    queue.ended("a", Stage::Kill);
    assert_eq!(drain(&mut queue, &mut turns), [of("a", Stage::Create, 3)]);
}

#[test]
fn lists_take_two_places_and_leave_the_rest() {
    let mut turns = Turns::default();
    let mut queue = Queue::new(8, 2);
    for tenant in 0..500 {
        queue.push(&format!("t{tenant:03}"), Stage::List, tenant);
    }
    for create in 0..10 {
        queue.push("z", Stage::Create, 1_000 + create);
    }
    let first = drain(&mut queue, &mut turns);
    let lists = first.iter().filter(|(_, stage, _)| *stage == Stage::List);
    assert_eq!((lists.count(), first.len()), (2, 8), "six creates beside");
}

proptest! {
    /// Whatever the order in which the calls end: each goes out once, and the lists keep to their
    /// places.
    #[test]
    fn each_call_goes_out_once_in_whatever_order_they_end(
        calls in prop::collection::vec((0..4u32, any::<bool>()), 0..60),
        ends in prop::collection::vec(any::<prop::sample::Index>(), 60),
    ) {
        let mut turns = Turns::default();
        let mut queue = Queue::new(8, 2);
        for (call, (tenant, is_list)) in (0..).zip(&calls) {
            let stage = if *is_list { Stage::List } else { Stage::Create };
            queue.push(&format!("t{tenant}"), stage, call);
        }
        let mut running: Vec<(String, Stage, u32)> = Vec::new();
        let mut sent = Vec::new();
        for end in ends {
            for call in drain(&mut queue, &mut turns) {
                sent.push(call.2);
                running.push(call);
            }
            let lists = running.iter().filter(|(_, stage, _)| *stage == Stage::List);
            prop_assert!(running.len() <= 8 && lists.count() <= 2);
            if running.is_empty() {
                break;
            }
            let (tenant, stage, _) = running.swap_remove(end.index(running.len()));
            queue.ended(&tenant, stage);
        }
        sent.sort();
        prop_assert_eq!(sent, (0..u32::try_from(calls.len()).unwrap()).collect::<Vec<_>>());
    }
}

#[test]
fn a_refusal_drops_what_waits_and_an_idle_lane_goes() {
    let mut turns = Turns::default();
    let mut queue = Queue::new(1, 1);
    for call in 0..10 {
        queue.push("a", Stage::Create, call);
    }
    assert_eq!(drain(&mut queue, &mut turns).len(), 1);
    queue.drop_queued("a", Stage::Create, |call| *call != 7);
    queue.ended("a", Stage::Create);
    assert_eq!(drain(&mut queue, &mut turns)[0].2, 7);
    queue.ended("a", Stage::Create);
    assert!(queue.lanes.is_empty());
}

#[test]
fn the_next_round_goes_on_behind_the_tenant_served_last() {
    let mut turns = Turns::default();
    let mut seen = Vec::new();
    for _ in 0..3 {
        // Each round is cut after one call.
        let mut queue = Queue::new(1, 1);
        for tenant in ["a", "b", "c"] {
            queue.push(tenant, Stage::Create, 0);
        }
        seen.extend(drain(&mut queue, &mut turns).into_iter().map(|(t, _, _)| t));
    }
    assert_eq!(seen, ["a", "b", "c"]);
}
