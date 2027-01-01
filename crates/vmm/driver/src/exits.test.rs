// A pidfd, and the reap through it, exist only on Linux.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::zombie_processes)]

use std::process::{Child, Command};
use std::sync::mpsc;
use std::time::Instant;

use super::*;

fn sleeper() -> Child {
    Command::new("sleep").arg("30").spawn().unwrap()
}

fn pidfd(child: &Child) -> OwnedFd {
    let pid = rustix::process::Pid::from_child(child);
    rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()).unwrap()
}

#[test]
fn every_killed_child_is_reaped_and_its_callback_runs_once() {
    let watcher = ExitWatcher::start("test-exits").unwrap();
    let (sender, seen) = mpsc::channel();
    let children: Vec<_> = (0..16).map(|_| sleeper()).collect();
    let watched: Vec<_> = children
        .iter()
        .map(|child| watcher.watch(child.id(), pidfd(child), true).unwrap())
        .collect();
    for process in &watched {
        let (sender, pid) = (sender.clone(), process.pid());
        (process.exit()).on_exit(move |status| sender.send((pid, status)).unwrap());
    }
    for process in &watched {
        process.kill().unwrap();
    }
    let mut ended: Vec<_> = (0..watched.len())
        .map(|_| seen.recv_timeout(Duration::from_secs(10)).unwrap())
        .collect();
    ended.sort_unstable_by_key(|(pid, _)| *pid);
    let mut expected: Vec<_> = (children.iter())
        .map(|child| (child.id(), ExitStatus::KILLED))
        .collect();
    expected.sort_unstable_by_key(|(pid, _)| *pid);
    assert_eq!(ended, expected);
    assert!(seen.try_recv().is_err(), "each ran once");
    // Each was reaped: no process of that number is a child of this one any more.
    for child in &children {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", child.id()));
        assert!(stat.is_err(), "{stat:?}");
    }
}

#[test]
fn a_child_that_ended_before_it_was_watched_is_seen_and_a_panic_ends_no_watch() {
    let watcher = ExitWatcher::start("test-exits").unwrap();
    let first = Command::new("true").spawn().unwrap();
    let named = pidfd(&first);
    std::thread::sleep(Duration::from_millis(50));
    let process = watcher.watch(first.id(), named, true).unwrap();
    process.exit().on_exit(|_| panic!("a test's callback"));
    let bound = Duration::from_secs(10);
    assert_eq!(process.exit().wait(bound), Some(ExitStatus::Exited(0)));

    let second = sleeper();
    let process = watcher.watch(second.id(), pidfd(&second), true).unwrap();
    process.kill().unwrap();
    assert_eq!(process.exit().wait(bound), Some(ExitStatus::KILLED));
}

#[test]
fn a_watcher_that_stops_reaps_no_process_that_runs_on() {
    let watcher = ExitWatcher::start("test-exits").unwrap();
    let mut child = sleeper();
    let process = watcher.watch(child.id(), pidfd(&child), true).unwrap();
    drop(watcher);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(process.exit().status(), None);
    assert!(child.try_wait().unwrap().is_none(), "it runs on");
    process.kill().unwrap();
    // Nobody else reaped it: its status is still there to be had.
    let status = child.wait().unwrap();
    assert!(!status.success());
    assert_eq!(process.exit().status(), None);
}

#[test]
fn a_spawned_process_that_cannot_be_watched_is_ended_and_an_adopted_one_is_not() {
    let watcher = ExitWatcher::start("test-exits").unwrap();
    // A directory cannot be in an epoll set: the watch is refused as at a descriptor limit.
    let dir = OwnedFd::from(std::fs::File::open("/").unwrap());
    assert!(watcher.watch(1, dir, false).is_err());

    let mut child = sleeper();
    let named = pidfd(&child);
    let started = Instant::now();
    end_child(named.as_fd());
    assert!(started.elapsed() < UNWATCHED_EXIT);
    // It was killed and reaped: there is no child left to wait for.
    assert!(child.wait().is_err());
}
