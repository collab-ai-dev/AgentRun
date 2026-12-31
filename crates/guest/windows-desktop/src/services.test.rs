use std::cell::{Cell, RefCell};

use super::*;

#[derive(Default)]
struct FakeClock(Cell<Duration>);

impl Clock for FakeClock {
    fn elapsed(&self) -> Duration {
        self.0.get()
    }

    fn pause(&self, interval: Duration) {
        self.0.set(self.0.get() + interval);
    }
}

/// A service that answers `states` in turn, its last one for good.
struct Scripted {
    states: RefCell<Vec<ServiceState>>,
    asked: RefCell<Vec<&'static str>>,
}

impl Scripted {
    fn new(states: &[ServiceState]) -> Scripted {
        Scripted {
            states: RefCell::new(states.to_vec()),
            asked: RefCell::default(),
        }
    }
}

impl ServiceControl for Scripted {
    fn state(&self) -> Result<ServiceState, Error> {
        let mut states = self.states.borrow_mut();
        Ok(if states.len() > 1 {
            states.remove(0)
        } else {
            states[0]
        })
    }

    fn start(&self) -> Result<(), Error> {
        self.asked.borrow_mut().push("start");
        Ok(())
    }

    fn stop(&self) -> Result<(), Error> {
        self.asked.borrow_mut().push("stop");
        Ok(())
    }
}

use ServiceState::{Pending, Running, Stopped};

#[test]
fn a_service_that_still_starts_is_stopped_once_it_runs() {
    let service = Scripted::new(&[Pending, Running, Pending, Stopped]);
    reach("TermService", &service, Stopped, &FakeClock::default()).unwrap();
    assert_eq!(*service.asked.borrow(), ["stop"]);
}

#[test]
fn a_service_in_its_state_is_asked_nothing() {
    for state in [Running, Stopped] {
        let service = Scripted::new(&[state]);
        reach("TermService", &service, state, &FakeClock::default()).unwrap();
        assert!(service.asked.borrow().is_empty());
    }
}

#[test]
fn a_start_waits_until_the_service_runs() {
    let service = Scripted::new(&[Stopped, Pending, Pending, Running]);
    let clock = FakeClock::default();
    reach("TermService", &service, Running, &clock).unwrap();
    assert_eq!(*service.asked.borrow(), ["start"]);
    assert_eq!(clock.elapsed(), POLL * 3);
}

#[test]
fn a_service_that_hangs_in_a_change_is_given_up_after_its_wait() {
    let service = Scripted::new(&[Pending]);
    let clock = FakeClock::default();
    let error = reach("UmRdpService", &service, Stopped, &clock).unwrap_err();
    assert!(error.to_string().contains("UmRdpService"), "{error}");
    assert_eq!(clock.elapsed(), TRANSITION_WAIT);
}
