use super::*;

const T: Duration = Duration::from_secs(1_000);

fn id(n: u128) -> Uuid {
    Uuid::from_bytes(n.to_be_bytes())
}

fn drain(queue: &mut Queue, now: Duration) -> Vec<Uuid> {
    std::iter::from_fn(|| queue.take(now).map(|(id, _)| id)).collect()
}

#[test]
fn a_new_operation_is_due_at_once_and_a_known_one_keeps_its_time() {
    let mut queue = Queue::default();
    assert!(queue.offer(id(1), PassKind::Fork, "t1"));
    assert!(!queue.offer(id(1), PassKind::Fork, "t1"));
    assert_eq!(queue.take(T), Some((id(1), PassKind::Fork)));
    assert!(!queue.offer(id(1), PassKind::Fork, "t1"), "its pass runs");
    assert_eq!(queue.take(T), None);
    queue.end(id(1), Outcome::Waiting, T, None);
    assert!(!queue.offer(id(1), PassKind::Fork, "t1"));
    assert_eq!(queue.take(T), None);
    assert_eq!(queue.next_due(), Some(T + WAITS[0]));
    assert_eq!(queue.take(T + WAITS[0]), Some((id(1), PassKind::Fork)));
}

/// The waits of one operation whose passes end as `outcomes` say.
fn waits(outcomes: &[Outcome]) -> Vec<Duration> {
    let mut queue = Queue::default();
    queue.offer(id(1), PassKind::ToolkitBuild, "t1");
    let mut now = T;
    let mut waits = Vec::new();
    for outcome in outcomes {
        assert!(queue.take(now).is_some());
        queue.end(id(1), *outcome, now, None);
        let due = queue.next_due().unwrap();
        waits.push(due - now);
        now = due;
    }
    waits
}

#[test]
fn an_operation_waits_longer_the_longer_its_node_works() {
    let s = Duration::from_secs;
    assert_eq!(waits(&[Outcome::Waiting; 6]), [1, 2, 4, 5, 5, 5].map(s));
    // What moved on starts from the first wait again.
    let moved = [Outcome::Waiting, Outcome::Waiting, Outcome::Progress];
    assert_eq!(waits(&moved), [1, 2, 0].map(s));
    let again = [Outcome::Waiting, Outcome::Progress, Outcome::Waiting];
    assert_eq!(waits(&again), [1, 0, 1].map(s));
}

#[test]
fn a_silent_peer_is_asked_ever_less_often_up_to_a_minute_and_a_quarter() {
    let found = waits(&[Outcome::Unanswered; 7]);
    for (wait, base) in found.iter().zip([5, 10, 20, 40, 60, 60, 60]) {
        let base = Duration::from_secs(base);
        assert!((base..base + base / 4).contains(wait), "{found:?}");
    }
    // The first answer ends it.
    let answered = waits(&[Outcome::Unanswered, Outcome::Unanswered, Outcome::Waiting]);
    assert_eq!(answered[2], Duration::from_secs(1));
}

#[test]
fn a_lease_held_elsewhere_and_a_deadline_set_the_time_themselves() {
    let mut queue = Queue::default();
    queue.offer(id(1), PassKind::Fork, "t1");
    let left = Duration::from_secs(13);
    queue.take(T);
    queue.end(id(1), Outcome::Elsewhere(left), T, None);
    assert_eq!(queue.next_due(), Some(T + left));
    let deadline = T + left + Duration::from_secs(2);
    queue.take(T + left);
    queue.end(id(1), Outcome::Unanswered, T + left, Some(deadline));
    assert_eq!(queue.next_due(), Some(deadline));
    // One that passed says nothing of the next pass.
    queue.take(deadline);
    queue.end(id(1), Outcome::Waiting, deadline, Some(T));
    assert_eq!(queue.next_due(), Some(deadline + WAITS[0]));
}

#[test]
fn a_whole_sweep_that_does_not_read_an_operation_forgets_it() {
    let mut queue = Queue::default();
    for n in 1..=3 {
        queue.offer(id(n), PassKind::TemplatePublish, "t1");
    }
    let (first, _) = queue.take(T).unwrap();
    let (second, _) = queue.take(T).unwrap();
    queue.end(second, Outcome::Waiting, T, None);
    queue.swept();
    assert_eq!(queue.len(), 3, "all three were read in this sweep");
    // Nothing is read in the next one: only the operation whose pass runs stays.
    queue.swept();
    assert_eq!(queue.running(), BTreeSet::from([first]));
    assert_eq!(queue.len(), 1);
    assert_eq!(queue.next_due(), None);
    assert_eq!(queue.take(T + Duration::from_secs(60)), None);
    queue.end(first, Outcome::Done, T, None);
    assert!(queue.is_empty());
}

#[test]
fn a_kind_with_a_thousand_operations_holds_back_no_other_kind() {
    let mut queue = Queue::default();
    for n in 1..=1_000 {
        queue.offer(id(n), PassKind::TemplatePublish, "t1");
    }
    queue.offer(id(5_000), PassKind::Fork, "t2");
    let first: Vec<Uuid> = drain(&mut queue, T).into_iter().take(2).collect();
    assert!(first.contains(&id(5_000)), "{first:?}");
    // The publications leave places, so the next fork starts though all of them hang.
    assert_eq!(queue.running().len(), PASSES_MAX - KEPT_FREE + 1);
    queue.offer(id(5_001), PassKind::Fork, "t2");
    assert_eq!(queue.take(T), Some((id(5_001), PassKind::Fork)));
}

#[test]
fn a_tenant_with_a_thousand_builds_holds_back_no_other_tenant() {
    let mut queue = Queue::default();
    for n in 1..=1_000 {
        queue.offer(id(n), PassKind::ToolkitBuild, "busy");
    }
    queue.offer(id(5_000), PassKind::ToolkitBuild, "small");
    let started = drain(&mut queue, T);
    assert!(started[..2].contains(&id(5_000)));
}

#[test]
fn no_more_passes_run_than_the_process_may_run() {
    let mut queue = Queue::default();
    for n in 1..=200 {
        let kind = LANES[(n % 4) as usize];
        queue.offer(id(n), kind, "t1");
    }
    let started = drain(&mut queue, T);
    assert_eq!(started.len(), PASSES_MAX);
    queue.end(started[0], Outcome::Waiting, T, None);
    assert_eq!(queue.next_due(), Some(T + WAITS[0]));
    assert_eq!(drain(&mut queue, T).len(), 1, "a place given back is taken");
    assert_eq!(queue.next_due(), None, "no place is free");
}

#[test]
fn two_replicas_start_at_different_ends() {
    let order = || {
        let mut queue = Queue::default();
        for n in 1..=16 {
            queue.offer(id(n), PassKind::Fork, "t1");
        }
        drain(&mut queue, T)
    };
    // Sixteen operations have so many orders that two processes never meet the same one.
    assert_ne!(order(), order());
}
