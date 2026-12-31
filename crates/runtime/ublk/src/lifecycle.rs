//! A device's way up, down and back: the control commands in their order, with the waits and
//! retries the driver needs, over any carrier of the commands and any clock.

use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{
    UBLK_ATTR_READ_ONLY, UBLK_S_DEV_DEAD, UBLK_S_DEV_FAIL_IO, UBLK_S_DEV_QUIESCED, UblkParamBasic,
};
use agentrun_ublk_sys::{UblkDeviceInfo, UblkParams};

use crate::error::{CommandSnafu, NotQuiescedSnafu, NotTakenSnafu, Result, ShapeMismatchSnafu};
use crate::mark::DeviceMark;
use crate::shape::DeviceShape;

/// Linux error numbers the control commands answer.
const EINTR: i32 = 4;
const ENOMEM: i32 = 12;
const EBUSY: i32 = 16;
const ENODEV: i32 = 19;

/// Times a `START_DEV` that answers `ENOMEM` is asked again.
pub const START_ENOMEM_RETRIES: u32 = 5;
/// The first wait before asking again; each later wait is this much longer.
pub const START_ENOMEM_STEP: Duration = Duration::from_millis(20);
/// How often a recovery looks whether its device is quiesced or dead.
pub const RECOVERY_QUIESCE_STEP: Duration = Duration::from_millis(50);
/// `START_USER_RECOVERY` is asked again on `EBUSY` for at most this long.
pub const RECOVERY_BUSY_WAIT: Duration = Duration::from_secs(5);
pub const RECOVERY_BUSY_STEP: Duration = Duration::from_millis(20);

/// The driver's control commands, as the control thread carries them; a failure is the
/// command's errno.
pub trait ControlCommands: Send + Sync {
    /// `GET_FEATURES`: the driver's feature word.
    fn features(&self) -> std::result::Result<u64, i32>;
    /// `ADD_DEV` of `info` (its `dev_id` `u32::MAX` lets the driver choose); answers the
    /// device's information as the driver wrote it back.
    fn add(&self, info: &UblkDeviceInfo) -> std::result::Result<UblkDeviceInfo, i32>;
    /// `GET_DEV_INFO`.
    fn info(&self, dev_id: u32) -> std::result::Result<UblkDeviceInfo, i32>;
    /// `SET_PARAMS`.
    fn set_params(&self, dev_id: u32, params: &UblkParams) -> std::result::Result<(), i32>;
    /// `GET_PARAMS`.
    fn params(&self, dev_id: u32) -> std::result::Result<UblkParams, i32>;
    /// `START_DEV`, served by process `pid`.
    fn start(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32>;
    /// `STOP_DEV`.
    fn stop(&self, dev_id: u32) -> std::result::Result<(), i32>;
    /// `DEL_DEV`.
    fn delete(&self, dev_id: u32) -> std::result::Result<(), i32>;
    /// `START_USER_RECOVERY`.
    fn start_recovery(&self, dev_id: u32) -> std::result::Result<(), i32>;
    /// `END_USER_RECOVERY`, served by process `pid`.
    fn end_recovery(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32>;
    /// `UPDATE_SIZE` to `sectors` 512-byte sectors.
    fn update_size(&self, dev_id: u32, sectors: u64) -> std::result::Result<(), i32>;
}

/// The time a step reads and waits.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
    fn sleep(&self, duration: Duration);
}

/// The system's clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

fn command<T>(op: &'static str, dev_id: u32, r: std::result::Result<T, i32>) -> Result<T> {
    r.map_err(|errno| CommandSnafu { op, dev_id, errno }.build())
}

/// Adds a device of `shape` with `flags`, carrying `mark` in its `ublksrv_flags`. The driver
/// drops a flag that it does not know without an error, and a device without its recovery flags
/// serves until its server dies: one that misses a flag asked of it is deleted, and refused.
pub fn add_device(
    control: &dyn ControlCommands,
    shape: DeviceShape,
    flags: u64,
    mark: DeviceMark,
) -> Result<UblkDeviceInfo> {
    let info = UblkDeviceInfo {
        nr_hw_queues: shape.queues,
        queue_depth: shape.queue_depth,
        max_io_buf_bytes: shape.max_io_bytes,
        dev_id: u32::MAX,
        flags,
        ublksrv_flags: mark.value(),
        ..UblkDeviceInfo::default()
    };
    let added = command("ADD_DEV", u32::MAX, control.add(&info))?;
    let dropped = flags & !added.flags;
    if dropped == 0 {
        return Ok(added);
    }
    if let Err(error) = delete_device(control, added.dev_id) {
        tracing::warn!(dev_id = added.dev_id, %error, "a device without its flags cannot be deleted");
    }
    NotTakenSnafu {
        op: "ADD_DEV",
        dev_id: added.dev_id,
        what: format!("the flags {dropped:#x} of {flags:#x}"),
    }
    .fail()
}

/// Sets the parameters of the added device `dev_id` and reads them back: a device whose size or
/// blocks the driver did not take would fail at a read, far from here.
pub fn set_parameters(
    control: &dyn ControlCommands,
    dev_id: u32,
    params: &UblkParams,
) -> Result<()> {
    command("SET_PARAMS", dev_id, control.set_params(dev_id, params))?;
    let taken = command("GET_PARAMS", dev_id, control.params(dev_id))?.basic;
    let asked = params.basic;
    let told = |basic: &UblkParamBasic| {
        (
            basic.dev_sectors,
            basic.logical_bs_shift,
            basic.attrs & UBLK_ATTR_READ_ONLY,
        )
    };
    if told(&taken) == told(&asked) {
        return Ok(());
    }
    NotTakenSnafu {
        op: "SET_PARAMS",
        dev_id,
        what: format!(
            "{} sectors of 2^{} bytes with attributes {:#x}: it has {} of 2^{} with {:#x}",
            asked.dev_sectors,
            asked.logical_bs_shift,
            asked.attrs,
            taken.dev_sectors,
            taken.logical_bs_shift,
            taken.attrs
        ),
    }
    .fail()
}

/// What a start took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartReport {
    /// `START_DEV`s asked again after `ENOMEM`.
    pub enomem_retries: u32,
    /// The time each step of the start took, where a served device's start timed them.
    pub steps: StartSteps,
}

/// The time each step of a device's start took, so a slow start shows where it waited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StartSteps {
    /// `SET_PARAMS`.
    pub params: Duration,
    /// Opening the queues' character device.
    pub open: Duration,
    /// Arming every queue on its ring thread.
    pub arm: Duration,
    /// `START_DEV`, with its asks again after `ENOMEM`.
    pub start: Duration,
    /// Checking the node devtmpfs made.
    pub node: Duration,
}

/// `START_DEV` of an added device whose queues are armed, served by `pid`. An `ENOMEM` (the
/// kernel's per-CPU allocator empty in a burst) leaves the device added and unstarted, so the
/// start asks again up to [`START_ENOMEM_RETRIES`] times, waiting 20 ms more each time.
pub fn start_device(
    control: &dyn ControlCommands,
    clock: &dyn Clock,
    dev_id: u32,
    pid: i32,
) -> Result<StartReport> {
    let mut retries = 0;
    loop {
        match control.start(dev_id, pid) {
            Ok(()) => {
                return Ok(StartReport {
                    enomem_retries: retries,
                    steps: StartSteps::default(),
                });
            }
            Err(ENOMEM) if retries < START_ENOMEM_RETRIES => {
                retries += 1;
                crate::metrics::METRICS.enomem_retries(1);
                clock.sleep(START_ENOMEM_STEP * retries);
            }
            Err(errno) => {
                return CommandSnafu {
                    op: "START_DEV",
                    dev_id,
                    errno,
                }
                .fail();
            }
        }
    }
}

/// What a recovery took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoveryReport {
    /// How long the device took to be quiesced or dead.
    pub quiesce_wait: Duration,
    /// `START_USER_RECOVERY`s asked again after `EBUSY`.
    pub busy_retries: u32,
}

/// The device that a recovery takes back, and for whom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// The device.
    pub dev_id: u32,
    /// The shape it was created with.
    pub expected: DeviceShape,
    /// The process that serves it from now on.
    pub pid: i32,
    /// How long the driver may take to notice that the last server died.
    pub quiesce: Duration,
}

/// Waits until the driver noticed that device `dev_id`'s server died (it is quiesced or dead),
/// looking each 50 ms, at most `most`. Sends no command that changes the device. Answers what the
/// driver says of it, and how long that took.
pub fn wait_quiesced(
    control: &dyn ControlCommands,
    clock: &dyn Clock,
    dev_id: u32,
    most: Duration,
) -> Result<(UblkDeviceInfo, Duration)> {
    let begun = clock.now();
    loop {
        let info = command("GET_DEV_INFO", dev_id, control.info(dev_id))?;
        let waited = clock.now().saturating_duration_since(begun);
        if info.state == UBLK_S_DEV_QUIESCED || info.state == UBLK_S_DEV_DEAD {
            return Ok((info, waited));
        }
        if info.state == UBLK_S_DEV_FAIL_IO || waited >= most {
            return NotQuiescedSnafu {
                dev_id,
                state: info.state,
                waited,
            }
            .fail();
        }
        clock.sleep(RECOVERY_QUIESCE_STEP);
    }
}

/// Takes a started device back in a new process:
///
/// 1. waits until it is quiesced ([`wait_quiesced`]); a dead one was stopped, or never started, and
///    the driver recovers it on no ask;
/// 2. requires the queue count, depth and largest transfer it was created with (the kernel
///    keeps the descriptor area's layout of its creation);
/// 3. `begin`, which records that the device's recovery begins: from the next step on the driver
///    must not be asked for another one, and it does not tell that one had begun;
/// 4. `START_USER_RECOVERY`, asked again on `EBUSY` every 20 ms for at most 5 s, while the dead
///    server's ring still holds the character device;
/// 5. arms every tag of every queue (`arm`);
/// 6. `END_USER_RECOVERY`; the kernel then reissues the held requests.
///
/// A device whose recovery failed is never taken back later: its owner stops it.
pub fn recover_device(
    control: &dyn ControlCommands,
    clock: &dyn Clock,
    recovery: Recovery,
    begin: impl FnOnce() -> Result<()>,
    arm: impl FnOnce() -> Result<()>,
) -> Result<RecoveryReport> {
    let Recovery {
        dev_id,
        expected,
        pid,
        quiesce,
    } = recovery;
    let (info, quiesce_wait) = wait_quiesced(control, clock, dev_id, quiesce)?;
    if info.state == UBLK_S_DEV_DEAD {
        return NotQuiescedSnafu {
            dev_id,
            state: info.state,
            waited: quiesce_wait,
        }
        .fail();
    }
    let actual = DeviceShape::of_info(&info);
    if actual != expected {
        return ShapeMismatchSnafu {
            dev_id,
            expected: expected.to_string(),
            actual: actual.to_string(),
        }
        .fail();
    }
    begin()?;
    let busy_since = clock.now();
    let mut busy_retries = 0;
    loop {
        match control.start_recovery(dev_id) {
            Ok(()) => break,
            Err(EBUSY)
                if clock.now().saturating_duration_since(busy_since) < RECOVERY_BUSY_WAIT =>
            {
                busy_retries += 1;
                clock.sleep(RECOVERY_BUSY_STEP);
            }
            Err(errno) => {
                return CommandSnafu {
                    op: "START_USER_RECOVERY",
                    dev_id,
                    errno,
                }
                .fail();
            }
        }
    }
    arm()?;
    command(
        "END_USER_RECOVERY",
        dev_id,
        control.end_recovery(dev_id, pid),
    )?;
    Ok(RecoveryReport {
        quiesce_wait,
        busy_retries,
    })
}

/// What a teardown took, step by step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TeardownReport {
    /// The wait for a stop's turn.
    pub turn: Duration,
    /// `STOP_DEV`.
    pub stop: Duration,
    /// The queues' joins.
    pub join: Duration,
    /// `DEL_DEV`, which waits for every open of the block device to close.
    pub delete: Duration,
    /// What `STOP_DEV` answered where it failed: the device is deleted all the same.
    pub stop_errno: Option<i32>,
}

/// Takes a device down: `STOP_DEV` while every queue still serves (the kernel completes the
/// requests in flight before it aborts the fetches), then `stopped`, which joins the queues and
/// closes what this process has open, then `DEL_DEV`. Each step runs also where an earlier one
/// failed. An answer means that the device is gone; an error, that it is still there.
///
/// The record by which a new process would take the device back goes before this: the kernel
/// gives a freed ID to the next device it adds, and the record would then name another guest's.
pub fn teardown(
    control: &dyn ControlCommands,
    clock: &dyn Clock,
    dev_id: u32,
    stopped: impl FnOnce(),
) -> Result<TeardownReport> {
    let begun = clock.now();
    let stop_errno = control.stop(dev_id).err();
    let stopped_at = clock.now();
    stopped();
    let joined = clock.now();
    delete_device(control, dev_id)?;
    let deleted = clock.now();
    Ok(TeardownReport {
        turn: Duration::ZERO,
        stop: stopped_at.saturating_duration_since(begun),
        join: joined.saturating_duration_since(stopped_at),
        delete: deleted.saturating_duration_since(joined),
        stop_errno,
    })
}

/// `DEL_DEV`, sent once. The driver takes the device away at once and then waits for its last
/// opener; the ID is free when that one goes, so a second command could meet another device. An
/// interrupted wait and a device that is not there are therefore both an answer.
pub fn delete_device(control: &dyn ControlCommands, dev_id: u32) -> Result<()> {
    match control.delete(dev_id) {
        Err(EINTR | ENODEV) => Ok(()),
        answer => command("DEL_DEV", dev_id, answer),
    }
}

#[cfg(test)]
#[path = "lifecycle.test.rs"]
mod tests;
