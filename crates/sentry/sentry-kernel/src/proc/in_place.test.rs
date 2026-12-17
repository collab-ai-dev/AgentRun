use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::*;
use crate::platform::TaskSleep::{Killable, Running, Uninterruptible};
use crate::signals::{SigInfo, send_process};
use crate::task::ThreadInit;
use crate::task::thread::{END_FREE, END_HELD};
use crate::testhost::{HostLog, SpawnMode, World};

/// The second thread's sentry thread.
const HOST_TID: i32 = 5001;

/// A process of two threads whose second one is in its application on sentry thread 5001, with
/// CPU time scripted; answers the caller's context and the second thread.
fn two_threads(world: &World) -> (ThreadContext, Arc<Thread>) {
    world.host.set_spawn(SpawnMode::Threads);
    let first = world.context();
    let second = Thread::new(ThreadInit {
        id: 77,
        process: Arc::downgrade(&first.process),
        start_ns: 0,
        creds: first.thread.creds.get(),
        fs: first.thread.fs.for_clone(true, true),
    });
    first.process.state.lock().threads.push(Arc::clone(&second));
    world.kernel.table.lock().insert_thread(Arc::clone(&second));
    second.set_host_tid(HOST_TID);
    drop(second.set_space(Some(Arc::clone(&first.space))));
    second
        .progress
        .store((3 << 32) | IN_APPLICATION, Ordering::SeqCst);
    world.host.set_cpu(HOST_TID, 10, 20);
    (first, second)
}

fn kill(world: &World, process: &Arc<Process>) {
    let _ = send_process(&world.kernel, process, SigInfo::kernel(SIGKILL), false);
}

/// Joins the threads the host started, and those they started.
fn join_all(world: &World) {
    for _ in 0..4 {
        world.host.join();
    }
}

fn killed_status() -> Option<ExitStatus> {
    Some(ExitStatus::Signaled {
        signo: SIGKILL,
        core: false,
    })
}

#[test]
fn a_kill_ends_a_thread_in_a_killable_sleep_in_its_place() {
    let world = World::new();
    let (first, second) = two_threads(&world);
    world.host.set_sleep(HOST_TID, &[Killable]);
    kill(&world, &first.process);
    end_in_place(&world.kernel, &first.process);
    join_all(&world);
    assert_eq!(second.end_word(), END_ELSEWHERE);
    assert!(!second.alive());
    let s = first.process.state.lock();
    // The group exit a thread that took the signal would make.
    assert_eq!(s.exiting, killed_status());
    assert_eq!(s.threads.len(), 1);
    assert!(Arc::ptr_eq(&s.threads[0], &first.thread));
    // The CPU time read at the claim.
    assert_eq!((s.ended_user_ns, s.ended_sys_ns), (10, 20));
    drop(s);
    assert!(world.kernel.table.lock().thread(77).is_none());
    // The end wore the ended thread's identity, on a thread of its own.
    let log = world.host.log();
    assert!(log.contains(&HostLog::Spawn));
    assert!(log.iter().any(|e| matches!(e, HostLog::Wear(Some(_)))));
    // The thread's own end, when its sleep ends, makes none.
    assert!(!second.take_own_end());
}

#[test]
fn the_last_thread_ended_in_its_place_ends_the_process() {
    let world = World::new();
    let (first, second) = two_threads(&world);
    world.host.set_sleep(HOST_TID, &[Killable]);
    // The caller's own thread leaves first, as a group exit's caller does.
    super::super::exit::end_thread(&world.kernel, &first.process, &first.thread);
    kill(&world, &first.process);
    end_in_place(&world.kernel, &first.process);
    join_all(&world);
    assert_eq!(second.end_word(), END_ELSEWHERE);
    assert_eq!(first.process.state.lock().zombie, killed_status());
    assert_eq!(
        world.events.all(),
        [crate::kernel::KernelEvent::Exited {
            pid: first.process.id(),
            status: ExitStatus::Signaled {
                signo: SIGKILL,
                core: false
            }
        }]
    );
}

#[test]
fn a_thread_that_woke_between_the_looks_keeps_its_end() {
    let world = World::new();
    let (first, second) = two_threads(&world);
    // The look and the claim see a killable sleep, the second read of the claim a run.
    world
        .host
        .set_sleep(HOST_TID, &[Killable, Killable, Running]);
    kill(&world, &first.process);
    let l = look(&world.kernel, &first.process);
    assert_eq!(l.ended, 0);
    assert!(l.ends && l.inside && l.later);
    assert_eq!(second.end_word(), END_FREE);
    assert!(second.alive());
    assert!(second.take_own_end());
    assert_eq!(second.end_word(), END_HELD);
}

#[test]
fn no_claim_for_a_traced_thread_a_vfork_child_or_an_uninterruptible_sleep() {
    let world = World::new();
    let (first, second) = two_threads(&world);
    world.host.set_sleep(HOST_TID, &[Killable]);
    kill(&world, &first.process);
    second.set_work(WORK_TRACED, false, false, false);
    let l = look(&world.kernel, &first.process);
    assert_eq!((l.ended, l.inside, l.later), (0, true, true));
    second.set_work(0, false, false, false);
    *second.proc.vfork.lock() = Some(Arc::new(super::super::VforkDone::new(Arc::clone(
        &first.thread,
    ))));
    assert_eq!(look(&world.kernel, &first.process).ended, 0);
    drop(second.proc.vfork.lock().take());
    // An uninterruptible sleep keeps its process, as natively, and is looked at later.
    world.host.set_sleep(HOST_TID, &[Uninterruptible]);
    let l = look(&world.kernel, &first.process);
    assert_eq!((l.ended, l.inside, l.later), (0, false, true));
    // A thread outside its application is no thread to look at.
    second.progress.store(3 << 32, Ordering::SeqCst);
    world.host.set_sleep(HOST_TID, &[Killable]);
    let l = look(&world.kernel, &first.process);
    assert_eq!((l.ended, l.inside, l.later), (0, false, false));
    assert_eq!(second.end_word(), END_FREE);
}

#[test]
fn a_process_that_does_not_end_is_not_looked_at() {
    let world = World::new();
    let (first, second) = two_threads(&world);
    world.host.set_sleep(HOST_TID, &[Killable]);
    let l = look(&world.kernel, &first.process);
    assert_eq!(l, Look::default());
    assert_eq!(second.end_word(), END_FREE);
}

#[test]
fn a_thread_that_may_still_sleep_is_looked_at_later() {
    let world = World::new();
    let (first, second) = two_threads(&world);
    world.host.set_sleep(HOST_TID, &[Running]);
    kill(&world, &first.process);
    end_in_place(&world.kernel, &first.process);
    assert!(first.process.later_look().load(Ordering::SeqCst));
    // A kill sent again starts no second later-look thread.
    end_in_place(&world.kernel, &first.process);
    // The thread then sleeps where only a fatal signal wakes it: a later look ends it.
    world.host.set_sleep(HOST_TID, &[Killable]);
    join_all(&world);
    assert_eq!(second.end_word(), END_ELSEWHERE);
    assert!(!first.process.later_look().load(Ordering::SeqCst));
    let spawns = world
        .host
        .log()
        .iter()
        .filter(|e| **e == HostLog::Spawn)
        .count();
    assert_eq!(spawns, 2, "one later-look thread and one end");
}

#[test]
fn an_exec_ends_its_other_threads_in_their_place_and_sets_no_status() {
    let world = World::new();
    let (first, second) = two_threads(&world);
    world.host.set_sleep(HOST_TID, &[Killable]);
    first.process.state.lock().exec_tid = first.thread.id();
    end_in_place(&world.kernel, &first.process);
    join_all(&world);
    assert_eq!(second.end_word(), END_ELSEWHERE);
    let s = first.process.state.lock();
    assert_eq!(s.exiting, None);
    assert_eq!(s.threads.len(), 1);
    drop(s);
    assert!(!first.process.later_look().load(Ordering::SeqCst));
}

#[test]
fn the_end_in_its_place_closes_the_table_the_sleeping_thread_still_caches() {
    let world = World::new();
    let (mut first, second) = two_threads(&world);
    let (r, _w) = crate::testhost::io::make_pipe(&mut first, 0);
    let file = Arc::downgrade(&crate::fs::fd::file(&mut first, r).unwrap());
    // The sleeping thread's context resolved the number: its cache holds the table.
    let mut sleeping = ThreadContext::new(
        Arc::clone(&world.kernel),
        Arc::clone(&second),
        Arc::clone(&first.process),
        Arc::clone(&first.space),
    );
    assert!(crate::fs::fd::file(&mut sleeping, r).is_ok());
    // The first thread leaves the table; it stays the sleeping thread's.
    crate::fs::end_thread_files(&mut first);
    assert!(file.upgrade().is_some());
    world.host.set_sleep(HOST_TID, &[Killable]);
    kill(&world, &first.process);
    end_in_place(&world.kernel, &first.process);
    join_all(&world);
    assert_eq!(second.end_word(), END_ELSEWHERE);
    // The end closed every file, though the sleeping context still holds the table.
    assert!(file.upgrade().is_none());
    assert!(crate::fs::fd::table(&mut sleeping).is_empty());
}
