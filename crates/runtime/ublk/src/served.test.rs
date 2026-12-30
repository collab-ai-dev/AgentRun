use std::os::unix::fs::FileExt;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use agentrun_ublk_sys::abi::{
    UBLK_F_USER_COPY, UBLK_F_USER_RECOVERY, UBLK_IO_OP_READ, UBLK_S_DEV_LIVE, UBLK_S_DEV_QUIESCED,
    UBLK_U_CMD_DEL_DEV, UBLK_U_CMD_START_DEV, UBLK_U_CMD_STOP_DEV, user_copy_offset,
};

use super::*;
use crate::control::ControlClient;
use crate::control::tests::{FakeDriver, clock, disk};
use crate::lifecycle::add_device;
use crate::mark::DeviceMark;
use crate::worker::tests::{Fake, Memory, WAIT, desc, ring_thread};

/// A device's nodes stood in for by files of a directory: a sparse file for the character
/// device, a plain file for the block node once the "kernel" made it, and the size file.
#[derive(Debug)]
struct FakeNodes {
    dir: tempfile::TempDir,
}

impl FakeNodes {
    fn path(&self, name: String) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The driver made the device's nodes.
    fn make(&self, dev_id: u32) {
        std::fs::write(self.char_device(dev_id), b"").unwrap();
        std::fs::write(self.block_device(dev_id), b"").unwrap();
    }
}

impl DeviceNodes for FakeNodes {
    fn char_device(&self, dev_id: u32) -> String {
        self.path(format!("ublkc{dev_id}")).display().to_string()
    }

    fn block_device(&self, dev_id: u32) -> String {
        self.path(format!("ublkb{dev_id}")).display().to_string()
    }

    fn size_file(&self, dev_id: u32) -> String {
        self.path(format!("size{dev_id}")).display().to_string()
    }

    fn sequence_file(&self, dev_id: u32) -> String {
        self.path(format!("diskseq{dev_id}")).display().to_string()
    }

    fn timeout_file(&self, dev_id: u32) -> String {
        self.path(format!("timeout{dev_id}")).display().to_string()
    }

    fn is_block_node(&self, path: &str) -> bool {
        std::path::Path::new(path).exists()
    }
}

fn caps() -> DeviceCapabilities {
    DeviceCapabilities {
        features: UBLK_F_USER_COPY | UBLK_F_USER_RECOVERY,
        worker_recovery: true,
        user_copy: true,
        update_size: true,
        cachestat: false,
    }
}

/// A device's driver and queues joined as the kernel joins them: a `STOP_DEV` aborts every
/// fetch its queues hold.
struct Host {
    control: ControlClient<Arc<FakeDriver>>,
    driver: Arc<FakeDriver>,
    /// One fake ring a ring thread; a device's queue `q` goes to thread `q`, the least loaded.
    queues: Vec<Fake>,
    rings: RingThreads,
    nodes: Arc<FakeNodes>,
    stop: Arc<AtomicBool>,
    watcher: Option<std::thread::JoinHandle<()>>,
}

impl crate::control::ControlCall for Arc<FakeDriver> {
    fn call(
        &self,
        op: u32,
        cmd: agentrun_ublk_sys::UblkControlCommand,
        buffer: Option<Vec<u8>>,
    ) -> std::result::Result<crate::control::Reply, i32> {
        self.as_ref().call(op, cmd, buffer)
    }
}

impl Host {
    fn new() -> Host {
        let driver = Arc::new(FakeDriver::with_features(caps().features));
        let queues = vec![Fake::default(), Fake::default()];
        let stop = Arc::new(AtomicBool::new(false));
        let watcher = {
            let (driver, queues, stop) = (Arc::clone(&driver), queues.clone(), Arc::clone(&stop));
            let shape = disk().device;
            std::thread::spawn(move || {
                let mut stops = 0;
                while !stop.load(Ordering::SeqCst) {
                    let seen = driver
                        .ops()
                        .iter()
                        .filter(|op| **op == UBLK_U_CMD_STOP_DEV)
                        .count();
                    if seen > stops {
                        stops = seen;
                        for (q_id, fake) in (0..shape.queues).zip(&queues) {
                            for tag in 0..shape.queue_depth {
                                let held = fake.with(|d| d.held.remove(&(q_id, tag)));
                                if let Some(user_data) = held {
                                    fake.with(|d| {
                                        d.done.push_back(agentrun_ublk_sys::IoCompletion {
                                            user_data,
                                            result: agentrun_ublk_sys::abi::UBLK_IO_RES_ABORT,
                                        })
                                    });
                                }
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            })
        };
        Host {
            control: ControlClient::over(Arc::clone(&driver)),
            rings: {
                let queues = queues.clone();
                RingThreads::start(queues.len(), move |n| Ok(ring_thread(&queues[n]))).unwrap()
            },
            driver,
            queues,
            nodes: Arc::new(FakeNodes {
                dir: tempfile::tempdir().unwrap(),
            }),
            stop,
            watcher: Some(watcher),
        }
    }

    fn add(&self) -> UblkDeviceInfo {
        let info = add_device(
            &self.control,
            disk().device,
            caps().add_flags(),
            DeviceMark::new(11).unwrap(),
        )
        .unwrap();
        self.nodes.make(info.dev_id);
        info
    }

    fn bring_up(&self, info: UblkDeviceInfo) -> Result<(ServedDevice, StartReport), Box<Unmade>> {
        ServedDevice::bring_up_on(
            Arc::clone(&self.nodes) as Arc<dyn DeviceNodes>,
            &self.control,
            &clock(),
            Some(&DeviceTurns::new()),
            &self.rings,
            &caps(),
            info,
            disk(),
            Arc::new(BackendSlot::bound(Box::new(Memory::new()))),
        )
    }

    fn held(&self) -> usize {
        self.queues.iter().map(|q| q.with(|d| d.held.len())).sum()
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

fn pid() -> i32 {
    std::process::id() as i32
}

#[test]
fn a_device_is_brought_up_served_resized_and_taken_down() {
    let host = Host::new();
    let info = host.add();
    let (mut device, report) = host.bring_up(info).unwrap();
    assert_eq!(report.enomem_retries, 0);
    assert_eq!(
        host.driver.state(info.dev_id),
        Some((UBLK_S_DEV_LIVE, pid()))
    );
    // Every tag of every queue is armed, the queues spread over the ring threads.
    let shape = disk().device;
    assert_eq!(
        host.held(),
        usize::from(shape.queues) * usize::from(shape.queue_depth)
    );
    assert_eq!(host.rings.queues(), [1, 1]);
    assert_eq!(device.block_path(), host.nodes.block_device(info.dev_id));

    // A read through queue 1 lands at its tag's user-copy offset of the character device.
    host.queues[1].request(1, 3, desc(UBLK_IO_OP_READ, 0, 8));
    assert_eq!(host.queues[1].commit(1, 3, 1), 4096);
    let char_device = std::fs::File::open(host.nodes.char_device(info.dev_id)).unwrap();
    let mut page = vec![1u8; 4096];
    char_device
        .read_exact_at(&mut page, user_copy_offset(1, 3))
        .unwrap();
    assert!(page.iter().all(|b| *b == 0));

    // A resize the size file reads back.
    let grown = disk().size * 2;
    std::fs::write(
        host.nodes.size_file(info.dev_id),
        format!("{}\n", grown / crate::shape::SECTOR),
    )
    .unwrap();
    device.resize(&host.control, grown).unwrap();
    assert_eq!(device.disk().size, grown);
    // A size the kernel did not take is refused and the device keeps its size.
    assert!(device.resize(&host.control, grown * 2).is_err());
    assert_eq!(device.disk().size, grown);

    let mut seen = Vec::new();
    device
        .take_down(&host.control, &clock(), &DeviceTurns::new(), || {
            seen = host.driver.ops()
        })
        .unwrap();
    assert_eq!(
        seen.last(),
        Some(&UBLK_U_CMD_STOP_DEV),
        "what else has the device open is closed between the stop and the delete"
    );
    assert_eq!(host.driver.state(info.dev_id), None);
    let ops = host.driver.ops();
    assert_eq!(
        ops[ops.len() - 2..],
        [UBLK_U_CMD_STOP_DEV, UBLK_U_CMD_DEL_DEV]
    );
    assert_eq!(host.rings.queues().iter().sum::<usize>(), 0);
}

/// A clock that moves on at each look: by nothing at the first, then 1 ms, 2 ms, 3 ms and so
/// on.
struct SteppingClock(parking_lot::Mutex<(std::time::Instant, u64)>);

impl Clock for SteppingClock {
    fn now(&self) -> std::time::Instant {
        let mut held = self.0.lock();
        let (at, looks) = &mut *held;
        *at += Duration::from_millis(*looks);
        *looks += 1;
        *at
    }

    fn sleep(&self, duration: Duration) {
        self.0.lock().0 += duration;
    }
}

#[test]
fn a_served_device_s_start_reports_each_step() {
    let host = Host::new();
    let info = host.add();
    let stepping = SteppingClock(parking_lot::Mutex::new((std::time::Instant::now(), 0)));
    let (device, report) = ServedDevice::bring_up_on(
        Arc::clone(&host.nodes) as Arc<dyn DeviceNodes>,
        &host.control,
        &stepping,
        Some(&DeviceTurns::new()),
        &host.rings,
        &caps(),
        info,
        disk(),
        Arc::new(BackendSlot::bound(Box::new(Memory::new()))),
    )
    .unwrap();
    // Each step is the clock's move between its two looks, in the order the start takes them.
    let ms = Duration::from_millis;
    assert_eq!(
        report.steps,
        StartSteps {
            params: ms(1),
            open: ms(2),
            arm: ms(3),
            start: ms(4),
            node: ms(5),
        }
    );
    device
        .take_down(&host.control, &clock(), &DeviceTurns::new(), || ())
        .unwrap();
    assert_eq!(host.driver.state(info.dev_id), None);
}

#[test]
fn a_start_that_finds_no_node_answers_its_device_and_takes_nothing_down() {
    let host = Host::new();
    let info = host.add();
    std::fs::remove_file(host.nodes.block_device(info.dev_id)).unwrap();
    let unmade = host.bring_up(info).unwrap_err();
    let error = unmade.error;
    assert!(error.to_string().contains("missing"), "{error}");
    assert_eq!(host.driver.ops().last(), Some(&UBLK_U_CMD_START_DEV));
    // Its owner stops and deletes it, every queue ended.
    let device = unmade.device.expect("the started device");
    device
        .take_down(&host.control, &clock(), &DeviceTurns::new(), || ())
        .unwrap();
    let ops = host.driver.ops();
    assert_eq!(
        ops[ops.len() - 2..],
        [UBLK_U_CMD_STOP_DEV, UBLK_U_CMD_DEL_DEV]
    );
    assert_eq!(host.driver.state(info.dev_id), None);
    let deadline = std::time::Instant::now() + WAIT;
    while host.rings.queues().iter().sum::<usize>() > 0 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_refused_start_answers_its_armed_device_and_a_missing_character_device_none() {
    let host = Host::new();
    let info = host.add();
    host.driver.0.lock().refuse.push((UBLK_U_CMD_START_DEV, 22));
    let armed = host
        .bring_up(info)
        .unwrap_err()
        .device
        .expect("the armed device");
    armed
        .take_down(&host.control, &clock(), &DeviceTurns::new(), || ())
        .unwrap();
    assert_eq!(host.driver.state(info.dev_id), None);

    // No character device: nothing is armed or started.
    let info = host.add();
    std::fs::remove_file(host.nodes.char_device(info.dev_id)).unwrap();
    let before = host.driver.ops().len();
    assert!(host.bring_up(info).unwrap_err().device.is_none());
    let after = host.driver.ops();
    assert_eq!(
        after.len(),
        before + 2,
        "only the parameters were set and read back: {after:?}"
    );
}

#[test]
fn a_new_process_takes_a_quiesced_device_back() {
    let host = Host::new();
    let info = host.add();
    let control = &host.control;
    control
        .set_params(info.dev_id, &disk().parameters())
        .unwrap();
    control.start(info.dev_id, 1).unwrap();
    host.driver.quiesce(info.dev_id);
    assert_eq!(
        host.driver.state(info.dev_id),
        Some((UBLK_S_DEV_QUIESCED, 1))
    );
    let (device, report) = ServedDevice::recover_on(
        Arc::clone(&host.nodes) as Arc<dyn DeviceNodes>,
        control,
        &clock(),
        &host.rings,
        &caps(),
        info,
        disk(),
        Arc::new(BackendSlot::bound(Box::new(Memory::new()))),
        || Ok(()),
    )
    .unwrap();
    assert_eq!(report.busy_retries, 0);
    assert_eq!(
        host.driver.state(info.dev_id),
        Some((UBLK_S_DEV_LIVE, pid()))
    );
    let shape = disk().device;
    assert_eq!(
        host.held(),
        usize::from(shape.queues) * usize::from(shape.queue_depth)
    );
    device
        .take_down(control, &clock(), &DeviceTurns::new(), || ())
        .unwrap();
}

/// The driver's rule that a recovery starts only while no process holds the character device:
/// its node is made only by `START_USER_RECOVERY`, so an open before the recovery finds none.
struct OpenedAfterStart<'a> {
    inner: &'a dyn ControlCommands,
    nodes: &'a FakeNodes,
}

impl ControlCommands for OpenedAfterStart<'_> {
    fn features(&self) -> std::result::Result<u64, i32> {
        self.inner.features()
    }
    fn add(&self, info: &UblkDeviceInfo) -> std::result::Result<UblkDeviceInfo, i32> {
        self.inner.add(info)
    }
    fn info(&self, dev_id: u32) -> std::result::Result<UblkDeviceInfo, i32> {
        self.inner.info(dev_id)
    }
    fn set_params(
        &self,
        dev_id: u32,
        params: &agentrun_ublk_sys::UblkParams,
    ) -> std::result::Result<(), i32> {
        self.inner.set_params(dev_id, params)
    }
    fn params(&self, dev_id: u32) -> std::result::Result<agentrun_ublk_sys::UblkParams, i32> {
        self.inner.params(dev_id)
    }
    fn start(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32> {
        self.inner.start(dev_id, pid)
    }
    fn stop(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.inner.stop(dev_id)
    }
    fn delete(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.inner.delete(dev_id)
    }
    fn start_recovery(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.inner.start_recovery(dev_id)?;
        std::fs::write(self.nodes.char_device(dev_id), b"").unwrap();
        Ok(())
    }
    fn end_recovery(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32> {
        self.inner.end_recovery(dev_id, pid)
    }
    fn update_size(&self, dev_id: u32, sectors: u64) -> std::result::Result<(), i32> {
        self.inner.update_size(dev_id, sectors)
    }
}

#[test]
fn a_recovery_opens_the_character_device_only_once_the_driver_started_it() {
    let host = Host::new();
    let info = host.add();
    let control = &host.control;
    control
        .set_params(info.dev_id, &disk().parameters())
        .unwrap();
    control.start(info.dev_id, 1).unwrap();
    host.driver.quiesce(info.dev_id);
    // The dead server's character device is gone until the recovery starts.
    std::fs::remove_file(host.nodes.char_device(info.dev_id)).unwrap();
    let opened_after = OpenedAfterStart {
        inner: control,
        nodes: &host.nodes,
    };
    let (device, report) = ServedDevice::recover_on(
        Arc::clone(&host.nodes) as Arc<dyn DeviceNodes>,
        &opened_after,
        &clock(),
        &host.rings,
        &caps(),
        info,
        disk(),
        Arc::new(BackendSlot::bound(Box::new(Memory::new()))),
        || Ok(()),
    )
    .unwrap();
    assert_eq!(report.busy_retries, 0);
    assert_eq!(
        host.driver.state(info.dev_id),
        Some((UBLK_S_DEV_LIVE, pid()))
    );
    device
        .take_down(control, &clock(), &DeviceTurns::new(), || ())
        .unwrap();
}

#[test]
fn the_kernels_nodes_are_named_by_the_device() {
    assert_eq!(KernelNodes.char_device(3), "/dev/ublkc3");
    assert_eq!(KernelNodes.block_device(3), "/dev/ublkb3");
    assert_eq!(KernelNodes.size_file(3), "/sys/block/ublkb3/size");
    assert_eq!(KernelNodes.sequence_file(3), "/sys/block/ublkb3/diskseq");
    assert_eq!(
        KernelNodes.timeout_file(3),
        "/sys/block/ublkb3/queue/io_timeout"
    );
    assert!(!KernelNodes.is_block_node("/"));
}
