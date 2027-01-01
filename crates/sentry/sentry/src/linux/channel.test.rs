//! The sentry's end of the channel against a maker of the test: what an answer makes of the
//! channel, and that a late one is waited for.

use std::os::fd::AsFd;
use std::thread;
use std::time::Duration;

use rustix::net::{AddressFamily, SocketFlags, SocketType, socketpair};

use super::*;
use crate::maker::status;

fn pair() -> (OwnedFd, OwnedFd) {
    let flags = SocketFlags::CLOEXEC;
    socketpair(AddressFamily::UNIX, SocketType::SEQPACKET, flags, None).unwrap()
}

/// Takes one request and answers it with `errno` and `beside`.
fn serve(channel: &OwnedFd, errno: i32, beside: &[BorrowedFd<'_>]) {
    let mut buf = [0u8; 64];
    assert_ne!(receive(channel.as_fd(), &mut buf).unwrap().0, 0);
    send(channel.as_fd(), &status(errno), beside).unwrap();
}

#[test]
fn a_refusal_and_a_late_answer_leave_the_maker_where_it_is() {
    let (ours, theirs) = pair();
    let maker = Maker::new(Some(ours), None);
    let served = thread::spawn(move || {
        serve(&theirs, libc::EPERM, &[]);
        thread::sleep(Duration::from_millis(100));
        let (sentry_end, helper) = pair();
        serve(&theirs, 0, &[sentry_end.as_fd()]);
        send(helper.as_fd(), &status(0), &[]).unwrap();
        (theirs, helper)
    });
    assert_eq!(maker.make_netns().unwrap_err(), Errno::EPERM);
    maker.make_netns().unwrap();
    drop(served.join().unwrap());
    // Its peer ended: the maker is gone.
    assert_eq!(maker.make_netns().unwrap_err(), Errno::ENOMEM);
    assert_eq!(maker.make_netns().unwrap_err(), Errno::ENOMEM);
}

#[test]
fn a_full_maker_is_asked_again_and_not_for_ever() {
    let (ours, theirs) = pair();
    let maker = Maker::new(Some(ours), None);
    let served = thread::spawn(move || {
        for _ in 0..3 {
            serve(&theirs, libc::ENOSPC, &[]);
        }
        let (sentry_end, helper) = pair();
        serve(&theirs, 0, &[sentry_end.as_fd()]);
        send(helper.as_fd(), &status(0), &[]).unwrap();
        for _ in 0..FULL_TRIES {
            serve(&theirs, libc::ENOSPC, &[]);
        }
        theirs
    });
    maker.make_netns().unwrap();
    assert_eq!(maker.make_netns().unwrap_err(), Errno::ENOSPC);
    drop(served.join().unwrap());
}

#[test]
fn an_answer_without_its_descriptor_ends_the_maker() {
    let (ours, theirs) = pair();
    let maker = Maker::new(Some(ours), None);
    let served = thread::spawn(move || {
        serve(&theirs, 0, &[]);
        theirs
    });
    assert_eq!(maker.make_netns().unwrap_err(), Errno::ENOMEM);
    let _theirs = served.join().unwrap();
    assert_eq!(maker.make_netns().unwrap_err(), Errno::ENOMEM);
}

#[test]
fn the_broker_s_first_word_says_whether_it_serves() {
    let (ours, theirs) = pair();
    let maker = Maker::new(Some(ours), None);
    send(theirs.as_fd(), &status(0), &[]).unwrap();
    assert_eq!(maker.ready(), Ok(()));
    send(theirs.as_fd(), &status(libc::EPERM), &[]).unwrap();
    assert_eq!(maker.ready(), Err(Errno::EPERM));
    drop(theirs);
    assert_eq!(maker.ready(), Err(Errno::ENOMEM));
}
