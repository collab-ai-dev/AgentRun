use std::collections::VecDeque;
use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{
    UBLK_F_USER_COPY, UBLK_S_DEV_DEAD, UBLK_S_DEV_FAIL_IO, UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED,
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
    shape: Option<DeviceShape>,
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
        Ok(UblkDeviceInfo { dev_id: 5, ..*info })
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

    fn set_params(&self, dev_id: u32, _: &UblkParams) -> Result<(), i32> {
        self.call(format!("params {dev_id}"));
        Ok(())
    }

    fn params(&self, _: u32) -> Result<UblkParams, i32> {
        Ok(UblkParams::default())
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
        Ok(())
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
    let report = recover_device(&script, &clock, 5, DeviceShape::DEFAULT, 200, || {
        armed = true;
        Ok(())
    })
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
fn a_dead_device_is_taken_back_too() {
    let script = Script::default();
    script.states.lock().push_back(UBLK_S_DEV_DEAD);
    let clock = FakeClock::new();
    recover_device(&script, &clock, 5, DeviceShape::DEFAULT, 1, || Ok(())).unwrap();
}

#[test]
fn a_device_that_stays_live_is_not_taken() {
    let script = Script::default();
    script.states.lock().push_back(UBLK_S_DEV_LIVE);
    let clock = FakeClock::new();
    let err = recover_device(&script, &clock, 5, DeviceShape::DEFAULT, 1, || Ok(())).unwrap_err();
    assert!(matches!(err, UblkError::NotQuiesced { .. }));
    assert_eq!(clock.slept.lock().len(), 240);
    let fail_io = Script::default();
    fail_io.states.lock().push_back(UBLK_S_DEV_FAIL_IO);
    assert!(recover_device(&fail_io, &clock, 5, DeviceShape::DEFAULT, 1, || Ok(())).is_err());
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
    let err = recover_device(&script, &clock, 5, DeviceShape::DEFAULT, 1, || Ok(())).unwrap_err();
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
    let err = recover_device(&script, &clock, 5, DeviceShape::DEFAULT, 1, || Ok(())).unwrap_err();
    assert_eq!(err.errno(), Some(16));
    assert!(!script.calls().iter().any(|c| c.starts_with("delete")));
}

#[test]
fn a_failed_arm_ends_no_recovery() {
    let script = Script::default();
    let clock = FakeClock::new();
    let err = recover_device(&script, &clock, 5, DeviceShape::DEFAULT, 1, || {
        SettingsSnafu { reason: "no ring" }.fail()
    })
    .unwrap_err();
    assert!(matches!(err, UblkError::Settings { .. }));
    assert!(!script.calls().iter().any(|c| c.starts_with("end_recovery")));
}

#[test]
fn a_teardown_runs_every_step_in_order() {
    let script = Script {
        stop: Some(19),
        ..Script::default()
    };
    let order = Mutex::new(Vec::new());
    let err = teardown(
        &script,
        &FakeClock::new(),
        5,
        || {
            order.lock().push("record");
            Ok(())
        },
        || {
            order.lock().push("join");
            Ok(())
        },
    )
    .unwrap_err();
    assert_eq!(err.errno(), Some(19));
    assert_eq!(*order.lock(), vec!["record", "join"]);
    assert_eq!(script.calls(), vec!["stop 5", "delete 5"]);
}

#[test]
fn a_teardown_answers_each_step_s_time() {
    let script = Script::default();
    let clock = FakeClock::new();
    let report = teardown(
        &script,
        &clock,
        5,
        || Ok(()),
        || {
            clock.sleep(Duration::from_millis(30));
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        report,
        TeardownReport {
            turn: Duration::ZERO,
            stop: Duration::ZERO,
            join: Duration::from_millis(30),
            delete: Duration::ZERO,
        }
    );
}

#[test]
fn an_unstarted_device_is_deleted_after_its_record() {
    let script = Script::default();
    let err = delete_unstarted(&script, 9, || SettingsSnafu { reason: "gone" }.fail());
    assert!(err.is_err());
    assert_eq!(script.calls(), vec!["delete 9"]);
}
