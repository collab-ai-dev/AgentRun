use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{
    UBLK_F_USER_COPY, UBLK_F_USER_RECOVERY, UBLK_S_DEV_DEAD, UBLK_S_DEV_FAIL_IO, UBLK_S_DEV_LIVE,
    UBLK_S_DEV_QUIESCED,
};
use parking_lot::Mutex;

use super::*;
use crate::error::{SettingsSnafu, UblkError};

/// A driver that answers from scripts and records the commands it was given.
#[derive(Default)]
struct Script {
    calls: Mutex<Vec<String>>,
    states: Mutex<VecDeque<u16>>,
    starts: Mutex<VecDeque<i32>>,
    recoveries: Mutex<VecDeque<i32>>,
    stop: Option<i32>,
    delete: Option<i32>,
    shape: Option<DeviceShape>,
    /// Flags the driver does not know: it drops them without an error.
    unknown: u64,
    /// Whether the driver answers parameters and keeps none.
    keeps_no_params: bool,
    params: Mutex<UblkParams>,
}

impl Script {
    fn call(&self, what: String) {
        self.calls.lock().push(what);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().clone()
    }
}

fn answer(queue: &Mutex<VecDeque<i32>>) -> Result<(), i32> {
    match queue.lock().pop_front() {
        None | Some(0) => Ok(()),
        Some(errno) => Err(errno),
    }
}

impl ControlCommands for Script {
    fn features(&self) -> Result<u64, i32> {
        Ok(UBLK_F_USER_COPY)
    }

    fn add(&self, info: &UblkDeviceInfo) -> Result<UblkDeviceInfo, i32> {
        self.call(format!("add {:x}", info.ublksrv_flags));
        Ok(UblkDeviceInfo {
            dev_id: 5,
            flags: info.flags & !self.unknown,
            ..*info
        })
    }

    fn info(&self, dev_id: u32) -> Result<UblkDeviceInfo, i32> {
        self.call(format!("info {dev_id}"));
        let mut states = self.states.lock();
        let state = if states.len() > 1 {
            states.pop_front()
        } else {
            states.front().copied()
        };
        let shape = self.shape.unwrap_or(DeviceShape::DEFAULT);
        Ok(UblkDeviceInfo {
            dev_id,
            state: state.unwrap_or(UBLK_S_DEV_QUIESCED),
            nr_hw_queues: shape.queues,
            queue_depth: shape.queue_depth,
            max_io_buf_bytes: shape.max_io_bytes,
            ..UblkDeviceInfo::default()
        })
    }

    fn set_params(&self, dev_id: u32, params: &UblkParams) -> Result<(), i32> {
        self.call(format!("params {dev_id}"));
        if !self.keeps_no_params {
            *self.params.lock() = *params;
        }
        Ok(())
    }

    fn params(&self, _: u32) -> Result<UblkParams, i32> {
        Ok(*self.params.lock())
    }

    fn start(&self, dev_id: u32, pid: i32) -> Result<(), i32> {
        self.call(format!("start {dev_id} {pid}"));
        answer(&self.starts)
    }

    fn stop(&self, dev_id: u32) -> Result<(), i32> {
        self.call(format!("stop {dev_id}"));
        self.stop.map_or(Ok(()), Err)
    }

    fn delete(&self, dev_id: u32) -> Result<(), i32> {
        self.call(format!("delete {dev_id}"));
        self.delete.map_or(Ok(()), Err)
    }

    fn start_recovery(&self, dev_id: u32) -> Result<(), i32> {
        self.call(format!("start_recovery {dev_id}"));
        answer(&self.recoveries)
    }

    fn end_recovery(&self, dev_id: u32, pid: i32) -> Result<(), i32> {
        self.call(format!("end_recovery {dev_id} {pid}"));
        Ok(())
    }

    fn update_size(&self, dev_id: u32, sectors: u64) -> Result<(), i32> {
        self.call(format!("update_size {dev_id} {sectors}"));
        Ok(())
    }
}

/// A clock that moves only when slept on.
struct FakeClock {
    at: Mutex<Instant>,
    slept: Mutex<Vec<Duration>>,
}

impl FakeClock {
    fn new() -> Self {
        FakeClock {
            at: Mutex::new(Instant::now()),
            slept: Mutex::new(Vec::new()),
        }
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        *self.at.lock()
    }

    fn sleep(&self, duration: Duration) {
        *self.at.lock() += duration;
        self.slept.lock().push(duration);
    }
}

fn recovery(pid: i32) -> Recovery {
    Recovery {
        dev_id: 5,
        expected: DeviceShape::DEFAULT,
        pid,
        quiesce: Duration::from_secs(40),
    }
}

#[test]
fn an_add_carries_the_mark_and_the_shape() {
    let script = Script::default();
    let mark = DeviceMark::new(0xfeed).unwrap();
    let info = add_device(&script, DeviceShape::DEFAULT, UBLK_F_USER_COPY, mark).unwrap();
    assert_eq!(info.dev_id, 5);
    assert_eq!(info.ublksrv_flags, 0xfeed);
    assert_eq!(info.nr_hw_queues, 4);
    assert_eq!(info.flags, UBLK_F_USER_COPY);
    assert_eq!(script.calls(), vec!["add feed"]);
}

#[test]
fn a_device_that_misses_a_flag_asked_of_it_is_deleted() {
    let script = Script {
        unknown: UBLK_F_USER_RECOVERY,
        ..Script::default()
    };
    let mark = DeviceMark::new(0xfeed).unwrap();
    let flags = UBLK_F_USER_COPY | UBLK_F_USER_RECOVERY;
    let error = add_device(&script, DeviceShape::DEFAULT, flags, mark).unwrap_err();
    assert!(
        matches!(error, UblkError::NotTaken { dev_id: 5, .. }),
        "{error}"
    );
    assert_eq!(script.calls(), ["add feed", "delete 5"]);
}

#[test]
fn parameters_that_the_driver_did_not_take_are_refused() {
    let disk = crate::control::tests::disk();
    let taking = Script::default();
    set_parameters(&taking, 5, &disk.parameters()).unwrap();
    let ignoring = Script {
        keeps_no_params: true,
        ..Script::default()
    };
    let error = set_parameters(&ignoring, 5, &disk.parameters()).unwrap_err();
    assert!(
        matches!(
            error,
            UblkError::NotTaken {
                op: "SET_PARAMS",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn a_start_asks_again_after_enomem() {
    let script = Script::default();
    script.starts.lock().extend([12, 12, 0]);
    let clock = FakeClock::new();
    let report = start_device(&script, &clock, 5, 100).unwrap();
    assert_eq!(report.enomem_retries, 2);
    assert_eq!(
        *clock.slept.lock(),
        vec![Duration::from_millis(20), Duration::from_millis(40)]
    );
}

#[test]
fn a_start_gives_up_after_five_retries() {
    let script = Script::default();
    script.starts.lock().extend([12; 6]);
    let clock = FakeClock::new();
    let err = start_device(&script, &clock, 5, 100).unwrap_err();
    assert_eq!(err.errno(), Some(12));
    assert_eq!(clock.slept.lock().len(), 5);
    let other = Script::default();
    other.starts.lock().push_back(22);
    assert_eq!(
        start_device(&other, &clock, 5, 100).unwrap_err().errno(),
        Some(22)
    );
}

#[test]
fn a_recovery_waits_retries_arms_and_ends() {
    let script = Script::default();
    script
        .states
        .lock()
        .extend([UBLK_S_DEV_LIVE, UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED]);
    script.recoveries.lock().extend([16, 16, 0]);
    let clock = FakeClock::new();
    let mut armed = false;
    let report = recover_device(
        &script,
        &clock,
        recovery(200),
        || Ok(()),
        || {
            armed = true;
            Ok(())
        },
    )
    .unwrap();
    assert!(armed);
    assert_eq!(report.quiesce_wait, Duration::from_millis(100));
    assert_eq!(report.busy_retries, 2);
    let calls = script.calls();
    assert_eq!(calls.last().unwrap(), "end_recovery 5 200");
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.starts_with("start_recovery"))
            .count(),
        3
    );
    assert!(!calls.iter().any(|c| c.starts_with("delete")));
}

#[test]
fn a_dead_device_is_refused_at_once() {
    let script = Script::default();
    script.states.lock().push_back(UBLK_S_DEV_DEAD);
    let clock = FakeClock::new();
    let begin = || panic!("the driver recovers no device that was stopped");
    let err = recover_device(&script, &clock, recovery(1), begin, || Ok(())).unwrap_err();
    assert!(matches!(err, UblkError::NotQuiesced { .. }));
    assert!(clock.slept.lock().is_empty());
}

#[test]
fn a_device_that_stays_live_is_not_taken() {
    let script = Script::default();
    script.states.lock().push_back(UBLK_S_DEV_LIVE);
    let clock = FakeClock::new();
    let err = recover_device(&script, &clock, recovery(1), || Ok(()), || Ok(())).unwrap_err();
    assert!(matches!(err, UblkError::NotQuiesced { .. }));
    assert_eq!(clock.slept.lock().len(), 800, "40 s in steps of 50 ms");
    let fail_io = Script::default();
    fail_io.states.lock().push_back(UBLK_S_DEV_FAIL_IO);
    assert!(recover_device(&fail_io, &clock, recovery(1), || Ok(()), || Ok(())).is_err());
}

#[test]
fn a_recovery_needs_the_created_shape() {
    let script = Script {
        shape: Some(DeviceShape {
            queues: 2,
            ..DeviceShape::DEFAULT
        }),
        ..Script::default()
    };
    let clock = FakeClock::new();
    let err = recover_device(&script, &clock, recovery(1), || Ok(()), || Ok(())).unwrap_err();
    assert!(matches!(err, UblkError::ShapeMismatch { .. }));
    assert!(
        !script
            .calls()
            .iter()
            .any(|c| c.starts_with("start_recovery"))
    );
}

#[test]
fn a_busy_device_past_five_seconds_stays_quiesced() {
    let script = Script::default();
    script.recoveries.lock().extend([16; 400]);
    let clock = FakeClock::new();
    let err = recover_device(&script, &clock, recovery(1), || Ok(()), || Ok(())).unwrap_err();
    assert_eq!(err.errno(), Some(16));
    assert!(!script.calls().iter().any(|c| c.starts_with("delete")));
}

#[test]
fn a_failed_arm_ends_no_recovery() {
    let script = Script::default();
    let clock = FakeClock::new();
    let err = recover_device(
        &script,
        &clock,
        recovery(1),
        || Ok(()),
        || SettingsSnafu { reason: "no ring" }.fail(),
    )
    .unwrap_err();
    assert!(matches!(err, UblkError::Settings { .. }));
    assert!(!script.calls().iter().any(|c| c.starts_with("end_recovery")));
}

/// The driver notices a dead server late where every tag of a queue was being served: 30 s after
/// the oldest request.
#[test]
fn a_device_that_is_quiesced_after_half_a_minute_is_taken_back() {
    let script = Script::default();
    let mut states = vec![UBLK_S_DEV_LIVE; 31 * 20];
    states.push(UBLK_S_DEV_QUIESCED);
    script.states.lock().extend(states);
    let clock = FakeClock::new();
    let report = recover_device(&script, &clock, recovery(1), || Ok(()), || Ok(())).unwrap();
    assert_eq!(report.quiesce_wait, Duration::from_secs(31));
}

#[test]
fn a_recovery_is_recorded_after_the_wait_and_before_its_first_command() {
    let script = Script::default();
    script
        .states
        .lock()
        .extend([UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED]);
    let clock = FakeClock::new();
    let begin = || {
        script.call("recorded".to_owned());
        Ok(())
    };
    recover_device(&script, &clock, recovery(1), begin, || Ok(())).unwrap();
    assert_eq!(
        script.calls(),
        [
            "info 5",
            "info 5",
            "recorded",
            "start_recovery 5",
            "end_recovery 5 1"
        ]
    );
    // What cannot be recorded is not begun.
    let script = Script::default();
    let begin = || SettingsSnafu { reason: "full" }.fail();
    assert!(recover_device(&script, &clock, recovery(1), begin, || Ok(())).is_err());
    assert_eq!(script.calls(), ["info 5"]);
}

#[test]
fn a_teardown_runs_every_step_in_order() {
    let script = Script {
        stop: Some(22),
        ..Script::default()
    };
    let report = teardown(&script, &FakeClock::new(), 5, || {
        script.call("stopped".to_owned())
    })
    .unwrap();
    assert_eq!(
        report.stop_errno,
        Some(22),
        "the device is gone all the same"
    );
    assert_eq!(script.calls(), vec!["stop 5", "stopped", "delete 5"]);
}

#[test]
fn a_teardown_answers_each_step_s_time() {
    let script = Script::default();
    let clock = FakeClock::new();
    let report = teardown(&script, &clock, 5, || {
        clock.sleep(Duration::from_millis(30))
    })
    .unwrap();
    assert_eq!(
        report,
        TeardownReport {
            join: Duration::from_millis(30),
            ..TeardownReport::default()
        }
    );
}

#[test]
fn a_delete_is_asked_once_and_an_interrupted_wait_is_its_answer() {
    for (errno, gone) in [(4, true), (19, true), (1, false)] {
        let script = Script {
            delete: Some(errno),
            ..Script::default()
        };
        assert_eq!(delete_device(&script, 9).is_ok(), gone, "errno {errno}");
        assert_eq!(script.calls(), ["delete 9"]);
        let torn = teardown(&script, &FakeClock::new(), 9, || ());
        assert_eq!(torn.is_ok(), gone, "errno {errno}");
    }
}
