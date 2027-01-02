use super::*;
use crate::testhost::World;

#[test]
fn a_stay_answers_0_and_other_numbers_are_not_served() {
    let world = World::new();
    let mut ctx = world.context();
    ctx.regs.set_args([0; 6]);
    assert_eq!(serve(&mut ctx, STAY), Some(Ok(0)));
    for nr in [0, STAY - 1, PANIC + 1, u64::MAX] {
        assert_eq!(serve(&mut ctx, nr), None);
    }
}

#[test]
fn a_stay_lasts_as_long_as_it_says() {
    let world = World::new();
    let before = world.kernel.now_ns();
    stay(&world.kernel, 2 * NAP_NS + 1);
    assert!(world.kernel.now_ns() - before > 2 * NAP_NS);
}

#[test]
#[should_panic(expected = "watchdog probe: a panic of the sentry's own code")]
fn the_third_call_panics_through_the_dispatch() {
    let world = World::new();
    let mut ctx = world.context();
    crate::serve::serve(&mut ctx, PANIC);
}
