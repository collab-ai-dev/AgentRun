use super::*;

#[test]
fn events_run_in_time_then_schedule_order() {
    let mut q: Interleaving<&'static str> = Interleaving::new(1);
    q.at(UnixMs(30), "c");
    q.at(UnixMs(10), "a");
    q.at(UnixMs(20), "b1");
    q.at(UnixMs(20), "b2");
    q.at(UnixMs(10), "a2");
    assert_eq!(q.peek_at(), Some(UnixMs(10)));
    let order: Vec<&str> = std::iter::from_fn(|| q.pop().map(|(_, e)| e)).collect();
    assert_eq!(order, vec!["a", "a2", "b1", "b2", "c"]);
    assert_eq!(q.pending(), 0);
    assert_eq!(q.scheduled(), 5);
}

#[test]
fn the_trace_folds_steps_in_order() {
    let mut a = Trace::default();
    let mut b = Trace::default();
    a.step(UnixMs(1), "x");
    a.step(UnixMs(2), "y");
    b.step(UnixMs(1), "x");
    b.step(UnixMs(2), "y");
    assert_eq!(a.digest(), b.digest());
    assert_eq!(a.steps(), 2);
    let mut c = Trace::default();
    c.step(UnixMs(2), "y");
    c.step(UnixMs(1), "x");
    assert_ne!(a.digest(), c.digest());
    let mut d = a;
    d.number(7);
    assert_ne!(a.digest(), d.digest());
}

#[test]
fn the_generator_is_the_seeds() {
    let mut a: Interleaving<()> = Interleaving::new(9);
    let mut b: Interleaving<()> = Interleaving::new(9);
    assert_eq!(a.rng().next_u64(), b.rng().next_u64());
    a.trace().fold(b"z");
    assert_ne!(a.digest(), b.digest());
}
