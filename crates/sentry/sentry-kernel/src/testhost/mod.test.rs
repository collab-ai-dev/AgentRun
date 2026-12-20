use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

fn entry(fd: i32) -> PollEntry {
    PollEntry {
        fd,
        events: POLLIN,
        revents: 0,
    }
}

#[test]
fn a_wait_hook_runs_once_in_the_first_poll_that_may_wait() {
    let host = TestHost::new();
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    host.on_wait(77, move |h| {
        counted.fetch_add(1, Ordering::SeqCst);
        h.set_ready(77, POLLIN);
    });
    // A poll of a zero timeout, the look of a call that does not wait, never runs it.
    let mut fds = [entry(77)];
    assert_eq!(host.poll(&mut fds, Some(0)), Ok(0));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    // The first poll that may wait runs it before it waits, and sees what it did.
    assert_eq!(host.poll(&mut fds, Some(1_000_000_000)), Ok(1));
    assert_eq!(fds[0].revents, POLLIN);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    // Once only.
    host.set_ready(77, 0);
    assert_eq!(host.poll(&mut fds, Some(1_000)), Ok(0));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

#[test]
fn a_wait_hook_waits_for_a_poll_that_finds_its_number_not_ready() {
    let host = TestHost::new();
    let runs = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&runs);
    host.on_wait(78, move |h| {
        counted.fetch_add(1, Ordering::SeqCst);
        h.set_ready(78, POLLIN);
    });
    // A poll that answers at once (another number is ready) does not wait: no hook.
    host.set_ready(79, POLLIN);
    let mut both = [entry(78), entry(79)];
    assert_eq!(host.poll(&mut both, None), Ok(1));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    // A poll that does not list the number: no hook.
    host.set_ready(79, 0);
    let mut other = [entry(79)];
    assert_eq!(host.poll(&mut other, Some(1_000)), Ok(0));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    let mut one = [entry(78)];
    assert_eq!(host.poll(&mut one, None), Ok(1));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}
