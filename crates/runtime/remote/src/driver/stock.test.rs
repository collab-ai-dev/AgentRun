use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_node_channel::remote::v1::DeviceRecovery;
use agentrun_ublk::{
    BlockBacking, ControlCommands, DeviceMark, DeviceShape, DeviceTurns, MarkFile,
};
use agentrun_ublk_sys::UblkDeviceInfo;
use agentrun_ublk_sys::abi::{UBLK_F_USER_COPY, UBLK_S_DEV_DEAD};
use parking_lot::Mutex;

use super::*;
use crate::driver::{DevicePlane, PlaneDevice};
use crate::error::Result;
use crate::records::backing::DeviceRecord;
use crate::service::StockRelease;
use crate::testkit::stock::{FLAGS, Kernel, MEMORY, Node, caps};

const OTHER: DeviceShape = DeviceShape {
    queue_depth: 256,
    ..DeviceShape::DEFAULT
};

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A mark another process held and let go: its file stays, unlocked.
fn gone_mark(marks: &Path) -> DeviceMark {
    let file = MarkFile::create(marks).unwrap();
    file.mark()
}

#[test]
fn a_start_takes_a_stocked_device_its_record_first() {
    let node = Node::new();
    let stock = node.open(node.settings(3));
    until("the stock fills", || stock.available(MEMORY) == 3);
    let before = node.kernel.adds.load(Ordering::Relaxed);
    let info = stock.supply(MEMORY).unwrap();
    assert!(!node.records().contains_key(&info.dev_id));
    assert!(node.kernel.holds(info.dev_id));
    assert_eq!(info.ublksrv_flags, node.mark().value());
    // The take added nothing; the refill adds the one taken back.
    until("the refill adds the taken device back", || {
        stock.available(MEMORY) == 3
    });
    assert_eq!(node.kernel.adds.load(Ordering::Relaxed), before + 1);
    assert_eq!(stock.target(MEMORY), 3);
    stock.close();
}

#[test]
fn a_start_that_finds_none_adds_its_own_and_raises_the_target() {
    let node = Node::new();
    let stock = node.open(node.settings(0));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(node.kernel.count(), 0);
    let info = stock.supply(MEMORY).unwrap();
    assert!(node.kernel.holds(info.dev_id));
    // The start's own device is never recorded (the refill records the one it adds).
    assert!(!node.records().contains_key(&info.dev_id));
    assert_eq!(stock.target(MEMORY), 1);
    until("the raised target is filled", || {
        stock.available(MEMORY) == 1
    });
    stock.close();
}

#[test]
fn refills_record_each_device_under_the_mark() {
    let node = Node::new();
    let stock = node.open(node.settings(4));
    until("the stock fills", || node.records().len() == 4);
    let mark = node.mark();
    for (dev_id, text) in node.records() {
        assert_eq!(text, mark.file_name());
        let info = node.kernel.info(dev_id).unwrap();
        assert_eq!(info.ublksrv_flags, mark.value());
        assert_eq!(info.flags, caps().add_flags());
        assert_eq!(info.state, UBLK_S_DEV_DEAD);
    }
    stock.close();
}

#[test]
fn a_successor_takes_a_gone_marks_recorded_devices_before_any_add() {
    let node = Node::new();
    let old = gone_mark(&node.marks);
    let devices: Vec<u32> = (0..3)
        .map(|_| node.kernel.add_as(MEMORY, old.value(), FLAGS))
        .collect();
    for &dev_id in &devices {
        node.record(dev_id, old);
    }
    let stock = node.open(node.settings(3));
    // Taken at the opening, before any refill ran.
    assert_eq!(stock.available(MEMORY), 3);
    assert!(stock.keeps_mark(old));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(node.kernel.adds.load(Ordering::Relaxed), 0);
    assert_eq!(node.kernel.count(), 3);
    // A take hands one of them out, its record first.
    let info = stock.supply(MEMORY).unwrap();
    assert!(devices.contains(&info.dev_id));
    assert!(!node.records().contains_key(&info.dev_id));
    // The kept mark's file stays: its devices are this process's now.
    assert!(node.mark_file(old));
    stock.close();
}

#[test]
fn a_live_predecessors_devices_are_neither_taken_nor_swept() {
    let node = Node::new();
    let live = MarkFile::create(&node.marks).unwrap();
    let dev_id = node.kernel.add_as(MEMORY, live.mark().value(), FLAGS);
    node.record(dev_id, live.mark());
    let stock = node.open(node.settings(1));
    until("the refill adds its own", || stock.available(MEMORY) == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert!(node.kernel.holds(dev_id));
    assert!(node.records().contains_key(&dev_id));
    assert!(!stock.keeps_mark(live.mark()));
    stock.close();
}

#[test]
fn the_sweep_deletes_only_unstarted_devices_of_gone_marks_once_no_start_runs() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let live = MarkFile::create(&node.marks).unwrap();
    let cut_off = node.kernel.add_as(MEMORY, gone.value(), FLAGS);
    let started = node.kernel.add_as(MEMORY, gone.value(), FLAGS);
    node.kernel.start_as(started, 4242);
    let unmarked = node.kernel.add_as(MEMORY, 0, FLAGS);
    let living = node.kernel.add_as(MEMORY, live.mark().value(), FLAGS);
    let no_file = node
        .kernel
        .add_as(MEMORY, DeviceMark::new(0xfeed).unwrap().value(), FLAGS);
    let start = node.turns.begin_start();
    let stock = node.open(node.settings(0));
    std::thread::sleep(Duration::from_millis(300));
    assert!(node.kernel.holds(cut_off), "a deletion waits out a start");
    drop(start);
    until("the sweep deletes the cut-off add", || {
        !node.kernel.holds(cut_off)
    });
    for dev_id in [started, unmarked, living, no_file] {
        assert!(
            node.kernel.holds(dev_id),
            "device {dev_id} is not the sweep's"
        );
    }
    // A started device still carries the gone mark: its file stays.
    assert!(node.mark_file(gone));
    stock.close();
}

#[test]
fn a_gone_marks_file_goes_once_no_device_carries_it() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let unborne = gone_mark(&node.marks);
    // Not added alike: not taken over, swept.
    let dev_id = node.kernel.add_as(MEMORY, gone.value(), UBLK_F_USER_COPY);
    node.record(dev_id, gone);
    let other = node.kernel.add_as(OTHER, gone.value(), UBLK_F_USER_COPY);
    node.record(other, gone);
    let stock = node.open(node.settings(0));
    until("the sweep deletes the gone mark's devices", || {
        node.kernel.carrying(gone).is_empty()
    });
    until("the gone marks' files go", || {
        !node.mark_file(gone) && !node.mark_file(unborne)
    });
    until("their records go", || node.records().is_empty());
    assert!(node.mark_file(node.mark()));
    stock.close();
}

#[test]
fn devices_the_opening_did_not_keep_are_swept_under_the_kept_mark() {
    let node = Node::new();
    let old = gone_mark(&node.marks);
    let alike = node.kernel.add_as(MEMORY, old.value(), FLAGS);
    let unlike = node.kernel.add_as(MEMORY, old.value(), UBLK_F_USER_COPY);
    let invalid = node.kernel.add_as(
        DeviceShape {
            max_io_bytes: 1000,
            ..DeviceShape::DEFAULT
        },
        old.value(),
        FLAGS,
    );
    for dev_id in [alike, unlike, invalid] {
        node.record(dev_id, old);
    }
    let stock = node.open(node.settings(1));
    assert_eq!(stock.available(MEMORY), 1);
    assert!(stock.keeps_mark(old));
    until("the sweep deletes what the opening did not keep", || {
        !node.kernel.holds(unlike) && !node.kernel.holds(invalid)
    });
    assert!(node.kernel.holds(alike));
    assert!(node.mark_file(old));
    let records = node.records();
    assert!(records.contains_key(&alike));
    assert!(!records.contains_key(&unlike) && !records.contains_key(&invalid));
    stock.close();
}

#[test]
fn a_restart_takes_over_the_stocked_devices_of_every_shape() {
    let node = Node::new();
    let old = gone_mark(&node.marks);
    let disk = DeviceShape {
        queues: 2,
        ..DeviceShape::DEFAULT
    };
    let memory: Vec<u32> = (0..2)
        .map(|_| node.kernel.add_as(MEMORY, old.value(), FLAGS))
        .collect();
    let disks: Vec<u32> = (0..3)
        .map(|_| node.kernel.add_as(disk, old.value(), FLAGS))
        .collect();
    let all: Vec<u32> = memory.iter().chain(&disks).copied().collect();
    for &dev_id in &all {
        node.record(dev_id, old);
    }
    // The memory devices are started ahead (no floor), and the disks' floor waits for their
    // first start: neither shape has a target at the opening.
    let mut settings = node.settings(0);
    settings.disk = disk;
    settings.disk_floor = 3;
    let stock = node.open(settings);
    assert!(stock.keeps_mark(old));
    assert_eq!(stock.available(MEMORY), 2);
    assert_eq!(stock.available(disk), 3);
    std::thread::sleep(Duration::from_millis(300));
    for &dev_id in &all {
        assert!(node.kernel.holds(dev_id), "device {dev_id} is deleted");
        assert!(node.records().contains_key(&dev_id));
    }
    assert_eq!(node.kernel.adds.load(Ordering::Relaxed), 0);
    // The disks' first start takes one, and their floor counts the ones held.
    let info = stock.supply(disk).unwrap();
    assert!(disks.contains(&info.dev_id));
    assert_eq!(stock.target(disk), 3);
    until("the refill adds the taken device back", || {
        stock.available(disk) == 3
    });
    assert_eq!(node.kernel.adds.load(Ordering::Relaxed), 1);
    // A start ahead takes an adopted memory device.
    let ahead = stock.supply_ahead(MEMORY).unwrap();
    assert!(memory.contains(&ahead.dev_id));
    stock.close();
}

#[test]
fn a_held_mark_is_waited_for_and_a_mark_with_no_file_is_never_touched() {
    let node = Node::new();
    // A predecessor whose lock a fork's copy of its descriptor holds a moment longer.
    let held = MarkFile::create(&node.marks).unwrap();
    let late = held.mark();
    let late_device = node.kernel.add_as(MEMORY, late.value(), FLAGS);
    node.record(late_device, late);
    // A mark whose file is gone.
    let lost = DeviceMark::new(0xfeed).unwrap();
    let lost_device = node.kernel.add_as(MEMORY, lost.value(), FLAGS);
    node.record(lost_device, lost);
    let letting_go = std::thread::spawn(move || {
        std::thread::sleep(agentrun_ublk::MARK_LOCK_GAP / 2);
        drop(held);
    });
    let stock = node.open(node.settings(1));
    letting_go.join().unwrap();
    assert!(stock.keeps_mark(late), "the held mark is waited for");
    assert!(node.kernel.holds(late_device));
    assert!(!stock.keeps_mark(lost));
    // The mark with no file: its record goes, its device stays.
    assert!(!node.records().contains_key(&lost_device));
    std::thread::sleep(Duration::from_millis(200));
    assert!(node.kernel.holds(lost_device));
    stock.close();
}

#[test]
fn a_host_with_no_device_limit_counts_none_and_refills() {
    let node = Node::new();
    let class_dir = node.dir.path().join("class");
    std::fs::create_dir_all(&class_dir).unwrap();
    std::fs::write(class_dir.join("ublkc7"), "").unwrap();
    let limit_file = node.dir.path().join("ublks_max");
    // The driver states no limit: the host counts none, and still counts its devices.
    let room = room_at(&limit_file, &class_dir).unwrap();
    assert_eq!((room.limit, room.count), (NO_LIMIT, 1));
    assert!(room.refill_allowed());
    std::fs::write(&limit_file, "64\n").unwrap();
    assert_eq!(room_at(&limit_file, &class_dir).unwrap().limit, 64);
    std::fs::remove_file(&limit_file).unwrap();
    let stock = open_on(&node, &limit_file, &class_dir, node.settings(3));
    until("the stock fills", || stock.available(MEMORY) == 3);
    stock.close();

    // A count that fails reads as a full host: no refill adds.
    let node = Node::new();
    let not_a_dir = node.dir.path().join("class");
    std::fs::write(&not_a_dir, "").unwrap();
    assert!(room_at(&limit_file, &not_a_dir).is_err());
    let stock = open_on(&node, &limit_file, &not_a_dir, node.settings(3));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(node.kernel.adds.load(Ordering::Relaxed), 0);
    assert_eq!(stock.available(MEMORY), 0);
    stock.close();
}

/// A host whose driver states its limit in `limit_file` and lists its devices in `class_dir`.
#[derive(Debug)]
struct Files {
    kernel: Arc<Kernel>,
    limit_file: PathBuf,
    class_dir: PathBuf,
}

impl HostDevices for Files {
    fn devices(&self) -> agentrun_ublk::Result<Vec<u32>> {
        HostDevices::devices(self.kernel.as_ref())
    }

    fn room(&self) -> agentrun_ublk::Result<HostRoom> {
        room_at(&self.limit_file, &self.class_dir)
    }
}

/// `node`'s stock over a host counted from `limit_file` and `class_dir`.
fn open_on(
    node: &Node,
    limit_file: &Path,
    class_dir: &Path,
    settings: StockSettings,
) -> Arc<PlaneStock> {
    PlaneStock::open(
        StockParts {
            control: Arc::clone(&node.kernel) as Arc<dyn ControlCommands>,
            turns: Arc::clone(&node.turns),
            caps: caps(),
            mark: node.mark(),
            mark_dir: node.marks.clone(),
            host: Arc::new(Files {
                kernel: Arc::clone(&node.kernel),
                limit_file: limit_file.to_path_buf(),
                class_dir: class_dir.to_path_buf(),
            }),
        },
        settings,
    )
}

#[test]
fn a_deletion_waits_out_the_settle_after_a_start() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    // Not recorded: not taken over, the sweep's.
    let cut_off = node.kernel.add_as(MEMORY, gone.value(), FLAGS);
    let settle = Duration::from_millis(400);
    let mut settings = node.settings(0);
    settings.policy.yield_after_start = settle;
    let start = node.turns.begin_start();
    let stock = node.open(settings);
    std::thread::sleep(Duration::from_millis(100));
    assert!(node.kernel.holds(cut_off), "no deletion while a start runs");
    let ended = Instant::now();
    drop(start);
    until("the sweep deletes the cut-off add", || {
        !node.kernel.holds(cut_off)
    });
    assert!(
        ended.elapsed() >= settle,
        "the deletion waited out the settle after the start"
    );
    stock.close();
}

/// Starts that overlap, so one always runs, until dropped.
struct EndlessStarts(
    Arc<std::sync::atomic::AtomicBool>,
    Vec<std::thread::JoinHandle<()>>,
);

impl EndlessStarts {
    fn begin(turns: &Arc<DeviceTurns>) -> Self {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let threads = (0..2)
            .map(|half| {
                let (turns, stop) = (Arc::clone(turns), Arc::clone(&stop));
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(10 * half));
                    while !stop.load(Ordering::Relaxed) {
                        let start = turns.begin_start();
                        std::thread::sleep(Duration::from_millis(20));
                        drop(start);
                    }
                })
            })
            .collect();
        EndlessStarts(stop, threads)
    }
}

impl Drop for EndlessStarts {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
        for thread in self.1.drain(..) {
            let _ = thread.join();
        }
    }
}

#[test]
fn starts_that_never_pause_hold_the_sweep_up_for_its_bound_alone() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let dead: Vec<u32> = (0..8)
        .map(|_| node.kernel.add_as(MEMORY, gone.value(), FLAGS))
        .collect();
    let starts = EndlessStarts::begin(&node.turns);
    let mut settings = node.settings(0);
    settings.pass_yield = Duration::from_millis(500);
    let began = Instant::now();
    let stock = node.open(settings);
    until("the sweep deletes the gone process's devices", || {
        dead.iter().all(|dev_id| !node.kernel.holds(*dev_id))
    });
    let took = began.elapsed();
    // The pass's bound, then one wait for each of the other devices.
    assert!(took >= Duration::from_millis(500 + 7 * 100), "{took:?}");
    drop(starts);
    stock.close();
}

#[test]
fn a_stop_ends_a_deletions_wait_at_once() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let dead = node.kernel.add_as(MEMORY, gone.value(), FLAGS);
    let start = node.turns.begin_start();
    let stock = node.open(node.settings(0));
    std::thread::sleep(Duration::from_millis(50));
    let began = Instant::now();
    stock.close();
    assert!(began.elapsed() < Duration::from_secs(2));
    assert!(node.kernel.holds(dead), "the next process sweeps it");
    drop(start);
}

#[test]
fn a_release_deletes_everything_and_stocks_none_again() {
    let node = Node::new();
    let stock = node.open(node.settings(3));
    until("the stock fills", || stock.available(MEMORY) == 3);
    assert_eq!(StockRelease::release(stock.as_ref()).unwrap(), 3);
    assert_eq!(node.kernel.count(), 0);
    assert!(node.records().is_empty());
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(node.kernel.count(), 0, "a released stock is not refilled");
    // A start adds its own.
    let info = stock.supply(MEMORY).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(node.kernel.count(), 1);
    assert!(node.kernel.holds(info.dev_id));
    stock.close();
}

#[test]
fn a_stop_leaves_everything_for_the_next_process() {
    let mut node = Node::new();
    let stock = node.open(node.settings(3));
    until("the stock fills", || stock.available(MEMORY) == 3);
    let started = Instant::now();
    StockRelease::close(stock.as_ref());
    assert!(started.elapsed() <= STOP_WAIT + Duration::from_millis(500));
    // A take during the stop still hands out a stocked device; no refill adds it back.
    let taken = stock.supply(MEMORY).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(node.kernel.count(), 3);
    assert_eq!(node.records().len(), 2);
    drop(stock);
    // The next process takes the two left over.
    let first = node.mark();
    node.restart();
    let next = node.open(node.settings(2));
    assert_eq!(next.available(MEMORY), 2);
    assert!(next.keeps_mark(first));
    assert!(node.kernel.holds(taken.dev_id));
    next.close();
}

#[test]
fn a_shape_past_the_refilled_ones_adds_its_own_and_raises_no_target() {
    let node = Node::new();
    let mut settings = node.settings(1);
    settings.max_shapes = 1;
    let stock = node.open(settings);
    until("the stock fills", || stock.available(MEMORY) == 1);
    let info = stock.supply(OTHER).unwrap();
    assert_eq!(info.queue_depth, OTHER.queue_depth);
    assert_eq!(stock.target(OTHER), 0);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(node.kernel.count(), 2);
    stock.close();
}

#[test]
fn the_disks_floor_comes_with_their_first_start_where_the_shapes_differ() {
    let node = Node::new();
    let disk = DeviceShape {
        queues: 2,
        ..DeviceShape::DEFAULT
    };
    let mut settings = node.settings(1);
    settings.disk = disk;
    settings.disk_floor = 2;
    let stock = node.open(settings);
    until("the memory devices fill", || stock.available(MEMORY) == 1);
    assert_eq!(stock.target(disk), 0);
    stock.supply(disk).unwrap();
    // The floor, and the miss's one more.
    assert_eq!(stock.target(disk), 3);
    until("the disks fill", || stock.available(disk) == 3);
    stock.close();
}

#[test]
fn a_failed_add_backs_off_and_the_stock_fills_once_adds_succeed() {
    let node = Node::new();
    node.kernel.fail_adds.store(true, Ordering::Relaxed);
    let stock = node.open(node.settings(2));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(node.kernel.count(), 0);
    node.kernel.fail_adds.store(false, Ordering::Relaxed);
    until("the stock fills after the back-off", || {
        stock.available(MEMORY) == 2
    });
    stock.close();
}

/// A plane over the kernel whose starts fail where asked.
#[derive(Debug)]
struct Added {
    kernel: Arc<Kernel>,
    turns: Arc<DeviceTurns>,
    fail: bool,
    /// Whether each start saw itself counted as a start.
    counted: Mutex<Vec<bool>>,
}

#[derive(Debug)]
struct Started(u32);

impl PlaneDevice for Started {
    fn dev_id(&self) -> u32 {
        self.0
    }
    fn block_path(&self) -> PathBuf {
        PathBuf::from(format!("/dev/ublkb{}", self.0))
    }
    fn failed(&self) -> bool {
        false
    }
    fn in_flight(&self) -> u64 {
        0
    }
    fn open_block(&self) -> Result<std::os::fd::OwnedFd> {
        Err(crate::error::RemoteError::refused("no node", false))
    }
    fn take_down(self: Box<Self>) -> Result<()> {
        Ok(())
    }
    fn leave(self: Box<Self>) {}
}

impl AddedPlane for Added {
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
        self.counted.lock().push(self.turns.starting());
        if self.fail {
            return Err(crate::error::RemoteError::refused("the start failed", true));
        }
        self.kernel.start_as(info.dev_id, 1);
        Ok(Box::new(Started(info.dev_id)))
    }
    fn recover(
        &self,
        _record: &DeviceRecord,
        _backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        Err(crate::error::RemoteError::refused("no recovery", false))
    }
    fn recovery(&self) -> DeviceRecovery {
        DeviceRecovery::FailIo
    }
}

#[derive(Debug)]
struct Empty;

impl BlockBacking for Empty {
    fn size(&self) -> u64 {
        4096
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
fn a_stocked_start_counts_as_a_start_and_a_device_it_did_not_start_is_deleted() {
    let node = Node::new();
    let stock = node.open(node.settings(1));
    until("the stock fills", || stock.available(MEMORY) == 1);
    let failing = StockedPlane::new(
        Arc::new(Added {
            kernel: Arc::clone(&node.kernel),
            turns: Arc::clone(&node.turns),
            fail: true,
            counted: Mutex::new(Vec::new()),
        }),
        Arc::clone(&stock),
        None,
    );
    let stocked: Vec<u32> = node.records().keys().copied().collect();
    assert!(failing.bring_up(MEMORY, 4096, Box::new(Empty)).is_err());
    assert_eq!(failing.plane().counted.lock().as_slice(), &[true]);
    assert!(
        !node.kernel.holds(stocked[0]),
        "the unstarted device is deleted"
    );
    let serving = StockedPlane::new(
        Arc::new(Added {
            kernel: Arc::clone(&node.kernel),
            turns: Arc::clone(&node.turns),
            fail: false,
            counted: Mutex::new(Vec::new()),
        }),
        Arc::clone(&stock),
        None,
    );
    let device = serving.bring_up(MEMORY, 4096, Box::new(Empty)).unwrap();
    assert!(node.kernel.holds(device.dev_id()));
    assert!(serving.stock().is_some());
    stock.close();
}

/// What a start that fails leaves at its device's ID.
#[derive(Clone, Copy, Debug)]
enum Left {
    /// The start's own device, unstarted: nothing took it down.
    Own,
    /// Nothing: the start's take-down deleted its device.
    Nothing,
    /// Another process's unstarted device of the mark, recorded: the freed ID was handed on.
    Another(DeviceMark),
}

/// A plane over the kernel whose every start fails, leaving `left` at the device's ID.
#[derive(Debug)]
struct Failing {
    kernel: Arc<Kernel>,
    turns: Arc<DeviceTurns>,
    records: PathBuf,
    left: Left,
    /// The device each start was given.
    given: Mutex<Vec<u32>>,
}

impl AddedPlane for Failing {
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
        self.given.lock().push(info.dev_id);
        match self.left {
            Left::Own => {}
            Left::Nothing => {
                let _ = self.kernel.delete(info.dev_id);
            }
            Left::Another(mark) => {
                let _ = self.kernel.delete(info.dev_id);
                self.kernel.devices.lock().insert(
                    info.dev_id,
                    UblkDeviceInfo {
                        ublksrv_flags: mark.value(),
                        ..info
                    },
                );
                std::fs::create_dir_all(&self.records).unwrap();
                std::fs::write(self.records.join(info.dev_id.to_string()), mark.file_name())
                    .unwrap();
            }
        }
        Err(crate::error::RemoteError::refused("START_DEV failed", true))
    }
    fn recover(
        &self,
        _record: &DeviceRecord,
        _backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        Err(crate::error::RemoteError::refused("no recovery", false))
    }
    fn recovery(&self) -> DeviceRecovery {
        DeviceRecovery::FailIo
    }
}

#[test]
fn a_device_its_start_did_not_start_is_deleted_only_under_its_own_mark() {
    let node = Node::new();
    let stock = node.open(node.settings(0));
    // No refill adds beside the starts.
    stock.signal_stop();
    let failing = |left| {
        StockedPlane::new(
            Arc::new(Failing {
                kernel: Arc::clone(&node.kernel),
                turns: Arc::clone(&node.turns),
                records: node.records.clone(),
                left,
                given: Mutex::new(Vec::new()),
            }),
            Arc::clone(&stock),
            None,
        )
    };

    // Another process's unstarted device now has the ID: neither it nor its record is touched.
    let other = MarkFile::create(&node.marks).unwrap();
    let plane = failing(Left::Another(other.mark()));
    assert!(plane.bring_up(MEMORY, 4096, Box::new(Empty)).is_err());
    let given = plane.plane().given.lock()[0];
    assert!(node.kernel.holds(given), "another mark's device is left");
    assert_eq!(
        node.kernel.info(given).unwrap().ublksrv_flags,
        other.mark().value()
    );
    assert_eq!(
        node.records().get(&given),
        Some(&other.mark().file_name()),
        "its record is left"
    );

    // The start's own device, still unstarted under this process's mark: it is deleted.
    let plane = failing(Left::Own);
    assert!(plane.bring_up(MEMORY, 4096, Box::new(Empty)).is_err());
    let given = plane.plane().given.lock()[0];
    assert!(
        !node.kernel.holds(given),
        "the start's own device is deleted"
    );

    // Its take-down deleted it already: nothing more is deleted, and nothing fails.
    let before = node.kernel.count();
    let plane = failing(Left::Nothing);
    let error = plane.bring_up(MEMORY, 4096, Box::new(Empty)).unwrap_err();
    assert!(error.to_string().contains("START_DEV failed"), "{error}");
    assert_eq!(node.kernel.count(), before);
    assert!(!node.kernel.holds(plane.plane().given.lock()[0]));
    stock.close();
}
