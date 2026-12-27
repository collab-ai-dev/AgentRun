use super::*;

#[test]
fn the_flow_budget_refuses_past_its_bound() {
    let budget = WorkerPlaces::new(Counted::Flows, 100, 1).sandbox(2);
    let a = budget.take().unwrap();
    let _b = budget.take().unwrap();
    assert_eq!(budget.take().unwrap_err(), FlowRefusal::SandboxFlows);
    drop(a);
    assert_eq!(budget.taken(), 1);
    assert!(budget.take().is_ok());
}

/// The flows `budget` takes until it is refused, at most `most`.
fn fill(budget: &Arc<SandboxPlaces>, most: usize) -> Vec<Place> {
    std::iter::from_fn(|| budget.take().ok())
        .take(most)
        .collect()
}

#[test]
fn greedy_sandboxes_leave_every_other_its_part() {
    let worker = WorkerPlaces::new(Counted::Flows, 2_048, 50);
    let budgets: Vec<_> = (0..50).map(|_| worker.sandbox(512)).collect();
    let mut held: Vec<_> = budgets[..3].iter().map(|b| fill(b, 10_000)).collect();
    // Three parts of 20 and the common places, 1,048.
    assert_eq!(held.iter().map(Vec::len).sum::<usize>(), 1_108);
    assert_eq!(budgets[2].take().unwrap_err(), FlowRefusal::WorkerFlows);
    for budget in &budgets[3..] {
        let part = fill(budget, 10_000);
        assert_eq!(part.len(), 20);
        held.push(part);
    }
    assert_eq!(held.iter().map(Vec::len).sum::<usize>(), 2_048);
    drop(held);
    assert_eq!(fill(&budgets[7], 10_000).len(), 512);
}

#[test]
fn a_sandbox_admitted_while_an_earlier_one_ends_gets_its_part_after_it() {
    let worker = WorkerPlaces::new(Counted::Flows, 8, 1);
    let old = worker.sandbox(8);
    let mut ending = fill(&old, 8);
    old.leave();
    drop(old);
    let new = worker.sandbox(8);
    assert_eq!(new.take().unwrap_err(), FlowRefusal::WorkerFlows);
    // One common place came free.
    ending.truncate(7);
    let first = new.take().unwrap();
    drop(ending);
    let more = fill(&new, 8);
    assert_eq!(more.len(), 7);
    assert_eq!(new.take().unwrap_err(), FlowRefusal::SandboxFlows);
    drop((first, more));
    assert_eq!(fill(&new, 100).len(), 8);
}

#[test]
fn places_taken_and_given_back_at_once_never_pass_the_total() {
    use std::sync::atomic::{AtomicU32, Ordering};
    let worker = WorkerPlaces::new(Counted::Flows, 64, 4);
    let budgets: Vec<_> = (0..4).map(|_| worker.sandbox(40)).collect();
    let live = AtomicU32::new(0);
    std::thread::scope(|scope| {
        for thread in 0..8 {
            let (budget, live) = (&budgets[thread % 4], &live);
            scope.spawn(move || {
                for round in 0..5_000 {
                    let held = fill(budget, 1 + (round + thread) % 13);
                    let now = live.fetch_add(held.len() as u32, Ordering::SeqCst);
                    assert!(now + held.len() as u32 <= 64);
                    live.fetch_sub(held.len() as u32, Ordering::SeqCst);
                }
            });
        }
    });
    assert!(budgets.iter().all(|budget| budget.taken() == 0));
    // Nothing leaked: one sandbox takes its part of 8 and the common 32.
    assert_eq!(fill(&budgets[0], 100).len(), 40);
}

/// What a sandbox that is gone still holds counts among the common places: its part is for the
/// next one at once, and the total holds.
#[test]
fn a_sandbox_that_is_gone_leaves_its_part_and_keeps_what_it_holds_in_common() {
    // Two parts of 4, and 8 common places.
    let worker = WorkerPlaces::new(Counted::Tuples, 16, 2);
    let stays = worker.sandbox(16);
    let gone = worker.sandbox(16);
    let cooling = fill(&gone, 6);
    assert_eq!(cooling.iter().filter(|place| place.of_part()).count(), 4);
    gone.leave();
    drop(gone);
    let next = worker.sandbox(16);
    // Two common ones and the four of its part count together: the common places have two left.
    let held = fill(&next, 100);
    assert_eq!(held.len(), 4 + 2);
    assert_eq!(held.iter().filter(|place| place.of_part()).count(), 4);
    assert_eq!(
        fill(&stays, 100).len(),
        4,
        "its part, whoever comes and goes"
    );
    assert_eq!(next.take().unwrap_err(), FlowRefusal::WorkerTuples);
    drop(cooling);
    assert_eq!(fill(&next, 100).len(), 6);
}

/// Where the common places have no room for it, a part comes back as they get room.
#[test]
fn a_part_that_finds_no_room_in_common_comes_back_with_the_next_places() {
    let worker = WorkerPlaces::new(Counted::Tuples, 16, 2);
    let (gone, greedy) = (worker.sandbox(16), worker.sandbox(16));
    let mut cooling = fill(&gone, 4);
    let common = fill(&greedy, 100);
    assert_eq!(common.len(), 4 + 8);
    gone.leave();
    let next = worker.sandbox(16);
    assert_eq!(next.take().unwrap_err(), FlowRefusal::WorkerTuples);
    cooling.pop();
    assert_eq!(next.take().unwrap_err(), FlowRefusal::WorkerTuples);
    // With room there, the next one that is let go takes the rest of the part along.
    drop(common);
    cooling.pop();
    let place = next.take().unwrap();
    assert!(place.of_part());
    // One that is gone takes no part again.
    drop((place, cooling));
    assert!(!gone.take().unwrap().of_part());
}
