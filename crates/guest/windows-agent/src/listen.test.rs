use std::cell::{Cell, RefCell};

use super::*;

#[derive(Default)]
struct FakeClock {
    now: Cell<Duration>,
    checkpoints: RefCell<Vec<u32>>,
}

impl StartupClock for FakeClock {
    fn elapsed(&self) -> Duration {
        self.now.get()
    }

    fn sleep(&self, pause: Duration) {
        self.now.set(self.now.get() + pause);
    }

    fn checkpoint(&self, number: u32, _wait_hint: Duration) {
        self.checkpoints.borrow_mut().push(number);
    }
}

fn failure(code: i32) -> AttemptError {
    AttemptError {
        action: "bind".to_string(),
        code,
    }
}

#[test]
fn temporary_errors_are_retried_with_rising_checkpoints() {
    let clock = FakeClock::default();
    let mut left = 3;
    let bound = bind_with_retry(&Bounds::DEFAULT, &clock, || {
        if left == 0 {
            return Ok("listeners");
        }
        left -= 1;
        Err(failure(codes::FAMILY_NOT_SUPPORTED))
    });
    assert_eq!(bound, Ok("listeners"));
    assert_eq!(*clock.checkpoints.borrow(), [1, 2, 3, 4]);
    assert_eq!(clock.now.get(), Duration::from_secs(3));
}

#[test]
fn access_ports_and_arguments_fail_at_once() {
    for code in [
        codes::ACCESS_DENIED,
        codes::ADDRESS_IN_USE,
        codes::INVALID_ARGUMENT,
        12345,
    ] {
        let clock = FakeClock::default();
        let result: Result<(), _> =
            bind_with_retry(&Bounds::DEFAULT, &clock, || Err(failure(code)));
        assert_eq!(result, Err(StartupError::Fatal(failure(code))));
        assert_eq!(*clock.checkpoints.borrow(), [1]);
    }
}

#[test]
fn temporary_errors_stop_at_the_listen_timeout() {
    let clock = FakeClock::default();
    let result: Result<(), _> = bind_with_retry(&Bounds::DEFAULT, &clock, || {
        Err(failure(codes::ADDRESS_NOT_AVAILABLE))
    });
    assert_eq!(
        result,
        Err(StartupError::TimedOut(failure(
            codes::ADDRESS_NOT_AVAILABLE
        )))
    );
    assert!(clock.now.get() <= Bounds::DEFAULT.listen_timeout);
    assert_eq!(clock.checkpoints.borrow().len(), 121);
}
