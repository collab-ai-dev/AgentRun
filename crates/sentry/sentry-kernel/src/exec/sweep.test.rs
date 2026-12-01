use std::sync::Arc;

use super::*;
use crate::platform::Space;
use crate::testhost::{FD_TIMERFD, HostLog, TestSpace, World};

const MS: u64 = 1_000_000;

fn keep(world: &World, at: u64) -> Arc<Thread> {
    let made = world.made();
    let space: Arc<dyn Space> = Arc::new(TestSpace::new());
    drop(made.thread.old_space.keep(space, at));
    made.thread
}

fn timer_sets(world: &World) -> Vec<[i64; 4]> {
    world
        .host
        .log()
        .into_iter()
        .filter_map(|l| match l {
            HostLog::TimerSet(fd, v) if fd == FD_TIMERFD => Some(v),
            _ => None,
        })
        .collect()
}

#[test]
fn a_sweep_with_no_timer_lists_nothing() {
    let world = World::new();
    let sweep = &world.kernel.exec.sweep;
    let t = keep(&world, 5 * MS);
    sweep.list(&world.kernel, &t, 5 * MS);
    assert_eq!(sweep.listed(), 0);
    assert!(!sweep.armed());
    assert!(timer_sets(&world).is_empty());
}

#[test]
fn a_run_of_execs_sets_the_timer_once_and_a_sweep_ends_what_is_old_enough() {
    let world = World::new();
    let sweep = &world.kernel.exec.sweep;
    assert_eq!(sweep.start(&**world.kernel.host()), Ok(FD_TIMERFD));
    let a = keep(&world, 100 * MS);
    sweep.list(&world.kernel, &a, 100 * MS);
    let b = keep(&world, 104 * MS);
    sweep.list(&world.kernel, &b, 104 * MS);
    assert_eq!(timer_sets(&world), [[0, 0, 0, 110 * MS as i64]]);
    assert_eq!(sweep.listed(), 2);
    // At 111 ms the first is due, the second stays; the timer is set for it.
    assert_eq!(sweep.run(&world.kernel, 111 * MS), 1);
    assert!(a.old_space.kept_at().is_none());
    assert_eq!(b.old_space.kept_at(), Some(104 * MS));
    assert_eq!(timer_sets(&world).last(), Some(&[0, 0, 0, 114 * MS as i64]));
    // The next sweep comes no sooner than its gap.
    assert_eq!(sweep.run(&world.kernel, 113_500_000), 0);
    assert_eq!(timer_sets(&world).last(), Some(&[0, 0, 0, 114_500_000]));
    // Then the last goes, and the timer is no longer armed.
    assert_eq!(sweep.run(&world.kernel, 120 * MS), 1);
    assert_eq!(sweep.listed(), 0);
    assert!(!sweep.armed());
}

#[test]
fn a_slot_that_let_go_or_a_later_exec_leaves_the_list() {
    let world = World::new();
    let sweep = &world.kernel.exec.sweep;
    let _ = sweep.start(&**world.kernel.host());
    let a = keep(&world, 10 * MS);
    sweep.list(&world.kernel, &a, 10 * MS);
    // The thread's first wait let it go.
    a.old_space.let_go();
    let b = keep(&world, 11 * MS);
    sweep.list(&world.kernel, &b, 11 * MS);
    // A later exec kept a younger space: the earlier time does not end it.
    let younger: Arc<dyn Space> = Arc::new(TestSpace::new());
    drop(b.old_space.keep(younger, 30 * MS));
    assert_eq!(sweep.run(&world.kernel, 25 * MS), 0);
    assert_eq!(b.old_space.kept_at(), Some(30 * MS));
    assert_eq!(sweep.listed(), 0);
}
