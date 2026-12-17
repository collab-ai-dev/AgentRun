use std::collections::VecDeque;

use parking_lot::Mutex;

use super::*;
use crate::control::Queue;

/// A poller whose answers are scripted: each poll takes the next set of ready descriptors.
#[derive(Debug, Default)]
struct Script {
    ready: Mutex<VecDeque<Result<Vec<i32>, Errno>>>,
    reads: Mutex<Vec<i32>>,
    sleeps: Mutex<u32>,
}

impl Waits for Script {
    fn poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize> {
        if fds.is_empty() {
            assert_eq!(timeout_ns, Some(RETRY_NS));
            *self.sleeps.lock() += 1;
            return Ok(0);
        }
        let ready = self.ready.lock().pop_front().expect("an unscripted poll")?;
        let mut n = 0;
        for f in fds.iter_mut() {
            if ready.contains(&f.fd) {
                f.revents = POLLIN;
                n += 1;
            }
        }
        Ok(n)
    }

    fn read_count(&self, fd: i32) -> SysResult<u64> {
        self.reads.lock().push(fd);
        Ok(1)
    }
}

#[test]
fn a_wake_ends_one_wait() {
    let s = Script::default();
    s.ready.lock().push_back(Ok(vec![3]));
    let mut swept = 0;
    EndWait {
        wake: 3,
        timer: None,
    }
    .wait(&s, &mut || swept += 1);
    assert_eq!(swept, 0);
    assert_eq!(*s.reads.lock(), vec![3]);
}

#[test]
fn an_expiration_runs_the_sweep_and_the_wait_goes_on() {
    let s = Script::default();
    s.ready.lock().extend([
        Ok(vec![9]),
        Err(Errno::EINTR),
        Err(Errno::ENOMEM),
        Ok(vec![9]),
        Ok(vec![3, 9]),
    ]);
    let mut swept = 0;
    EndWait {
        wake: 3,
        timer: Some(9),
    }
    .wait(&s, &mut || swept += 1);
    assert_eq!(swept, 3);
    assert_eq!(*s.sleeps.lock(), 1, "a refused poll pauses 1 ms");
}

#[derive(Debug, Default)]
struct Count(Mutex<u32>);

impl Wake for Arc<Count> {
    fn wake(&self) {
        *self.0.lock() += 1;
    }
}

#[test]
fn the_first_thread_hears_the_end_of_its_command_alone() {
    let woke = Arc::new(Count::default());
    let broadcast = Arc::new(Broadcast::default());
    let q = Arc::new(Queue::default());
    broadcast.join(1, Arc::clone(&q));
    let events = Events::new(Some(broadcast), Box::new(Arc::clone(&woke)));
    events.set_first(2);
    events.event(&KernelEvent::Started { pid: 2 });
    events.event(&KernelEvent::Exited {
        pid: 3,
        status: ExitStatus::Exited(1),
    });
    assert_eq!(*woke.0.lock(), 0);
    assert_eq!(events.code(), None);
    events.event(&KernelEvent::Exited {
        pid: 2,
        status: ExitStatus::Signaled {
            signo: 9,
            core: false,
        },
    });
    assert_eq!(*woke.0.lock(), 1);
    assert_eq!(events.code(), Some(137));
    assert_eq!(
        q.len(),
        3,
        "every event reached the channel before the wake"
    );
    assert_eq!(exit_code(ExitStatus::Exited(3)), 3);
    assert_eq!(exit_code(ExitStatus::Exited(256 + 3)), 3);
}

fn exited(events: &Events, pid: i32, code: i32) {
    events.event(&KernelEvent::Exited {
        pid,
        status: ExitStatus::Exited(code),
    });
}

#[test]
fn an_end_before_the_naming_is_taken_by_the_naming() {
    let woke = Arc::new(Count::default());
    let events = Events::new(None, Box::new(Arc::clone(&woke)));
    events.expect_first();
    exited(&events, 3, 1);
    exited(&events, 2, 7);
    assert_eq!(*woke.0.lock(), 0);
    assert_eq!(events.code(), None);
    events.set_first(2);
    assert_eq!(*woke.0.lock(), 1);
    assert_eq!(events.code(), Some(7));
    assert!(
        events.early.lock().is_none(),
        "the naming took the kept ends"
    );
}

#[test]
fn an_early_end_of_another_process_wakes_nothing() {
    let woke = Arc::new(Count::default());
    let events = Events::new(None, Box::new(Arc::clone(&woke)));
    events.expect_first();
    exited(&events, 3, 1);
    events.set_first(2);
    assert_eq!(*woke.0.lock(), 0);
    assert_eq!(events.code(), None);
    exited(&events, 2, 0);
    assert_eq!(*woke.0.lock(), 1);
    assert_eq!(events.code(), Some(0));
}

#[test]
fn without_an_expected_first_no_end_is_kept() {
    let woke = Arc::new(Count::default());
    let events = Events::new(None, Box::new(Arc::clone(&woke)));
    for pid in 2..100 {
        exited(&events, pid, 0);
    }
    assert!(events.early.lock().is_none());
    events.set_first(5);
    assert_eq!(*woke.0.lock(), 0);
    assert_eq!(events.code(), None);
}

#[test]
fn an_end_racing_the_naming_wakes_once() {
    for round in 0..2_000 {
        let woke = Arc::new(Count::default());
        let events = Events::new(None, Box::new(Arc::clone(&woke)));
        events.expect_first();
        let code = round % 200;
        let ender = {
            let events = Arc::clone(&events);
            std::thread::spawn(move || exited(&events, 2, code))
        };
        events.set_first(2);
        ender.join().expect("the ender ran");
        assert_eq!(*woke.0.lock(), 1, "round {round}");
        assert_eq!(events.code(), Some(code), "round {round}");
    }
}
