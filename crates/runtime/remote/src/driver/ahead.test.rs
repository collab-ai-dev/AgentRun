use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_ublk::{BlockBacking, ControlCommands, DeviceShape, DeviceTurns, MarkFile};
use agentrun_ublk_sys::UblkDeviceInfo;
use agentrun_ublk_sys::abi::UBLK_S_DEV_LIVE;

use super::*;
use crate::driver::stock::{AddedPlane, StockedPlane};
use crate::driver::{DevicePlane, PlaneDevice};
use crate::error::{RemoteError, Result};
use crate::records::backing::DeviceRecord;
use crate::testkit::stock::{Kernel, MEMORY, Node};

/// A plane over the fake kernel that starts devices fenced.
#[derive(Debug)]
struct Fakes {
    kernel: Arc<Kernel>,
    turns: Arc<DeviceTurns>,
    fail_resize: Arc<AtomicBool>,
}

#[derive(Debug)]
struct Fenced {
    dev_id: u32,
    size: u64,
    kernel: Arc<Kernel>,
    fail_resize: Arc<AtomicBool>,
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
        self.kernel.start_as(info.dev_id, 1);
        Ok(Box::new(Fenced {
            dev_id: info.dev_id,
            size,
            kernel: Arc::clone(&self.kernel),
            fail_resize: Arc::clone(&self.fail_resize),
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
    let plane = Arc::new(Fakes {
        kernel: Arc::clone(&node.kernel),
        turns: Arc::clone(&node.turns),
        fail_resize: Arc::new(AtomicBool::new(false)),
    });
    let stock = node.open(node.settings(0));
    let ahead = StartedAhead::open(
        Arc::clone(&plane) as Arc<dyn AheadPlane>,
        Arc::clone(&stock),
        AheadSettings {
            kinds: if memory > 0 {
                vec![(MEMORY, memory)]
            } else {
                Vec::new()
            },
            records: records_dir(node),
        },
    );
    Ahead {
        plane,
        stock,
        ahead,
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
