use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::log::Silent;
use crate::platform::SpaceCore;
use crate::testhost::{SpaceLog, World};

/// A thread inside its application on host thread `tid`, in its space.
fn inside(world: &World, tid: i32) -> (Arc<Thread>, Arc<crate::testhost::TestSpace>) {
    let made = world.made();
    made.thread.set_host_tid(tid);
    drop(made.thread.set_space(Some(Arc::clone(&made.space))));
    made.thread
        .progress
        .store((1 << 32) | IN_APPLICATION, Ordering::SeqCst);
    let space = world
        .host
        .spaces()
        .into_iter()
        .find(|s| s.id() == made.space.id())
        .unwrap_or_else(|| panic!("no space"));
    (made.thread, space)
}

#[test]
fn a_thread_outside_its_application_is_not_kicked() {
    let world = World::new();
    let (thread, space) = inside(&world, 77);
    thread.progress.store(1 << 32, Ordering::SeqCst);
    thread.kick(&Silent);
    assert_eq!(space.kicked.load(Ordering::SeqCst), 0);
}

#[test]
fn a_kick_tries_again_while_the_thread_is_between_states() {
    let world = World::new();
    let (thread, space) = inside(&world, 77);
    space.script_kicks([Err(Errno::EAGAIN), Err(Errno::EAGAIN), Ok(())]);
    thread.kick(&Silent);
    assert_eq!(space.kicked.load(Ordering::SeqCst), 3);
    assert_eq!(
        space.log(),
        [SpaceLog::Kick(77), SpaceLog::Kick(77), SpaceLog::Kick(77)]
    );
}

#[test]
fn esrch_ends_the_kick() {
    let world = World::new();
    let (thread, space) = inside(&world, 77);
    space.script_kicks([Err(Errno::ESRCH)]);
    thread.kick(&Silent);
    assert_eq!(space.kicked.load(Ordering::SeqCst), 1);
}

#[test]
fn a_kick_of_a_thread_that_ended_meanwhile_ends_nothing() {
    let world = World::new();
    let (thread, space) = inside(&world, 77);
    thread.set_host_tid(0);
    thread.kick(&Silent);
    assert_eq!(space.kicked.load(Ordering::SeqCst), 0);
    // No space: no application runs.
    let (thread, space) = inside(&world, 78);
    drop(thread.set_space(None));
    thread.kick(&Silent);
    assert_eq!(space.kicked.load(Ordering::SeqCst), 0);
}

#[test]
fn another_error_after_the_thread_left_tries_again() {
    let world = World::new();
    let (thread, space) = inside(&world, 77);
    let leaving = Arc::clone(&thread);
    space.on_kick(move |_| {
        leaving.progress.store(2 << 32, Ordering::SeqCst);
        Err(Errno::EPERM)
    });
    thread.kick(&Silent);
    assert_eq!(space.kicked.load(Ordering::SeqCst), 1);
}

#[test]
#[should_panic(expected = "a kick of host thread 77 failed")]
fn another_error_while_inside_stops_the_sentry() {
    let world = World::new();
    let (thread, space) = inside(&world, 77);
    space.script_kicks([Err(Errno::EPERM)]);
    thread.kick(&Silent);
}

#[test]
fn an_interrupt_kicks_a_thread_inside() {
    let world = World::new();
    let (thread, space) = inside(&world, 79);
    thread.interrupt(&**world.kernel.host(), world.kernel.log());
    assert!(thread.interrupted());
    assert_eq!(space.kicked.load(Ordering::SeqCst), 1);
}
