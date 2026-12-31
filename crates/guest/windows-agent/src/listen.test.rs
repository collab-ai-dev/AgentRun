use std::cell::{Cell, RefCell};

use super::*;

#[derive(Default)]
struct FakeClock {
    now: Cell<Duration>,
    checkpoints: RefCell<Vec<u32>>,
    /// When the service is asked to stop.
    stop_at: Cell<Option<Duration>>,
}

impl StartupClock for FakeClock {
    fn elapsed(&self) -> Duration {
        self.now.get()
    }

    fn sleep(&self, pause: Duration) {
        self.now.set(self.now.get() + pause);
    }

    fn checkpoint(&self, number: u32, wait_hint: Duration) {
        assert_eq!(wait_hint, WAIT_HINT);
        self.checkpoints.borrow_mut().push(number);
    }

    fn is_stopping(&self) -> bool {
        self.stop_at.get().is_some_and(|at| self.now.get() >= at)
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

/// The provider passes the code of a device that is not there yet on as it is.
#[test]
fn a_device_that_is_not_there_yet_is_waited_for() {
    assert_eq!(codes::DEVICE_NOT_FOUND, -1_073_741_772);
    let clock = FakeClock::default();
    let mut left = 2;
    let bound = bind_with_retry(&Bounds::DEFAULT, &clock, || {
        if left == 0 {
            return Ok(());
        }
        left -= 1;
        Err(failure(codes::DEVICE_NOT_FOUND))
    });
    assert_eq!(bound, Ok(()));
}

#[test]
fn a_stop_ends_the_wait_between_two_attempts() {
    let clock = FakeClock::default();
    clock.stop_at.set(Some(Duration::from_millis(2_250)));
    let result: Result<(), _> = bind_with_retry(&Bounds::DEFAULT, &clock, || {
        Err(failure(codes::NETWORK_DOWN))
    });
    assert_eq!(result, Err(StartupError::Stopped));
    assert_eq!(clock.now.get(), Duration::from_millis(2_300));
    assert_eq!(*clock.checkpoints.borrow(), [1, 2, 3]);
}

#[test]
fn only_the_end_of_one_connection_is_accepted_past() {
    for code in [
        codes::CONNECTION_RESET,
        codes::CONNECTION_ABORTED,
        codes::INTERRUPTED,
        codes::NO_BUFFERS,
        codes::TOO_MANY_SOCKETS,
    ] {
        assert_eq!(accept_disposition(code), Disposition::Retry, "{code}");
    }
    for code in [
        codes::NETWORK_DOWN,
        codes::INVALID_ARGUMENT,
        codes::DEVICE_NOT_FOUND,
        10038,
    ] {
        assert_eq!(accept_disposition(code), Disposition::Fatal, "{code}");
    }
}

#[test]
fn an_accept_that_keeps_failing_is_tried_ever_less_often() {
    let pauses = [1, 2, 3, 7, 8, 9, u32::MAX].map(|failures| accept_pause(failures).as_millis());
    assert_eq!(pauses, [10, 20, 40, 640, 1000, 1000, 1000]);
}
