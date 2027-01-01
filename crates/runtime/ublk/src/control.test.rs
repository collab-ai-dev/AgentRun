use std::collections::BTreeMap;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{
    UBLK_F_USER_COPY, UBLK_F_USER_RECOVERY, UBLK_PARAM_TYPE_BASIC, UBLK_S_DEV_DEAD,
    UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED,
};
use parking_lot::Mutex;

use super::*;
use crate::lifecycle::{
    Clock, Recovery, add_device, delete_device, recover_device, start_device, teardown,
};
use crate::mark::DeviceMark;
use crate::shape::{DeviceShape, DiskShape};

const ENOENT: i32 = 2;
const ENOMEM: i32 = 12;
const EACCES: i32 = 13;
const EBUSY: i32 = 16;
const EEXIST: i32 = 17;
const ENODEV: i32 = 19;
const EINVAL: i32 = 22;

#[derive(Default)]
pub(crate) struct Driver {
    features: u64,
    devices: BTreeMap<u32, (UblkDeviceInfo, UblkParams)>,
    /// Each command's op and device.
    commands: Vec<(u32, u32)>,
    /// Errnos the next command of an op answers.
    pub(crate) refuse: Vec<(u32, i32)>,
    /// Answers `GET_FEATURES` with a buffer this short.
    short_features: bool,
}

/// The kernel's ublk driver stood in for, command by command: devices added, given
/// parameters, started, stopped, quiesced, recovered and deleted, each command checked against
/// the device's state and its buffer against the length the driver reads or writes.
#[derive(Default)]
pub(crate) struct FakeDriver(pub(crate) Mutex<Driver>);

fn buffer_of(buffer: Option<Vec<u8>>, len: usize) -> std::result::Result<Vec<u8>, i32> {
    match buffer {
        Some(buffer) if buffer.len() == len => Ok(buffer),
        _ => Err(EINVAL),
    }
}

impl ControlCall for FakeDriver {
    fn call(
        &self,
        op: u32,
        cmd: UblkControlCommand,
        buffer: Option<Vec<u8>>,
    ) -> std::result::Result<Reply, i32> {
        let mut driver = self.0.lock();
        driver.commands.push((op, cmd.dev_id));
        if let Some(at) = driver.refuse.iter().position(|(o, _)| *o == op) {
            let (_, errno) = driver.refuse.remove(at);
            return Err(errno);
        }
        if op == UBLK_U_CMD_GET_FEATURES {
            let mut buffer = buffer_of(buffer, usize::from(UBLK_FEATURES_LEN))?;
            buffer.copy_from_slice(&driver.features.to_ne_bytes());
            if driver.short_features {
                buffer.truncate(4);
            }
            return Ok((0, Some(buffer)));
        }
        if op == UBLK_U_CMD_ADD_DEV {
            let buffer = buffer_of(buffer, UBLK_DEVICE_INFO_LEN)?;
            let mut info = UblkDeviceInfo::decode(&buffer).ok_or(EINVAL)?;
            if info.dev_id != cmd.dev_id {
                return Err(EINVAL);
            }
            let id = if info.dev_id == u32::MAX {
                (0..)
                    .find(|id| !driver.devices.contains_key(id))
                    .ok_or(ENOMEM)?
            } else if driver.devices.contains_key(&info.dev_id) {
                return Err(EEXIST);
            } else {
                info.dev_id
            };
            info.dev_id = id;
            info.state = UBLK_S_DEV_DEAD;
            info.ublksrv_pid = -1;
            driver.devices.insert(id, (info, UblkParams::default()));
            return Ok((0, Some(info.encode().to_vec())));
        }
        let (info, params) = driver.devices.get_mut(&cmd.dev_id).ok_or(ENODEV)?;
        match op {
            UBLK_U_CMD_GET_DEV_INFO => {
                buffer_of(buffer, UBLK_DEVICE_INFO_LEN)?;
                Ok((0, Some(info.encode().to_vec())))
            }
            UBLK_U_CMD_SET_PARAMS => {
                if info.state == UBLK_S_DEV_LIVE {
                    return Err(EACCES);
                }
                let buffer = buffer_of(buffer, UBLK_PARAMS_LEN)?;
                *params = UblkParams::decode(&buffer).ok_or(EINVAL)?;
                Ok((0, None))
            }
            UBLK_U_CMD_GET_PARAMS => {
                buffer_of(buffer, UBLK_PARAMS_LEN)?;
                Ok((0, Some(params.encode().to_vec())))
            }
            UBLK_U_CMD_START_DEV => {
                if info.state != UBLK_S_DEV_DEAD {
                    return Err(EEXIST);
                }
                if params.types & UBLK_PARAM_TYPE_BASIC == 0 {
                    return Err(EINVAL);
                }
                info.state = UBLK_S_DEV_LIVE;
                info.ublksrv_pid = cmd.data as i32;
                Ok((0, None))
            }
            UBLK_U_CMD_STOP_DEV => {
                info.state = UBLK_S_DEV_DEAD;
                Ok((0, None))
            }
            UBLK_U_CMD_DEL_DEV => {
                driver.devices.remove(&cmd.dev_id);
                Ok((0, None))
            }
            UBLK_U_CMD_START_USER_RECOVERY => {
                if info.state != UBLK_S_DEV_QUIESCED && info.state != UBLK_S_DEV_DEAD {
                    return Err(EBUSY);
                }
                Ok((0, None))
            }
            UBLK_U_CMD_END_USER_RECOVERY => {
                info.state = UBLK_S_DEV_LIVE;
                info.ublksrv_pid = cmd.data as i32;
                Ok((0, None))
            }
            UBLK_U_CMD_UPDATE_SIZE => {
                params.basic.dev_sectors = cmd.data;
                Ok((0, None))
            }
            _ => Err(EINVAL),
        }
    }
}

impl FakeDriver {
    pub(crate) fn with_features(features: u64) -> Self {
        FakeDriver(Mutex::new(Driver {
            features,
            ..Driver::default()
        }))
    }

    pub(crate) fn ops(&self) -> Vec<u32> {
        self.0.lock().commands.iter().map(|(op, _)| *op).collect()
    }

    pub(crate) fn state(&self, dev_id: u32) -> Option<(u16, i32)> {
        self.0
            .lock()
            .devices
            .get(&dev_id)
            .map(|(info, _)| (info.state, info.ublksrv_pid))
    }

    /// The device's server dies: the driver quiesces it.
    pub(crate) fn quiesce(&self, dev_id: u32) {
        if let Some((info, _)) = self.0.lock().devices.get_mut(&dev_id) {
            info.state = UBLK_S_DEV_QUIESCED;
        }
    }
}

/// A clock that never sleeps: each sleep moves it on.
pub(crate) struct TestClock(Mutex<Instant>);

impl Clock for TestClock {
    fn now(&self) -> Instant {
        *self.0.lock()
    }

    fn sleep(&self, duration: Duration) {
        *self.0.lock() += duration;
    }
}

pub(crate) fn clock() -> TestClock {
    TestClock(Mutex::new(Instant::now()))
}

pub(crate) fn disk() -> DiskShape {
    DiskShape {
        device: DeviceShape {
            queues: 2,
            queue_depth: 16,
            max_io_bytes: 128 << 10,
        },
        size: 64 << 20,
        block_size: 4096,
        read_only: false,
        discard: true,
    }
}

#[test]
fn a_device_goes_round_add_params_start_stop_delete_as_the_driver_takes_it() {
    let client = ControlClient::over(FakeDriver::with_features(
        UBLK_F_USER_COPY | UBLK_F_USER_RECOVERY,
    ));
    assert_eq!(
        client.features().unwrap(),
        UBLK_F_USER_COPY | UBLK_F_USER_RECOVERY
    );
    let mark = DeviceMark::new(0xfeed).unwrap();
    let disk = disk();
    let info = add_device(&client, disk.device, UBLK_F_USER_COPY, mark).unwrap();
    assert_eq!(info.dev_id, 0);
    assert_eq!(info.ublksrv_flags, 0xfeed);
    assert_eq!(info.nr_hw_queues, 2);
    // A second device takes the next free ID.
    let second = add_device(&client, disk.device, UBLK_F_USER_COPY, mark).unwrap();
    assert_eq!(second.dev_id, 1);

    // A start before the parameters is refused by the driver.
    assert!(start_device(&client, &clock(), 0, 77).is_err());
    client.set_params(0, &disk.parameters()).unwrap();
    assert_eq!(
        client.params(0).unwrap().basic.dev_sectors,
        disk.size / crate::shape::SECTOR
    );
    let report = start_device(&client, &clock(), 0, 77).unwrap();
    assert_eq!(report.enomem_retries, 0);
    assert_eq!(client.call_state(0), Some((UBLK_S_DEV_LIVE, 77)));
    // A live device takes no new parameters; its size changes by UPDATE_SIZE.
    assert_eq!(client.set_params(0, &disk.parameters()), Err(EACCES));
    client.update_size(0, 4096).unwrap();
    assert_eq!(client.params(0).unwrap().basic.dev_sectors, 4096);

    teardown(&client, &clock(), 0, || ()).unwrap();
    assert_eq!(client.call_state(0), None);
    delete_device(&client, 1).unwrap();
    let ops = client.call_ops();
    assert_eq!(
        ops[ops.len() - 3..],
        [UBLK_U_CMD_STOP_DEV, UBLK_U_CMD_DEL_DEV, UBLK_U_CMD_DEL_DEV]
    );
    assert_eq!(client.info(1), Err(ENODEV));
}

impl ControlClient<FakeDriver> {
    fn call_state(&self, dev_id: u32) -> Option<(u16, i32)> {
        self.call.state(dev_id)
    }

    fn call_ops(&self) -> Vec<u32> {
        self.call.ops()
    }
}

#[test]
fn a_start_asks_again_after_the_drivers_enomem() {
    let client = ControlClient::over(FakeDriver::default());
    let disk = disk();
    let info = add_device(&client, disk.device, 0, DeviceMark::new(1).unwrap()).unwrap();
    client.set_params(info.dev_id, &disk.parameters()).unwrap();
    client.call.0.lock().refuse.extend([
        (UBLK_U_CMD_START_DEV, ENOMEM),
        (UBLK_U_CMD_START_DEV, ENOMEM),
    ]);
    let clock = clock();
    let before = clock.now();
    let report = start_device(&client, &clock, info.dev_id, 9).unwrap();
    assert_eq!(report.enomem_retries, 2);
    assert!(clock.now() > before);
    assert_eq!(client.call_state(info.dev_id), Some((UBLK_S_DEV_LIVE, 9)));
}

#[test]
fn a_new_process_takes_a_quiesced_device_back_by_recovery() {
    let client = ControlClient::over(FakeDriver::with_features(UBLK_F_USER_RECOVERY));
    let disk = disk();
    let info = add_device(
        &client,
        disk.device,
        UBLK_F_USER_RECOVERY,
        DeviceMark::new(3).unwrap(),
    )
    .unwrap();
    client.set_params(info.dev_id, &disk.parameters()).unwrap();
    start_device(&client, &clock(), info.dev_id, 100).unwrap();
    client.call.quiesce(info.dev_id);
    // The dead server's ring still holds the device for a moment: EBUSY, asked again.
    client
        .call
        .0
        .lock()
        .refuse
        .push((UBLK_U_CMD_START_USER_RECOVERY, EBUSY));
    let mut armed = false;
    let recovery = Recovery {
        dev_id: info.dev_id,
        expected: disk.device,
        pid: 200,
        quiesce: Duration::from_secs(40),
    };
    let arm = || {
        armed = true;
        Ok(())
    };
    let report = recover_device(&client, &clock(), recovery, || Ok(()), arm).unwrap();
    assert!(armed);
    assert_eq!(report.busy_retries, 1);
    assert_eq!(client.call_state(info.dev_id), Some((UBLK_S_DEV_LIVE, 200)));
    // Another shape cannot take it.
    client.call.quiesce(info.dev_id);
    let other = Recovery {
        expected: DeviceShape {
            queues: 3,
            ..disk.device
        },
        ..recovery
    };
    assert!(recover_device(&client, &clock(), other, || Ok(()), || Ok(())).is_err());
    assert_eq!(
        client.call_state(info.dev_id).map(|s| s.0),
        Some(UBLK_S_DEV_QUIESCED)
    );
}

#[test]
fn an_answer_that_breaks_the_drivers_contract_is_eproto() {
    let client = ControlClient::over(FakeDriver::default());
    client.call.0.lock().short_features = true;
    assert_eq!(client.features(), Err(EPROTO));
    // A refusal is the driver's errno.
    client
        .call
        .0
        .lock()
        .refuse
        .push((UBLK_U_CMD_GET_DEV_INFO, ENOENT));
    assert_eq!(client.info(0), Err(ENOENT));
    assert_eq!(client.params(42), Err(ENODEV));
}

/// The kernel's control ring stood in for: each command runs on the fake driver as it is
/// queued and completes at the next wait; a poll completes once its descriptor is readable.
struct FakeRing {
    driver: Arc<FakeDriver>,
    done: VecDeque<ControlCompletion>,
    polls: Vec<u64>,
    /// Every token a poll was queued under.
    polled: Vec<u64>,
    doorbell: UnixStream,
    /// Looks for room that find none.
    full: Arc<AtomicUsize>,
    /// Enterings that the kernel refuses for now, a command in flight or not.
    busy: Arc<AtomicUsize>,
    /// A ring that can no longer be entered once a command is in flight.
    broken: Arc<AtomicBool>,
}

/// Takes one of `count`; false once none is left.
fn take_one(count: &AtomicUsize) -> bool {
    count
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
        .is_ok()
}

impl ControlRingOps for FakeRing {
    fn has_room(&mut self) -> bool {
        !take_one(&self.full)
    }

    fn push(
        &mut self,
        op: u32,
        cmd: UblkControlCommand,
        buffer: Option<Vec<u8>>,
        token: u64,
    ) -> io::Result<()> {
        let (result, buffer) = match self.driver.call(op, cmd, buffer) {
            Ok((result, buffer)) => (result, buffer),
            Err(errno) => (-errno, None),
        };
        self.done.push_back(ControlCompletion {
            token,
            result,
            buffer,
        });
        Ok(())
    }

    fn push_poll(&mut self, _fd: &Arc<OwnedFd>, token: u64) -> io::Result<()> {
        self.polls.push(token);
        self.polled.push(token);
        Ok(())
    }

    fn submit_and_wait(&mut self, want: usize) -> io::Result<usize> {
        if take_one(&self.busy) {
            let kinds = [io::ErrorKind::ResourceBusy, io::ErrorKind::WouldBlock];
            return Err(kinds[self.busy.load(Ordering::SeqCst) % 2].into());
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            // A broken ring fails the wait of a command in flight.
            let commands = self
                .done
                .iter()
                .any(|done| !self.polled.contains(&done.token));
            if self.broken.load(Ordering::SeqCst) && commands {
                return Err(io::Error::other("the ring is gone"));
            }
            if self.done.len() >= want {
                return Ok(self.done.len());
            }
            // The fake takes the wake's bytes itself; the thread's drain then finds none.
            let mut bytes = [0u8; 64];
            if !self.polls.is_empty()
                && matches!(std::io::Read::read(&mut &self.doorbell, &mut bytes), Ok(n) if n > 0)
            {
                for token in self.polls.drain(..) {
                    self.done.push_back(ControlCompletion {
                        token,
                        result: 1,
                        buffer: None,
                    });
                }
                continue;
            }
            if Instant::now() > deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn reap(&mut self) -> Option<ControlCompletion> {
        self.done.pop_front()
    }
}

struct Started {
    thread: ControlThread,
    driver: Arc<FakeDriver>,
    full: Arc<AtomicUsize>,
    busy: Arc<AtomicUsize>,
    /// The first ring's and the second's.
    broken: [Arc<AtomicBool>; 2],
}

/// A control thread over a fake ring, and over a second one once the first broke: callers write
/// one end of a socket, the ring polls the other, as one eventfd serves both on Linux.
fn started() -> Started {
    let (notify, poll) = UnixStream::pair().unwrap();
    notify.set_nonblocking(true).unwrap();
    poll.set_nonblocking(true).unwrap();
    let driver = Arc::new(FakeDriver::with_features(UBLK_F_USER_COPY));
    let full = Arc::new(AtomicUsize::new(0));
    let busy = Arc::new(AtomicUsize::new(0));
    let broken = [(); 2].map(|()| Arc::new(AtomicBool::new(false)));
    let ring = |broken: &Arc<AtomicBool>| FakeRing {
        driver: Arc::clone(&driver),
        done: VecDeque::new(),
        polls: Vec::new(),
        polled: Vec::new(),
        doorbell: poll.try_clone().unwrap(),
        full: Arc::clone(&full),
        busy: Arc::clone(&busy),
        broken: Arc::clone(broken),
    };
    let (first, second) = (ring(&broken[0]), ring(&broken[1]));
    let thread = ControlThread::start(
        first,
        Arc::new(OwnedFd::from(notify)),
        Arc::new(OwnedFd::from(poll)),
        move || Ok(second),
    )
    .unwrap();
    Started {
        thread,
        driver,
        full,
        busy,
        broken,
    }
}

#[test]
fn the_control_thread_carries_each_command_and_its_answer() {
    let Started { thread, driver, .. } = started();
    assert_eq!(thread.features().unwrap(), UBLK_F_USER_COPY);
    let disk = disk();
    let info = add_device(
        &thread,
        disk.device,
        UBLK_F_USER_COPY,
        DeviceMark::new(5).unwrap(),
    )
    .unwrap();
    thread.set_params(info.dev_id, &disk.parameters()).unwrap();
    start_device(&thread, &clock(), info.dev_id, 4242).unwrap();
    assert_eq!(driver.state(info.dev_id), Some((UBLK_S_DEV_LIVE, 4242)));
    // Callers on several threads at once each get their own answer.
    let thread = Arc::new(thread);
    let callers: Vec<_> = (0..8)
        .map(|_| {
            let thread = Arc::clone(&thread);
            std::thread::spawn(move || thread.info(info.dev_id).unwrap().ublksrv_pid)
        })
        .collect();
    for caller in callers {
        assert_eq!(caller.join().unwrap(), 4242);
    }
    assert_eq!(thread.info(99), Err(ENODEV));
    teardown(thread.as_ref(), &clock(), info.dev_id, || ()).unwrap();
    assert_eq!(driver.state(info.dev_id), None);
}

#[test]
fn a_ring_that_is_full_or_busy_for_now_fails_no_command() {
    let Started {
        thread, full, busy, ..
    } = started();
    let thread = Arc::new(thread);
    for (looks, refusals) in [(1, 0), (0, 3), (5, 5)] {
        full.store(looks, Ordering::SeqCst);
        busy.store(refusals, Ordering::SeqCst);
        let callers: Vec<_> = (0..8)
            .map(|_| {
                let thread = Arc::clone(&thread);
                std::thread::spawn(move || thread.features())
            })
            .collect();
        for caller in callers {
            assert_eq!(caller.join().unwrap(), Ok(UBLK_F_USER_COPY));
        }
        // A few callers may share one entering of the ring: more of them use up the rest.
        while full.load(Ordering::SeqCst) + busy.load(Ordering::SeqCst) > 0 {
            assert_eq!(thread.features(), Ok(UBLK_F_USER_COPY));
        }
    }
    assert!(!thread.is_lost());
}

#[test]
fn a_broken_ring_is_replaced_once_and_a_second_break_is_told() {
    let Started { thread, broken, .. } = started();
    assert_eq!(thread.features().unwrap(), UBLK_F_USER_COPY);
    broken[0].store(true, Ordering::SeqCst);
    // Whether the command in the broken ring ran is not known; the next ones are carried on.
    assert_eq!(thread.features(), Err(EPROTO));
    for _ in 0..3 {
        assert_eq!(thread.features().unwrap(), UBLK_F_USER_COPY);
    }
    assert!(!thread.is_lost());
    broken[1].store(true, Ordering::SeqCst);
    assert_eq!(thread.features(), Err(EPROTO));
    assert!(thread.is_lost());
    // The thread is gone: nothing carries a command now.
    assert_eq!(thread.features(), Err(ESHUTDOWN));
}
