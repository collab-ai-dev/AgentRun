use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_ublk::{ControlCommands, DeviceShape, MarkFile};
use agentrun_ublk_sys::abi::UBLK_S_DEV_LIVE;

use super::*;
use crate::driver::DevicePlane;
use crate::driver::hand::StartedRecord;
use crate::driver::stocked::StockedPlane;
use crate::records::RecordVersion;
use crate::testkit::stock::{Empty, FLAGS, Fails, MEMORY, Node, Plane, until};

/// The fake plane as the fake driver holds it: the traits are the shared one's.
type Shared = Arc<Plane>;

struct Ahead {
    plane: Arc<Shared>,
    stock: Arc<PlaneStock>,
    ahead: Arc<StartedAhead>,
}

impl Ahead {
    fn close(&self) {
        self.ahead.close();
        self.stock.close();
    }
}

fn open(node: &Node, memory: u32) -> Ahead {
    open_failing(node, memory, None)
}

fn open_failing(node: &Node, memory: u32, fails: Option<Fails>) -> Ahead {
    open_yielding(node, memory, fails, AHEAD_YIELD)
}

fn open_yielding(node: &Node, memory: u32, fails: Option<Fails>, yields: Duration) -> Ahead {
    let plane = Arc::new(Plane::new(node, 1));
    *plane.fails.lock() = fails;
    let stock = node.open(node.settings(0));
    let settings = AheadSettings {
        kinds: vec![(MEMORY, memory)],
        yields,
    };
    let keeper = Arc::clone(&plane) as Arc<dyn AheadPlane>;
    let ahead = StartedAhead::open(keeper, Arc::clone(&stock), settings).unwrap();
    Ahead {
        plane,
        stock,
        ahead,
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
    let recorded = node.started();
    assert_eq!(recorded.len(), 2);
    for dev_id in recorded {
        let info = node.kernel.info(dev_id).unwrap();
        assert_eq!(info.state, UBLK_S_DEV_LIVE);
        assert_eq!(info.ublksrv_flags, node.mark().value());
        let started = StartedRecord {
            version: RecordVersion::CURRENT,
            mark: node.mark().value(),
            disk_sequence: node.kernel.sequence(dev_id),
            state: StartedState::Waiting,
        };
        assert!(started.disk_sequence.is_some());
        let recorded = ahead.stock.parts().hands.record(dev_id).record();
        assert_eq!(recorded, Some(started));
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

/// Without a bound a node that never rests would keep no device ahead, and every start would add
/// and start its own.
#[test]
fn a_start_ahead_runs_beside_starts_that_never_end_one_a_wait() {
    let node = Node::new();
    let start = node.turns.begin_start();
    let yields = Duration::from_millis(300);
    let before = METRICS.device_ahead_beside_starts_total.value();
    let began = Instant::now();
    let ahead = open_yielding(&node, 3, None, yields);
    until("every device is started beside the start", || {
        ahead.ahead.kept(MEMORY) == 3
    });
    // Each of them waited the whole time.
    let took = began.elapsed();
    assert!(took >= yields * 3, "{took:?}");
    assert!(METRICS.device_ahead_beside_starts_total.value() >= before + 3);
    drop(start);
    ahead.close();
}

#[test]
fn starts_ahead_do_not_wait_for_each_other_s_quiet() {
    const DEVICES: u32 = 48;
    let node = Node::new();
    let began = Instant::now();
    let ahead = open(&node, DEVICES);
    until("every device is started ahead", || {
        ahead.ahead.kept(MEMORY) == DEVICES
    });
    // A wait after each one would take them 100 ms each.
    let took = began.elapsed();
    assert!(took < HOT_LOOK * DEVICES / 2, "{took:?}");
    // None of them is a guest's start, which stops and refills make way for.
    assert_eq!(node.turns.last_start(), None);
    ahead.close();
}

#[test]
fn a_take_resizes_a_kept_device_and_the_next_starts_at_that_size() {
    let node = Node::new();
    let ahead = open(&node, 1);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    let size = 64 << 20;
    let waiting = ahead.ahead.take(MEMORY, size).unwrap();
    assert_eq!(waiting.device.size(), size);
    // Its record stays until another one names it.
    let device = waiting.bind(Box::new(Empty(size)));
    assert!(node.started().contains(&device.dev_id()));
    device.recorded().unwrap();
    assert!(!node.started().contains(&device.dev_id()));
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
    let kept = node.started()[0];
    let before = METRICS.device_ahead_resize_failures_total.value();
    ahead.plane.fail_resize.store(true, Ordering::Relaxed);
    assert!(ahead.ahead.take(MEMORY, 8 << 20).is_none());
    assert!(!node.kernel.holds(kept), "the device is stopped");
    assert!(METRICS.device_ahead_resize_failures_total.value() > before);
    ahead.close();
}

#[test]
fn a_kept_device_whose_queue_failed_is_stopped_and_not_taken() {
    let node = Node::new();
    let ahead = open(&node, 1);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    let kept = node.started()[0];
    let before = METRICS.device_ahead_failed_total.value();
    ahead.plane.fail_queues.store(true, Ordering::Relaxed);
    assert!(ahead.ahead.take(MEMORY, NOMINAL_BYTES).is_none());
    assert!(!node.kernel.holds(kept), "the device is stopped");
    assert!(METRICS.device_ahead_failed_total.value() > before);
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
    assert!(node.started().is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(node.kernel.count(), 0, "a released keeper starts none");
    ahead.close();
}

#[test]
fn a_stocked_plane_takes_a_device_started_ahead_before_the_stock() {
    let node = Node::new();
    let ahead = open(&node, 1);
    until("the device is started", || ahead.ahead.kept(MEMORY) == 1);
    let kept = node.started()[0];
    let plane = StockedPlane::new(
        Arc::clone(&ahead.plane),
        Arc::clone(&ahead.stock),
        Some(Arc::clone(&ahead.ahead)),
    );
    let device = plane
        .bring_up(MEMORY, 8 << 20, Box::new(Empty(8 << 20)))
        .unwrap();
    assert_eq!(device.dev_id(), kept);
    // A release answers the devices of both.
    until("another is started ahead", || ahead.ahead.kept(MEMORY) == 1);
    let released = plane.stock().unwrap().release().unwrap();
    assert_eq!(released, 1);
    ahead.close();
}

#[test]
fn a_close_leaves_the_kept_devices_and_the_next_process_stops_them() {
    let mut node = Node::new();
    let ahead = open(&node, 2);
    until("two devices are started", || ahead.ahead.kept(MEMORY) == 2);
    ahead.close();
    drop(ahead);
    let left = node.started();
    assert_eq!(left.len(), 2);
    assert!(left.iter().all(|&dev_id| node.kernel.holds(dev_id)));
    node.restart();
    // The next process keeps no kind: its one sweep stops them all the same.
    let next = node.open(node.settings(0));
    until("the sweep stops the gone process's devices", || {
        left.iter().all(|&dev_id| !node.kernel.holds(dev_id))
    });
    until("their records go", || node.started().is_empty());
    next.close();
}

#[test]
fn a_release_waits_for_the_devices_that_a_gone_process_left() {
    let mut node = Node::new();
    let ahead = open(&node, 2);
    until("two devices are started", || ahead.ahead.kept(MEMORY) == 2);
    ahead.close();
    drop(ahead);
    let left = node.started();
    assert_eq!(left.len(), 2);
    node.restart();
    // Killed, started and released at once: when the release answers, nothing is left.
    let next = node.open(node.settings(0));
    let plane = StockedPlane::new(Arc::new(Plane::new(&node, 2)), Arc::clone(&next), None);
    plane.stock().unwrap().release().unwrap();
    assert!(left.iter().all(|&dev_id| !node.kernel.holds(dev_id)));
    assert!(node.started().is_empty());
    assert!(next.unswept().is_empty());
    next.close();
}

#[test]
fn a_failed_start_ahead_leaves_no_device_and_no_record() {
    for fails in [Fails::Before, Fails::After] {
        let node = Node::new();
        let ahead = open_failing(&node, 1, Some(fails));
        until("a start ahead fails", || {
            ahead.plane.failed.load(Ordering::SeqCst) >= 1
        });
        until("its device goes", || node.kernel.count() == 0);
        until("its record goes", || node.started().is_empty());
        ahead.close();
        assert!(node.kernel.faults.lock().is_empty());
    }
}

#[test]
fn a_living_process_s_started_devices_are_left() {
    let node = Node::new();
    let live = MarkFile::create(&node.marks, None).unwrap();
    let dev_id = node.kernel.add_as(MEMORY, live.mark().value(), FLAGS);
    node.kernel.start_as(dev_id, 77);
    let next = node.open_unswept(node.settings(0));
    let hand = next.parts().hands.enter(dev_id).unwrap();
    let sequence = node.kernel.sequence(dev_id);
    hand.note(live.mark(), sequence, StartedState::Waiting)
        .unwrap();
    hand.let_go();
    next.start_sweep();
    std::thread::sleep(Duration::from_millis(200));
    assert!(node.kernel.holds(dev_id));
    assert_eq!(node.started(), vec![dev_id]);
    assert_eq!(next.unswept(), vec![dev_id]);
    next.close();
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
    assert_eq!(first.device.size(), large);
    until("the next is started at the larger size", || {
        let mut sizes = ahead.ahead.sizes();
        sizes.sort_unstable();
        sizes == vec![NOMINAL_BYTES, large]
    });
    let resized = ahead.plane.resizes.load(Ordering::SeqCst);
    assert_eq!(resized, 1);
    // The older device is of the size asked: it is taken, not the newest resized.
    let taken = ahead.ahead.take(MEMORY, NOMINAL_BYTES).unwrap();
    assert_eq!(taken.device.size(), NOMINAL_BYTES);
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
    let settings = AheadSettings::new(&pool, &stock, &caps);
    assert_eq!(settings.kinds, vec![(MEMORY, 4), (disk, 2)]);
    assert!(settings.keeps(MEMORY) && settings.keeps(disk));
    // A count of 0 keeps no kind: a start of its shape is no miss.
    pool.disk.low_watermark = 0;
    let settings = AheadSettings::new(&pool, &stock, &caps);
    assert_eq!(settings.kinds, vec![(MEMORY, 4)]);
    assert!(!settings.keeps(disk));
    // Counts of 0 alone keep nothing, and nothing is started ahead.
    pool.memory.low_watermark = 0;
    let settings = AheadSettings::new(&pool, &stock, &caps);
    assert!(settings.kinds.is_empty());
}

#[test]
fn no_device_is_started_ahead_out_of_the_room_that_starts_keep() {
    let node = Node::new();
    // The host's limit less the eighth of it that a refill leaves to starts.
    node.kernel.others.store(8192 - 1024, Ordering::Relaxed);
    let ahead = open(&node, 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(ahead.ahead.kept(MEMORY), 0);
    assert_eq!(node.kernel.count(), 0);
    node.kernel.others.store(0, Ordering::Relaxed);
    until("the device is started once the host has room", || {
        ahead.ahead.kept(MEMORY) == 1
    });
    ahead.close();
}
