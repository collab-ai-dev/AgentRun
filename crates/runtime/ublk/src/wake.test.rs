#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use super::Wake;

/// A wake over two ends of a socket, and the end that is polled.
fn paired() -> (Wake, UnixStream) {
    let (notify, poll) = UnixStream::pair().unwrap();
    let polled = poll.try_clone().unwrap();
    let ends = [notify, poll].map(|end| Arc::new(OwnedFd::from(end)));
    let [notify, poll] = ends;
    (Wake::new(notify, poll), polled)
}

/// The bytes that wait on `polled`, which are left there.
fn waiting(polled: &UnixStream) -> usize {
    polled.set_nonblocking(true).unwrap();
    let mut bytes = [0u8; 4096];
    let flags = rustix::net::RecvFlags::PEEK;
    let read = rustix::net::recv(polled, &mut bytes, flags).map_or(0, |(_, read)| read);
    polled.set_nonblocking(false).unwrap();
    read
}

#[test]
fn a_thread_that_was_woken_is_not_woken_again_before_it_looks() {
    let (wake, polled) = paired();
    for _ in 0..100 {
        wake.notify();
    }
    assert_eq!(waiting(&polled), 8, "one write for all of them");
    wake.acknowledge();
    assert_eq!(waiting(&polled), 0);
    wake.notify();
    assert_eq!(waiting(&polled), 8);
}

#[test]
fn nothing_waits_while_its_thread_sleeps() {
    const EACH: usize = 20_000;
    let (wake, polled) = paired();
    let wake = Arc::new(wake);
    let (tx, rx) = mpsc::channel();
    // A thread that sleeps with something to take would sleep to the end of this.
    let patience = Duration::from_secs(20);
    polled.set_read_timeout(Some(patience)).unwrap();
    std::thread::scope(|scope| {
        for _ in 0..2 {
            let (tx, wake) = (tx.clone(), Arc::clone(&wake));
            scope.spawn(move || {
                for _ in 0..EACH {
                    tx.send(()).unwrap();
                    wake.notify();
                }
            });
        }
        let mut taken = 0;
        while taken < 2 * EACH {
            let mut byte = [0u8; 1];
            let flags = rustix::net::RecvFlags::PEEK;
            let woken = rustix::net::recv(&polled, &mut byte, flags);
            assert!(woken.is_ok(), "{} of {} wait", 2 * EACH - taken, 2 * EACH);
            wake.acknowledge();
            taken += rx.try_iter().count();
        }
    });
}
