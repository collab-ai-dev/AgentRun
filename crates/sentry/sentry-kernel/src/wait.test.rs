use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::*;
use crate::platform::POLLIN;
use crate::task::thread::{PARK_EMPTY, PARK_NOTIFIED, PARK_PARKED};
use crate::testhost::{HostLog, World};

fn now(world: &World) -> u64 {
    monotonic_ns(&**world.kernel.host())
}

#[test]
fn a_wake_of_a_thread_not_asleep_makes_no_host_call() {
    let world = World::new();
    let thread = world.made().thread;
    let host = world.kernel.host();
    thread.wake(&**host);
    assert_eq!(world.host.unparks.load(Ordering::SeqCst), 0);
    assert_eq!(thread.park.load(Ordering::SeqCst), PARK_NOTIFIED);
    // The next wait finds the mark and does not sleep: its compare-and-set fails, it clears the
    // word and looks again.
    let mut looks = 0;
    let got = thread.block_until(host, None, Watch::Park, |_| {
        looks += 1;
        (looks == 2).then_some(7)
    });
    assert_eq!(got, Ok(7));
    assert_eq!(world.host.parks.load(Ordering::SeqCst), 0);
    assert_eq!(thread.park.load(Ordering::SeqCst), PARK_EMPTY);
}

#[test]
fn a_parked_thread_shows_that_it_waits_and_a_wake_ends_the_wait() {
    let world = World::new();
    let thread = world.made().thread;
    let host = Arc::clone(world.kernel.host());
    let flag = Arc::new(AtomicBool::new(false));
    let waiter = {
        let (thread, host, flag) = (Arc::clone(&thread), Arc::clone(&host), Arc::clone(&flag));
        std::thread::spawn(move || {
            thread.block_until(&host, None, Watch::Park, |_| {
                flag.load(Ordering::SeqCst).then_some(())
            })
        })
    };
    let start = Instant::now();
    while !thread.waiting() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the waiter never parked"
        );
        std::thread::yield_now();
    }
    assert_eq!(thread.park.load(Ordering::SeqCst), PARK_PARKED);
    flag.store(true, Ordering::SeqCst);
    thread.wake(&*host);
    assert_eq!(waiter.join().ok(), Some(Ok(())));
    assert!(world.host.unparks.load(Ordering::SeqCst) >= 1);
    assert!(!thread.waiting());
}

#[test]
fn ping_pong_of_twenty_thousand_passes() {
    const PASSES: u32 = 20_000;
    let world = World::new();
    let a = world.made().thread;
    let b = world.made().thread;
    let turn = Arc::new(AtomicU32::new(0));
    let host = Arc::clone(world.kernel.host());
    let start = Instant::now();
    let player = |me: Arc<crate::task::Thread>, other: Arc<crate::task::Thread>, parity: u32| {
        let (turn, host) = (Arc::clone(&turn), Arc::clone(&host));
        std::thread::spawn(move || {
            for _ in 0..PASSES {
                me.block_until(&host, None, Watch::Park, |_| {
                    (turn.load(Ordering::SeqCst) % 2 == parity).then_some(())
                })
                .unwrap_or_else(|e| panic!("a pass ended {e:?}"));
                turn.fetch_add(1, Ordering::SeqCst);
                other.wake(&*host);
            }
        })
    };
    let pa = player(Arc::clone(&a), Arc::clone(&b), 0);
    let pb = player(b, a, 1);
    pa.join().unwrap_or_else(|_| panic!("player a"));
    pb.join().unwrap_or_else(|_| panic!("player b"));
    assert_eq!(turn.load(Ordering::SeqCst), 2 * PASSES);
    assert!(start.elapsed() < Duration::from_secs(120));
}

/// The wake model: every state one waiter and one waker of one park word reach, each step of
/// either one atomic.
#[test]
fn the_wake_model() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Waiter {
        Look,
        Say,
        Sleep,
        Asleep,
        Clear,
        Done,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    enum Waker {
        MakeTrue,
        Swap,
        EndSleep(u32),
        Ended,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    struct State {
        waiter: Waiter,
        waker: Waker,
        word: u32,
        cond: bool,
    }
    fn next(s: State) -> Vec<State> {
        let mut out = Vec::new();
        let w = match s.waiter {
            Waiter::Look if s.cond => Some(State {
                waiter: Waiter::Done,
                ..s
            }),
            Waiter::Look => Some(State {
                waiter: Waiter::Say,
                ..s
            }),
            Waiter::Say if s.word == PARK_EMPTY => Some(State {
                waiter: Waiter::Sleep,
                word: PARK_PARKED,
                ..s
            }),
            Waiter::Say => Some(State {
                waiter: Waiter::Clear,
                ..s
            }),
            Waiter::Sleep if s.word == PARK_PARKED => Some(State {
                waiter: Waiter::Asleep,
                ..s
            }),
            Waiter::Sleep => Some(State {
                waiter: Waiter::Clear,
                ..s
            }),
            Waiter::Clear => Some(State {
                waiter: Waiter::Look,
                word: PARK_EMPTY,
                ..s
            }),
            Waiter::Asleep | Waiter::Done => None,
        };
        out.extend(w);
        let k = match s.waker {
            Waker::MakeTrue => Some(State {
                waker: Waker::Swap,
                cond: true,
                ..s
            }),
            Waker::Swap => Some(State {
                waker: Waker::EndSleep(s.word),
                word: PARK_NOTIFIED,
                ..s
            }),
            Waker::EndSleep(old) => {
                let waiter = if old == PARK_PARKED && s.waiter == Waiter::Asleep {
                    Waiter::Clear
                } else {
                    s.waiter
                };
                Some(State {
                    waiter,
                    waker: Waker::Ended,
                    ..s
                })
            }
            Waker::Ended => None,
        };
        out.extend(k);
        out
    }
    let first = State {
        waiter: Waiter::Look,
        waker: Waker::MakeTrue,
        word: PARK_EMPTY,
        cond: false,
    };
    let mut seen = HashSet::from([first]);
    let mut queue = VecDeque::from([first]);
    let mut ends = 0;
    while let Some(s) = queue.pop_front() {
        let n = next(s);
        if n.is_empty() {
            assert_eq!(
                (s.waiter, s.waker),
                (Waiter::Done, Waker::Ended),
                "stuck in {s:?}"
            );
            ends += 1;
        }
        for t in n {
            if seen.insert(t) {
                queue.push_back(t);
            }
        }
    }
    assert!(ends > 0);
    assert!(seen.len() > 10, "the model reached {} states", seen.len());
}

#[test]
fn a_timed_wait_whose_end_passed_sleeps_once_with_the_slack() {
    let world = World::new();
    let thread = world.made().thread;
    // A slack no load outlasts between the deadline and the look.
    thread.set_timer_slack(3_600_000_000_000);
    let deadline = Deadline {
        at_ns: now(&world),
        slack: true,
    };
    let got = thread.block_until(world.kernel.host(), Some(deadline), Watch::Park, |_| {
        None::<()>
    });
    assert_eq!(got, Err(WaitEnd::Timeout));
    assert_eq!(world.host.parks.load(Ordering::SeqCst), 1);
    // The sentry thread took the tenant's slack first, once.
    let slacks: Vec<HostLog> = world
        .host
        .log()
        .into_iter()
        .filter(|l| matches!(l, HostLog::TimerSlack(_)))
        .collect();
    assert_eq!(slacks, [HostLog::TimerSlack(3_600_000_000_000)]);
}

#[test]
fn a_timed_wait_without_the_slack_does_not_sleep_past_its_end() {
    let world = World::new();
    let thread = world.made().thread;
    let deadline = Deadline {
        at_ns: now(&world),
        slack: false,
    };
    let got = thread.block_until(world.kernel.host(), Some(deadline), Watch::Park, |_| {
        None::<()>
    });
    assert_eq!(got, Err(WaitEnd::Timeout));
    assert_eq!(world.host.parks.load(Ordering::SeqCst), 0);
    // The default slack is the one the sentry thread holds: no call.
    assert!(
        !world
            .host
            .log()
            .iter()
            .any(|l| matches!(l, HostLog::TimerSlack(_)))
    );
}

#[test]
fn a_wait_before_its_end_sleeps_for_the_time_left() {
    let world = World::new();
    let thread = world.made().thread;
    let start = Instant::now();
    let deadline = Deadline {
        at_ns: now(&world) + 3_000_000,
        slack: false,
    };
    let got = thread.block_until(world.kernel.host(), Some(deadline), Watch::Park, |_| {
        None::<()>
    });
    assert_eq!(got, Err(WaitEnd::Timeout));
    assert!(start.elapsed() >= Duration::from_millis(3));
    assert!(world.host.parks.load(Ordering::SeqCst) >= 1);
}

#[test]
fn an_interrupt_ends_a_wait() {
    let world = World::new();
    let thread = world.made().thread;
    let host = Arc::clone(world.kernel.host());
    // Set before the wait: no sleep.
    thread.interrupted.store(true, Ordering::SeqCst);
    let got = thread.block_until(&host, None, Watch::Park, |_| None::<()>);
    assert_eq!(got, Err(WaitEnd::Interrupted));
    assert_eq!(world.host.parks.load(Ordering::SeqCst), 0);
    assert!(thread.take_interrupt());
    assert!(!thread.take_interrupt());
    // Set while the thread sleeps.
    let waiter = {
        let (thread, host) = (Arc::clone(&thread), Arc::clone(&host));
        std::thread::spawn(move || thread.block_until(&host, None, Watch::Park, |_| None::<()>))
    };
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!waiter.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    thread.interrupt(&*host, world.kernel.log());
    assert_eq!(waiter.join().ok(), Some(Err(WaitEnd::Interrupted)));
}

#[test]
fn a_descriptor_wait_wakes_at_a_wake() {
    let world = World::new();
    let thread = world.made().thread;
    let host = Arc::clone(world.kernel.host());
    let flag = Arc::new(AtomicBool::new(false));
    let waiter = {
        let (thread, host, flag) = (Arc::clone(&thread), Arc::clone(&host), Arc::clone(&flag));
        std::thread::spawn(move || {
            let mut fds = vec![PollEntry {
                fd: 500,
                events: POLLIN,
                revents: 0,
            }];
            thread.block_until(&host, None, Watch::Fds(&mut fds), |_| {
                flag.load(Ordering::SeqCst).then_some(())
            })
        })
    };
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!waiter.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    flag.store(true, Ordering::SeqCst);
    thread.wake(&*host);
    assert_eq!(waiter.join().ok(), Some(Ok(())));
    // The wake eventfd is made once, at the first wait on descriptors.
    let made: Vec<HostLog> = world
        .host
        .log()
        .into_iter()
        .filter(|l| matches!(l, HostLog::Eventfd(_)))
        .collect();
    assert_eq!(made.len(), 1);
    assert_eq!(world.host.unparks.load(Ordering::SeqCst), 0);
}

#[test]
fn a_descriptor_wait_answers_the_ready_entries() {
    let world = World::new();
    let thread = world.made().thread;
    world.host.set_ready(501, POLLIN);
    let mut fds = vec![
        PollEntry {
            fd: 500,
            events: POLLIN,
            revents: 0,
        },
        PollEntry {
            fd: 501,
            events: POLLIN,
            revents: 0,
        },
    ];
    let got = thread.block_until(world.kernel.host(), None, Watch::Fds(&mut fds), |seen| {
        seen.iter().find(|e| e.revents != 0).map(|e| e.fd)
    });
    assert_eq!(got, Ok(501));
    assert_eq!(fds.len(), 2, "the wake eventfd's entry is taken back off");
}

#[test]
fn a_wait_lets_the_old_space_go_before_it_sleeps() {
    let world = World::new();
    let made = world.made();
    made.thread.old_space.keep(Arc::clone(&made.space), 5);
    assert_eq!(made.thread.old_space.kept_at(), Some(5));
    // No deadline, so the first round sleeps whatever the load: a deadline that passed before
    // the first look would end the wait before any sleep. The second look ends it.
    let mut looks = 0;
    let mut kept_at_second_look = Some(5);
    let thread = Arc::clone(&made.thread);
    let got = made
        .thread
        .block_until(world.kernel.host(), None, Watch::Park, |_| {
            looks += 1;
            if looks < 2 {
                return None;
            }
            kept_at_second_look = thread.old_space.kept_at();
            Some(())
        });
    assert_eq!(got, Ok(()));
    assert_eq!(kept_at_second_look, None);
    assert_eq!(made.thread.old_space.kept_at(), None);
    // A thread that keeps none pays one load.
    made.thread.old_space.let_go();
    assert_eq!(made.thread.old_space.kept_at(), None);
}
