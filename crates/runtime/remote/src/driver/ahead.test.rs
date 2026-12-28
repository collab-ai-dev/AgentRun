use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_ublk::{
    BlockBacking, ControlCommands, DeviceMark, DeviceShape, DeviceTurns, MarkFile,
};
use agentrun_ublk_sys::UblkDeviceInfo;
use agentrun_ublk_sys::abi::UBLK_S_DEV_LIVE;

use super::*;
use crate::driver::stock::{AddedPlane, StockedPlane};
use crate::driver::{DevicePlane, PlaneDevice};
use crate::error::{RemoteError, Result};
use crate::records::backing::DeviceRecord;
use crate::testkit::stock::{Kernel, MEMORY, Node};

/// What a start ahead that fails leaves at its device's ID.
#[derive(Clone, Copy, Debug)]
enum Failed {
    /// Nothing: its take-down deleted the device.
    Nothing,
    /// Another process's unstarted device of the mark, recorded: the freed ID was handed on.
    Another(DeviceMark),
}

/// A plane over the fake kernel that starts devices fenced.
#[derive(Debug)]
struct Fakes {
    kernel: Arc<Kernel>,
    turns: Arc<DeviceTurns>,
    fail_resize: Arc<AtomicBool>,
    /// The resizes its devices took.
    resizes: Arc<AtomicU32>,
    /// Where set, every start fails, leaving this at its ID.
    fail_start: Option<Failed>,
    /// The records' directory, where another process records the device it added.
    records: PathBuf,
    failed: std::sync::atomic::AtomicU32,
}

#[derive(Debug)]
struct Fenced {
    dev_id: u32,
    size: u64,
    kernel: Arc<Kernel>,
    fail_resize: Arc<AtomicBool>,
    resizes: Arc<AtomicU32>,
}

#[derive(Debug)]
struct Bound {
    dev_id: u32,
}

impl PlaneDevice for Bound {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }
    fn block_path(&self) -> PathBuf {
        PathBuf::from(format!("/dev/ublkb{}", self.dev_id))
    }
    fn failed(&self) -> bool {
        false
    }
    fn in_flight(&self) -> u64 {
        0
    }
    fn open_block(&self) -> Result<std::os::fd::OwnedFd> {
        Err(RemoteError::refused("no node", false))
    }
    fn take_down(self: Box<Self>) -> Result<()> {
        Ok(())
    }
    fn leave(self: Box<Self>) {}
}

impl FencedDevice for Fenced {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn resize(&mut self, size: u64) -> Result<()> {
        if self.fail_resize.load(Ordering::Relaxed) {
            return Err(RemoteError::refused("UPDATE_SIZE failed", true));
        }
        self.size = size;
        self.resizes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn bind(self: Box<Self>, _backing: Box<dyn BlockBacking>) -> Box<dyn PlaneDevice> {
        Box::new(Bound {
            dev_id: self.dev_id,
        })
    }
    fn retire(self: Box<Self>) -> Result<()> {
        let _ = self.kernel.stop(self.dev_id);
        self.kernel
            .delete(self.dev_id)
            .map_err(|errno| RemoteError::refused(format!("errno {errno}"), false))
    }
}

impl AddedPlane for Fakes {
    fn mark(&self) -> u64 {
        0
    }
    fn turns(&self) -> &Arc<DeviceTurns> {
        &self.turns
    }
    fn bring_up_added(
        &self,
        info: UblkDeviceInfo,
        _shape: DeviceShape,
        _size: u64,
        _backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        self.kernel.start_as(info.dev_id, 1);
        Ok(Box::new(Bound {
            dev_id: info.dev_id,
        }))
    }
    fn recover(
        &self,
        _record: &DeviceRecord,
        _backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        Err(RemoteError::refused("no recovery", false))
    }
    fn recovery(&self) -> DeviceRecovery {
        DeviceRecovery::FailIo
    }
}

impl AheadPlane for Fakes {
    fn start_fenced(
        &self,
        info: UblkDeviceInfo,
        _shape: DeviceShape,
        size: u64,
    ) -> Result<Box<dyn FencedDevice>> {
        let _start = self.turns.begin_start();
        if let Some(failed) = self.fail_start {
            let _ = self.kernel.delete(info.dev_id);
            if let Failed::Another(mark) = failed {
                self.kernel.devices.lock().insert(
                    info.dev_id,
                    UblkDeviceInfo {
                        ublksrv_flags: mark.value(),
                        ublksrv_pid: -1,
                        ..info
                    },
                );
                std::fs::write(self.records.join(info.dev_id.to_string()), mark.file_name())
                    .unwrap();
            }
            self.failed.fetch_add(1, Ordering::SeqCst);
            return Err(RemoteError::refused("START_DEV failed", true));
        }
        self.kernel.start_as(info.dev_id, 1);
        Ok(Box::new(Fenced {
            dev_id: info.dev_id,
            size,
            kernel: Arc::clone(&self.kernel),
            fail_resize: Arc::clone(&self.fail_resize),
            resizes: Arc::clone(&self.resizes),
        }))
    }
}

struct Ahead {
    plane: Arc<Fakes>,
    stock: Arc<PlaneStock>,
    ahead: Arc<StartedAhead>,
}

impl Ahead {
    fn close(&self) {
        self.ahead.close();
        self.stock.close();
    }
}

fn records_dir(node: &Node) -> PathBuf {
    node.dir.path().join(STARTED_DIR)
}

fn open(node: &Node, memory: u32) -> Ahead {
    open_failing(node, memory, None)
}

fn open_failing(node: &Node, memory: u32, fail_start: Option<Failed>) -> Ahead {
    let plane = fakes(node, fail_start);
    let stock = node.open(node.settings(0));
    let ahead = StartedAhead::open(
        Arc::clone(&plane) as Arc<dyn AheadPlane>,
        Arc::clone(&stock),
        ahead_settings(node, memory),
    );
    Ahead {
        plane,
        stock,
        ahead,
    }
}

/// [`StartedAhead::open_where_needed`] over `node`: none where it has no work.
fn open_where_needed(node: &Node, memory: u32) -> Option<Ahead> {
    let plane = fakes(node, None);
    let stock = node.open(node.settings(0));
    let opened = StartedAhead::open_where_needed(
        Arc::clone(&plane) as Arc<dyn AheadPlane>,
        Arc::clone(&stock),
        ahead_settings(node, memory),
    );
    match opened {
        Some(ahead) => Some(Ahead {
            plane,
            stock,
            ahead,
        }),
        None => {
            stock.close();
            None
        }
    }
}

fn fakes(node: &Node, fail_start: Option<Failed>) -> Arc<Fakes> {
    Arc::new(Fakes {
        kernel: Arc::clone(&node.kernel),
        turns: Arc::clone(&node.turns),
        fail_resize: Arc::new(AtomicBool::new(false)),
        resizes: Arc::new(AtomicU32::new(0)),
        fail_start,
        records: records_dir(node),
        failed: std::sync::atomic::AtomicU32::new(0),
    })
}

fn ahead_settings(node: &Node, memory: u32) -> AheadSettings {
    AheadSettings {
        kinds: if memory > 0 {
            vec![(MEMORY, memory)]
        } else {
            Vec::new()
        },
        records: records_dir(node),
    }
}

fn records(node: &Node) -> Vec<u32> {
    let mut ids: Vec<u32> = std::fs::read_dir(records_dir(node))
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok())
                .collect()
        })
        .unwrap_or_default();
    ids.sort_unstable();
    ids
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_kind_is_started_ahead_fenced_at_the_nominal_size_and_recorded() {
    let node = Node::new();
    let ahead = open(&node, 2);
    until("two devices are started ahead", || {
        ahead.ahead.kept(MEMORY) == 2
    });
    assert_eq!(ahead.ahead.sizes(), vec![NOMINAL_BYTES; 2]);
    let recorded = records(&node);
    assert_eq!(recorded.len(), 2);
    for dev_id in recorded {
        let info = node.kernel.info(dev_id).unwrap();
        assert_eq!(info.state, UBLK_S_DEV_LIVE);
        assert_eq!(info.ublksrv_flags, node.mark().value());
        let text = std::fs::read_to_string(records_dir(&node).join(dev_id.to_string())).unwrap();
        assert_eq!(text, node.mark().file_name());
    }
    ahead.close();
}

#[test]
fn no_device_is_started_ahead_while_a_start_runs() {
    let node = Node::new();
    let start = node.turns.begin_start();
    let ahead = open(&node, 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(ahead.ahead.kept(MEMORY), 0);
    assert_eq!(node.kernel.count(), 0);
    drop(start);
    until("the device is started once no start runs", || {
        ahead.ahead.kept(MEMORY) == 1
    });
    ahead.close();
}

#[test]
fn a_take_resizes_a_kept_device_its_record_first_and_the_next_starts_at_that_size() {
    let node = Node::new();
    let ahead = open(&node, 1);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    let size = 64 << 20;
    let device = ahead.ahead.take(MEMORY, size).unwrap();
    assert_eq!(device.size(), size);
    assert!(!records(&node).contains(&device.dev_id()));
    until("the next is started at the size the shape last had", || {
        ahead.ahead.sizes() == vec![size]
    });
    ahead.close();
}

#[test]
fn starts_takes_misses_and_the_resize_time_are_counted() {
    let node = Node::new();
    let start = node.turns.begin_start();
    let ahead = open(&node, 1);
    let misses = METRICS.device_ahead_misses_total.value();
    assert!(ahead.ahead.take(MEMORY, 8 << 20).is_none());
    assert!(
        METRICS.device_ahead_misses_total.value() > misses,
        "a take of a kept shape that found none is a miss"
    );
    let (starts, takes, resized) = (
        METRICS.device_ahead_starts_total.value(),
        METRICS.device_ahead_takes_total.value(),
        METRICS.device_ahead_resize_micros_total.value(),
    );
    drop(start);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    assert!(METRICS.device_ahead_starts_total.value() > starts);
    assert!(ahead.ahead.take(MEMORY, 8 << 20).is_some());
    assert!(METRICS.device_ahead_takes_total.value() > takes);
    assert!(METRICS.device_ahead_resize_micros_total.value() >= resized);
    ahead.close();
}

#[test]
fn a_take_whose_resize_fails_stops_the_device_and_counts_it() {
    let node = Node::new();
    let ahead = open(&node, 1);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    let kept = records(&node)[0];
    let before = METRICS.device_ahead_resize_failures_total.value();
    ahead.plane.fail_resize.store(true, Ordering::Relaxed);
    assert!(ahead.ahead.take(MEMORY, 8 << 20).is_none());
    assert!(!node.kernel.holds(kept), "the device is stopped");
    assert!(METRICS.device_ahead_resize_failures_total.value() > before);
    ahead.close();
}

#[test]
fn a_size_of_no_whole_started_blocks_or_an_unkept_shape_is_not_taken() {
    let node = Node::new();
    let ahead = open(&node, 1);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    assert!(ahead.ahead.take(MEMORY, 3 * 4096 + 512).is_none());
    let other = DeviceShape {
        queue_depth: 256,
        ..MEMORY
    };
    assert!(ahead.ahead.take(other, 8 << 20).is_none());
    assert_eq!(ahead.ahead.kept(MEMORY), 1);
    ahead.close();
}

#[test]
fn a_release_stops_every_kept_device_and_starts_none_again() {
    let node = Node::new();
    let ahead = open(&node, 3);
    until("three devices are started", || {
        ahead.ahead.kept(MEMORY) == 3
    });
    assert_eq!(ahead.ahead.release(), 3);
    assert_eq!(node.kernel.count(), 0);
    assert!(records(&node).is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(node.kernel.count(), 0, "a released keeper starts none");
    ahead.close();
}

#[test]
fn a_close_leaves_the_kept_devices_and_the_next_process_stops_them() {
    let mut node = Node::new();
    let ahead = open(&node, 2);
    until("two devices are started", || ahead.ahead.kept(MEMORY) == 2);
    ahead.close();
    drop(ahead);
    let left = records(&node);
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|&dev_id| node.kernel.holds(dev_id)));
    node.restart();
    let next = open(&node, 0);
    until("the sweep stops the gone process's devices", || {
        left.iter().all(|&dev_id| !node.kernel.holds(dev_id))
    });
    until("their records go", || records(&node).is_empty());
    next.close();
}

#[test]
fn a_release_waits_for_the_devices_that_a_gone_process_left() {
    let mut node = Node::new();
    let ahead = open(&node, 2);
    until("two devices are started", || ahead.ahead.kept(MEMORY) == 2);
    ahead.close();
    drop(ahead);
    let left = records(&node);
    assert_eq!(left.len(), 2);
    node.restart();
    // Killed, started and released at once: when the release answers, nothing is left.
    let next = open(&node, 0);
    next.ahead.release();
    assert!(left.iter().all(|&dev_id| !node.kernel.holds(dev_id)));
    assert!(records(&node).is_empty());
    assert!(next.ahead.unswept().is_empty());
    next.close();
}

#[test]
fn a_node_that_keeps_no_kind_still_stops_what_a_gone_process_started_ahead() {
    let mut node = Node::new();
    assert!(
        open_where_needed(&node, 0).is_none(),
        "no kind kept and no record left: nothing to open"
    );
    assert!(!records_dir(&node).exists(), "nor a directory made");
    let ahead = open(&node, 2);
    until("two devices are started", || ahead.ahead.kept(MEMORY) == 2);
    ahead.close();
    drop(ahead);
    let left = records(&node);
    assert_eq!(left.len(), 2);
    node.restart();
    // The next process keeps no kind: its sweep still runs.
    let next = open_where_needed(&node, 0).expect("records were left");
    until("the sweep stops the gone process's devices", || {
        left.iter().all(|&dev_id| !node.kernel.holds(dev_id))
    });
    until("their records go", || records(&node).is_empty());
    assert_eq!(next.ahead.kept(MEMORY), 0, "none is started ahead");
    next.close();
}

#[test]
fn a_live_processes_started_devices_are_left() {
    let node = Node::new();
    let live = MarkFile::create(&node.marks).unwrap();
    let dev_id = node
        .kernel
        .add_as(MEMORY, live.mark().value(), crate::testkit::stock::FLAGS);
    node.kernel.start_as(dev_id, 77);
    std::fs::create_dir_all(records_dir(&node)).unwrap();
    std::fs::write(
        records_dir(&node).join(dev_id.to_string()),
        live.mark().file_name(),
    )
    .unwrap();
    let next = open(&node, 0);
    std::thread::sleep(Duration::from_millis(200));
    assert!(node.kernel.holds(dev_id));
    assert_eq!(records(&node), vec![dev_id]);
    next.close();
}

#[derive(Debug)]
struct Empty;

impl BlockBacking for Empty {
    fn size(&self) -> u64 {
        8 << 20
    }
    fn read_at(
        &self,
        _offset: u64,
        _buf: &mut [u8],
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        Ok(())
    }
}

#[test]
fn a_stocked_plane_takes_a_device_started_ahead_before_the_stock() {
    let node = Node::new();
    let ahead = open(&node, 1);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    let kept = records(&node)[0];
    let plane = StockedPlane::new(
        Arc::clone(&ahead.plane),
        Arc::clone(&ahead.stock),
        Some(Arc::clone(&ahead.ahead)),
    );
    let device = plane.bring_up(MEMORY, 8 << 20, Box::new(Empty)).unwrap();
    assert_eq!(device.dev_id(), kept);
    // A release answers the devices of both.
    until("another is started ahead", || ahead.ahead.kept(MEMORY) == 1);
    let released = plane.stock().unwrap().release().unwrap();
    assert_eq!(released, 1);
    ahead.close();
}

#[test]
fn a_failed_start_ahead_leaves_no_device_and_no_record() {
    // Its take-down deleted the device: nothing is at its ID, and its record goes.
    let node = Node::new();
    let ahead = open_failing(&node, 1, Some(Failed::Nothing));
    until("a start ahead fails", || {
        ahead.plane.failed.load(Ordering::SeqCst) >= 1
    });
    until("its record goes", || records(&node).is_empty());
    assert_eq!(node.kernel.count(), 0);
    ahead.close();

    // The freed ID names another process's unstarted device by the time the start fails: the
    // device and the record the other process wrote of it are left as they are.
    let node = Node::new();
    let other = MarkFile::create(&node.marks).unwrap();
    let ahead = open_failing(&node, 1, Some(Failed::Another(other.mark())));
    until("a start ahead fails", || {
        ahead.plane.failed.load(Ordering::SeqCst) >= 1
    });
    std::thread::sleep(Duration::from_millis(100));
    let reused = node.kernel.carrying(other.mark());
    assert_eq!(reused.len(), 1);
    assert_eq!(records(&node), reused);
    let text = std::fs::read_to_string(records_dir(&node).join(reused[0].to_string())).unwrap();
    assert_eq!(text, other.mark().file_name());
    assert!(node.kernel.carrying(node.mark()).is_empty());
    ahead.close();
}

#[test]
fn a_take_prefers_a_device_of_its_size() {
    let node = Node::new();
    let ahead = open(&node, 2);
    until("two devices are started", || ahead.ahead.kept(MEMORY) == 2);
    // A take of another size resizes the newest, and the next starts at that size: one device
    // of each size is kept.
    let large = 4 * NOMINAL_BYTES;
    let first = ahead.ahead.take(MEMORY, large).unwrap();
    assert_eq!(first.size(), large);
    until("the next is started at the larger size", || {
        let mut sizes = ahead.ahead.sizes();
        sizes.sort_unstable();
        sizes == vec![NOMINAL_BYTES, large]
    });
    let resized = ahead.plane.resizes.load(Ordering::SeqCst);
    assert_eq!(resized, 1);
    // The older device is of the size asked: it is taken, not the newest resized.
    let taken = ahead.ahead.take(MEMORY, NOMINAL_BYTES).unwrap();
    assert_eq!(taken.size(), NOMINAL_BYTES);
    assert_eq!(ahead.plane.resizes.load(Ordering::SeqCst), resized);
    assert!(ahead.ahead.sizes().contains(&large));
    ahead.close();
}

#[test]
fn the_settings_keep_a_kind_for_each_count_and_nothing_of_none() {
    let node = Node::new();
    let disk = DeviceShape {
        queues: 2,
        ..MEMORY
    };
    let mut stock = node.settings(0);
    stock.disk = disk;
    let caps = agentrun_ublk::DeviceCapabilities {
        update_size: true,
        cachestat: true,
        ..crate::testkit::stock::caps()
    };
    let mut pool = agentrun_node_config::UblkPoolSettings::default();
    pool.memory.low_watermark = 4;
    pool.disk.low_watermark = 2;
    let settings = AheadSettings::new(&pool, &stock, &caps, node.dir.path());
    assert_eq!(settings.kinds, vec![(MEMORY, 4), (disk, 2)]);
    assert!(settings.keeps(MEMORY) && settings.keeps(disk));
    // A count of 0 keeps no kind: a start of its shape is no miss.
    pool.disk.low_watermark = 0;
    let settings = AheadSettings::new(&pool, &stock, &caps, node.dir.path());
    assert_eq!(settings.kinds, vec![(MEMORY, 4)]);
    assert!(!settings.keeps(disk));
    // Counts of 0 alone keep nothing, and nothing is started ahead.
    pool.memory.low_watermark = 0;
    let settings = AheadSettings::new(&pool, &stock, &caps, node.dir.path());
    assert!(settings.kinds.is_empty());
}
