use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::Duration;

use agentrun_ublk::{ControlCommands, DeviceTurns, HeldMarks, HostRoom, MarkFile, UblkError};
use agentrun_ublk_sys::UblkParams;
use proptest::prelude::*;

use super::*;
use crate::backing::{BackingEvents, Liveness, OpenPlace, ServedBacking};
use crate::driver::hand::DevicesInHand;
use crate::driver::instances::{Asked, Founded, Member, SharedDevices, Standing, TakeBack};
use crate::driver::shared::Membership;
use crate::driver::stock::{HostDevices, StockSettings};
use crate::records::backing::{MemoryBackingSpec, Playback};
use crate::records::shared::SharedSource;
use crate::records::{RecordDir, RecordVersion, RecordWaker};
use crate::testkit::memory_spec;
use crate::testkit::stock::{Empty, FLAGS, Fails, Kernel, MEMORY, Node, Plane, caps, until};

const SIZE: u64 = 8 << 20;

fn plane(node: &Node, stock: &Arc<PlaneStock>, pid: i32) -> StockedPlane<Arc<Plane>> {
    StockedPlane::new(Arc::new(Plane::new(node, pid)), Arc::clone(stock), None)
}

fn record_of(device: &dyn PlaneDevice) -> DeviceRecord {
    let identity = device.identity();
    DeviceRecord {
        version: RecordVersion::CURRENT,
        device_id: device.dev_id(),
        shape: DeviceShapeRecord {
            queues: MEMORY.queues,
            queue_depth: MEMORY.queue_depth,
            max_io_bytes: MEMORY.max_io_bytes,
        },
        size: SIZE,
        mark: identity.mark,
        disk_sequence: identity.disk_sequence,
    }
}

/// A served device of the process 1, which then died, and the next process, 2.
fn left_behind() -> (
    Node,
    DeviceRecord,
    Arc<PlaneStock>,
    StockedPlane<Arc<Plane>>,
) {
    let mut node = Node::new();
    let stock = node.open(node.settings(0));
    stock.signal_stop();
    let first = plane(&node, &stock, 1);
    let device = first.bring_up(MEMORY, SIZE, Box::new(Empty(SIZE))).unwrap();
    device.recorded().unwrap();
    let record = record_of(device.as_ref());
    stock.close();
    node.kernel.server_died(1);
    drop((device, first, stock));
    node.restart();
    let stock = node.open_unswept(node.settings(0));
    let second = plane(&node, &stock, 2);
    (node, record, stock, second)
}

fn state_of(stock: &PlaneStock, dev_id: u32) -> Option<StartedState> {
    let record = stock.parts().hands.record(dev_id).record();
    record.map(|record| record.state)
}

fn stands(plane: &StockedPlane<Arc<Plane>>, record: &DeviceRecord) -> Box<dyn LeftDevice> {
    match plane.stands(record) {
        Stands::Yes(left) => left,
        other => panic!("the device stands: {other:?}"),
    }
}

#[test]
fn a_start_counts_as_one_and_its_device_is_recorded_until_another_record_names_it() {
    let node = Node::new();
    let stock = node.open(node.settings(1));
    until("the stock fills", || stock.available(MEMORY) == 1);
    let stocked = *node.records().keys().next().unwrap();
    let serving = plane(&node, &stock, 1);
    let device = serving
        .bring_up(MEMORY, SIZE, Box::new(Empty(SIZE)))
        .unwrap();
    assert_eq!(serving.plane().counted.lock().as_slice(), &[true]);
    assert_eq!(device.dev_id(), stocked);
    let identity = device.identity();
    assert_eq!(identity.mark, node.mark().value());
    assert_eq!(Some(identity.disk_sequence), node.kernel.sequence(stocked));
    let started = stock.parts().hands.record(stocked).record().unwrap();
    assert_eq!(started.state, StartedState::Starting);
    assert_eq!(started.disk_sequence, Some(identity.disk_sequence));
    device.recorded().unwrap();
    assert!(node.started().is_empty());
    assert!(stock.parts().hands.holds(stocked), "it stays in hand");
    // Its stop is recorded before it stops, and it is let go once it is gone.
    device.begin_stop().unwrap();
    assert_eq!(state_of(&stock, stocked), Some(StartedState::Stopping));
    assert!(node.kernel.holds(stocked));
    device.take_down().unwrap();
    assert!(!node.kernel.holds(stocked) && node.started().is_empty());
    assert!(!stock.parts().hands.holds(stocked));
    assert!(serving.stock().is_some());
    stock.close();
}

#[test]
fn a_start_that_fails_answers_its_device_which_stays_in_hand_until_it_is_stopped() {
    for fails in [Fails::Before, Fails::After] {
        let node = Node::new();
        let stock = node.open(node.settings(0));
        stock.signal_stop();
        let failing = plane(&node, &stock, 1);
        *failing.plane().fails.lock() = Some(fails);
        let unserved = failing
            .bring_up(MEMORY, SIZE, Box::new(Empty(SIZE)))
            .unwrap_err();
        let device = unserved.device.unwrap();
        let dev_id = device.dev_id();
        assert!(node.kernel.holds(dev_id), "nothing else deleted it");
        assert_eq!(state_of(&stock, dev_id), Some(StartedState::Starting));
        stop_here(device.as_ref());
        assert_eq!(node.kernel.count(), 0);
        assert!(node.started().is_empty());
        assert!(node.kernel.faults.lock().is_empty());
        stock.close();
    }
}

#[test]
fn a_device_that_stops_or_is_left_ends_its_prefault_and_takes_no_later_one() {
    for stops in [true, false] {
        let node = Node::new();
        let stock = node.open(node.settings(0));
        let serving = plane(&node, &stock, 1);
        let device = serving
            .bring_up(MEMORY, SIZE, Box::new(Empty(SIZE)))
            .unwrap();
        let prefault = PrefaultStop::default();
        device.plays_back(prefault.clone());
        device.recorded().unwrap();
        assert!(!prefault.stopped());
        if stops {
            stop_here(device.as_ref());
        } else {
            device.leave();
        }
        assert!(prefault.stopped());
        // One whose open was under way as the device went.
        let late = PrefaultStop::default();
        device.plays_back(late.clone());
        assert!(late.stopped());
        stock.close();
    }
}

#[test]
fn a_block_device_that_is_another_disk_by_now_is_not_handed_over() {
    let node = Node::new();
    let stock = node.open(node.settings(0));
    let serving = plane(&node, &stock, 1);
    let device = serving
        .bring_up(MEMORY, SIZE, Box::new(Empty(SIZE)))
        .unwrap();
    assert!(device.open_block().is_ok());
    node.kernel.start_of(device.dev_id(), 9, SIZE);
    let refused = device.open_block().unwrap_err().to_string();
    assert!(refused.contains("another disk"), "{refused}");
    stock.close();
}

#[test]
fn a_device_stands_where_everything_of_its_record_does() {
    let (node, record, stock, next) = left_behind();
    let no = |what: &str, record: DeviceRecord| {
        assert!(matches!(next.stands(&record), Stands::No), "{what}");
    };
    let of = |change: &dyn Fn(&mut DeviceRecord)| {
        let mut other = record.clone();
        change(&mut other);
        other
    };
    no("another mark", of(&|record| record.mark += 1));
    no("another disk", of(&|record| record.disk_sequence += 1));
    no("another size", of(&|record| record.size += 4096));
    no("another shape", of(&|record| record.shape.queue_depth *= 2));
    no("no such device", of(&|record| record.device_id += 1));
    // One that a gone process deleted while something had it open goes with its opener.
    node.kernel.hold_open(record.device_id, true);
    let kernel = Arc::clone(&node.kernel);
    let dev_id = record.device_id;
    let deleting = std::thread::spawn(move || kernel.delete(dev_id));
    until("the delete begins", || {
        node.kernel.devices().unwrap().is_empty()
    });
    no("a deleted device", record.clone());
    node.kernel.hold_open(record.device_id, false);
    deleting.join().unwrap().unwrap();
    stock.close();
}

#[test]
fn a_device_is_taken_back_once_and_its_recovery_is_recorded_before_it_begins() {
    let (node, record, stock, next) = left_behind();
    let dev_id = record.device_id;
    let left = stands(&next, &record);
    assert!(!left.unfinished());
    // It is in hand: nothing else here gets it.
    assert!(matches!(next.stands(&record), Stands::Unknown(_)));
    next.settled(&record).unwrap();
    let device = left.take_back(Box::new(Empty(SIZE))).unwrap();
    assert_eq!(
        node.kernel.server_of(record.disk_sequence),
        Some((dev_id, 2))
    );
    assert!(node.started().is_empty());
    assert_eq!(device.identity().disk_sequence, record.disk_sequence);
    assert!(device.open_block().is_ok());
    // The sweep, now that it may run, leaves it.
    next.reopened();
    std::thread::sleep(Duration::from_millis(100));
    assert!(node.kernel.holds(dev_id));
    stock.close();
}

#[test]
fn a_device_whose_recovery_failed_is_only_stopped() {
    let (node, record, stock, next) = left_behind();
    let dev_id = record.device_id;
    next.plane().fail_recovery.store(true, Ordering::Relaxed);
    let left = stands(&next, &record);
    let unserved = left.take_back(Box::new(Empty(SIZE))).unwrap_err();
    assert_eq!(state_of(&stock, dev_id), Some(StartedState::Recovering));
    let device = unserved.device.unwrap();
    // Had this process died here, the next one would not take the device back a second time.
    let hands = &stock.parts().hands;
    drop(device);
    assert!(hands.holds(dev_id), "in hand to the end of the process");
    let mut node = node;
    stock.close();
    drop((next, stock));
    node.restart();
    let stock = node.open_unswept(node.settings(0));
    let third = plane(&node, &stock, 3);
    let left = stands(&third, &record);
    assert!(left.unfinished());
    stop_here(left.give_up().as_ref());
    assert_eq!(node.kernel.count(), 0);
    assert!(node.started().is_empty());
    assert!(node.kernel.faults.lock().is_empty());
    stock.close();
}

#[test]
fn a_device_whose_own_record_does_not_say_is_only_stopped() {
    let (node, record, stock, next) = left_behind();
    std::fs::write(node.started.join(record.device_id.to_string()), b"{torn").unwrap();
    assert!(stands(&next, &record).unfinished());
    stock.close();
}

#[test]
fn the_record_of_a_device_that_had_the_id_before_does_not_say_of_this_one() {
    let (node, record, stock, next) = left_behind();
    let hand = stock.parts().hands.enter(record.device_id).unwrap();
    let before = Some(record.disk_sequence - 1);
    let mark = agentrun_ublk::DeviceMark::new(record.mark).unwrap();
    hand.note(mark, before, StartedState::Stopping).unwrap();
    hand.let_go();
    assert!(!stands(&next, &record).unfinished());
    drop(node);
    stock.close();
}

#[test]
fn a_device_of_a_process_that_lives_is_not_stopped() {
    let node = Node::new();
    let live = MarkFile::create(&node.marks, None).unwrap();
    let dev_id = node.kernel.add_as(MEMORY, live.mark().value(), FLAGS);
    node.kernel.start_of(dev_id, 7, SIZE);
    let stock = node.open_unswept(node.settings(0));
    let next = plane(&node, &stock, 2);
    let record = DeviceRecord {
        version: RecordVersion::CURRENT,
        device_id: dev_id,
        shape: DeviceShapeRecord {
            queues: MEMORY.queues,
            queue_depth: MEMORY.queue_depth,
            max_io_bytes: MEMORY.max_io_bytes,
        },
        size: SIZE,
        mark: live.mark().value(),
        disk_sequence: node.kernel.sequence(dev_id).unwrap(),
    };
    let device = stands(&next, &record).give_up();
    assert!(device.begin_stop().is_err());
    assert!(node.kernel.holds(dev_id) && node.started().is_empty());
    // Once that process is gone it is.
    drop(live);
    device.begin_stop().unwrap();
    device.take_down().unwrap();
    assert!(!node.kernel.holds(dev_id));
    stock.close();
}

/// One process's way to the kernel. At its last step the process is killed: whatever it does
/// after that reaches nobody, for the next process works in a copy of its directory.
#[derive(Debug)]
struct Life {
    kernel: Arc<Kernel>,
    pid: i32,
    dir: PathBuf,
    next: PathBuf,
    /// The steps to the kill; endless where negative.
    steps: AtomicI64,
    dead: AtomicBool,
    one: Mutex<()>,
}

const EIO: i32 = 5;

/// The directories and files under `dir`, read whole: a directory has no bytes.
type Tree = BTreeMap<PathBuf, Option<Vec<u8>>>;

fn read_tree(dir: &Path, under: &Path, tree: &mut Tree) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let (path, name) = (entry.path(), under.join(entry.file_name()));
        // What another thread of the killed process removes meanwhile was removed before.
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                tree.insert(name.clone(), None);
                read_tree(&path, &name, tree);
            }
            _ => {
                if let Ok(bytes) = std::fs::read(&path) {
                    tree.insert(name, Some(bytes));
                }
            }
        }
    }
}

/// Copies `from` as it stood at one moment. The killed process's other threads write on while
/// it is read: one read of its files can hold a record that a thread wrote after the read passed
/// its directory and miss the one it removed before the read came to it, which no kill ever
/// leaves. Two reads in a row that agree are the files at one moment.
fn copy_dir(from: &Path, to: &Path) {
    let read = || {
        let mut tree = Tree::new();
        read_tree(from, Path::new(""), &mut tree);
        tree
    };
    let mut tree = read();
    for _ in 0..1_000 {
        let again = read();
        if again == tree {
            break;
        }
        tree = again;
    }
    std::fs::create_dir_all(to).unwrap();
    for (name, bytes) in tree {
        match bytes {
            None => std::fs::create_dir_all(to.join(name)).unwrap(),
            Some(bytes) => std::fs::write(to.join(name), bytes).unwrap(),
        }
    }
}

impl Life {
    fn step<T>(&self, run: impl FnOnce() -> std::result::Result<T, i32>) -> Result<T, i32> {
        let _one = self.one.lock();
        if self.dead.load(Ordering::SeqCst) {
            return Err(EIO);
        }
        if self.steps.fetch_sub(1, Ordering::SeqCst) == 0 {
            self.killed();
            return Err(EIO);
        }
        run()
    }

    fn host<T>(&self, run: impl FnOnce() -> agentrun_ublk::Result<T>) -> agentrun_ublk::Result<T> {
        let mut answer = None;
        let _ = self.step(|| {
            answer = Some(run());
            Ok(())
        });
        answer.unwrap_or_else(|| Err(UblkError::not_begun(0, "the process is dead")))
    }

    fn killed(&self) {
        copy_dir(&self.dir, &self.next);
        self.kernel.server_died(self.pid);
        self.dead.store(true, Ordering::SeqCst);
    }

    fn kill(&self) {
        let _one = self.one.lock();
        if !self.dead.load(Ordering::SeqCst) {
            self.killed();
        }
    }

    fn is_dead(&self) -> bool {
        self.dead.load(Ordering::SeqCst)
    }
}

impl ControlCommands for Life {
    fn features(&self) -> Result<u64, i32> {
        self.kernel.features()
    }
    fn add(&self, info: &UblkDeviceInfo) -> Result<UblkDeviceInfo, i32> {
        self.step(|| self.kernel.add(info))
    }
    fn info(&self, dev_id: u32) -> Result<UblkDeviceInfo, i32> {
        self.step(|| self.kernel.info(dev_id))
    }
    fn set_params(&self, dev_id: u32, params: &UblkParams) -> Result<(), i32> {
        self.step(|| self.kernel.set_params(dev_id, params))
    }
    fn params(&self, dev_id: u32) -> Result<UblkParams, i32> {
        self.step(|| self.kernel.params(dev_id))
    }
    fn start(&self, dev_id: u32, pid: i32) -> Result<(), i32> {
        self.step(|| {
            self.kernel.start_of(dev_id, pid, SIZE);
            Ok(())
        })
    }
    fn stop(&self, dev_id: u32) -> Result<(), i32> {
        self.step(|| self.kernel.stop(dev_id))
    }
    fn delete(&self, dev_id: u32) -> Result<(), i32> {
        self.step(|| self.kernel.delete(dev_id))
    }
    fn start_recovery(&self, dev_id: u32) -> Result<(), i32> {
        self.step(|| self.kernel.start_recovery(dev_id))
    }
    fn end_recovery(&self, dev_id: u32, pid: i32) -> Result<(), i32> {
        self.step(|| self.kernel.end_recovery(dev_id, pid))
    }
    fn update_size(&self, dev_id: u32, sectors: u64) -> Result<(), i32> {
        self.step(|| self.kernel.update_size(dev_id, sectors))
    }
}

impl HostDevices for Life {
    fn devices(&self) -> agentrun_ublk::Result<Vec<u32>> {
        self.host(|| self.kernel.devices())
    }
    fn disk(&self, dev_id: u32) -> agentrun_ublk::Result<Option<DiskIdentity>> {
        self.host(|| self.kernel.disk(dev_id))
    }
    fn opened(&self, device: &BlockFile) -> agentrun_ublk::Result<Option<u64>> {
        self.kernel.opened(device)
    }
    fn quiesce_wait(&self, dev_id: u32) -> Duration {
        self.kernel.quiesce_wait(dev_id)
    }
    fn room(&self) -> agentrun_ublk::Result<HostRoom> {
        self.kernel.room()
    }
}

/// What the backings of a process know, which outlives it: their devices by name.
#[derive(Clone, Debug, Default)]
struct Backings {
    saved: BTreeMap<u64, String>,
    /// Those whose guests run on, with their disks: a kill must cost none of them its device.
    running: BTreeMap<u64, u64>,
}

struct Process {
    life: Arc<Life>,
    stock: Arc<PlaneStock>,
    plane: Arc<StockedPlane<Arc<Plane>>>,
    devices: Arc<SharedDevices>,
    members: BTreeMap<u64, (Membership, BackingEvents)>,
    _mark: MarkFile,
}

fn member(backing: u64) -> (Member, BackingEvents) {
    let (events, _) = BackingEvents::new();
    let member = Member {
        backing,
        records: RecordDir::new(std::env::temp_dir(), RecordWaker::new().0),
        events: events.clone(),
        liveness: Liveness::new(),
        place: OpenPlace::none(),
    };
    (member, events)
}

fn spec(dir: &Path) -> MemoryBackingSpec {
    MemoryBackingSpec {
        playback: Playback::Off,
        ..memory_spec(dir, 1, "i")
    }
}

impl Process {
    /// The process `pid` in `dir`, killed after `steps` of its commands. Answers it with whether
    /// it came through its reopening.
    fn begin(
        node: &Node,
        dir: PathBuf,
        pid: i32,
        steps: i64,
        backings: &Backings,
    ) -> (Process, bool) {
        std::fs::create_dir_all(dir.join("marks")).unwrap();
        let mark = MarkFile::create(&dir.join("marks"), None).unwrap();
        let life = Arc::new(Life {
            kernel: Arc::clone(&node.kernel),
            pid,
            next: node.dir.path().join(format!("process-{}", pid + 1)),
            dir: dir.clone(),
            steps: AtomicI64::new(steps),
            dead: AtomicBool::new(false),
            one: Mutex::new(()),
        });
        let turns = DeviceTurns::new();
        let parts = StockParts {
            control: Arc::clone(&life) as Arc<dyn ControlCommands>,
            turns: Arc::clone(&turns),
            caps: caps(),
            marks: Arc::new(HeldMarks::new(mark.mark(), dir.join("marks"))),
            hands: DevicesInHand::new(dir.join("started-disks")),
            host: Arc::clone(&life) as Arc<dyn HostDevices>,
        };
        let mut settings = StockSettings {
            records: dir.join("device-stock"),
            ..node.settings(0)
        };
        // Nothing is stocked, so every device left in the end is a leak.
        settings.policy.high_watermark = 0;
        settings.policy.yield_after_start = Duration::ZERO;
        let stock = PlaneStock::open(parts, settings);
        let control = Arc::clone(&life) as Arc<dyn ControlCommands>;
        let under = Arc::new(Plane::over(node, pid, control, turns));
        let plane = Arc::new(StockedPlane::new(under, Arc::clone(&stock), None));
        let devices = SharedDevices::new(dir.join("shared"));
        let mut process = Process {
            life,
            stock,
            plane,
            devices,
            members: BTreeMap::new(),
            _mark: mark,
        };
        process.reopen(backings);
        let is_through = !process.life.is_dead();
        (process, is_through)
    }

    fn reopen(&mut self, backings: &Backings) {
        self.devices.begin_reopen();
        let mut threads = Vec::new();
        for (name, record) in self.devices.left() {
            let left = match self.plane.stands(&record) {
                Stands::Yes(left) => left,
                Stands::No => {
                    self.devices.is_gone(&name);
                    continue;
                }
                Stands::Unknown(_) => continue,
            };
            let refused = left.unfinished().then_some("unfinished");
            let left = self.devices.enter_left(&name, &record, left, |_| refused);
            let (devices, plane) = (Arc::clone(&self.devices), Arc::clone(&self.plane));
            threads.extend(left.map(|left| {
                std::thread::spawn(move || {
                    let prepare = |_| {
                        Ok(TakeBack {
                            backing: Box::new(Empty(SIZE)),
                            reads: None,
                            part_map: None,
                            read_ahead: None,
                        })
                    };
                    let again = std::time::Duration::from_secs(1);
                    devices.take_back(&left, again, prepare, || plane.settled(&left.record));
                })
            }));
        }
        for (backing, name) in &backings.saved {
            let (member, events) = member(*backing);
            if let Ok(membership) = self.devices.enter(name, member) {
                self.members.insert(*backing, (membership, events));
            }
        }
        self.devices.end_reopen(false);
        for thread in threads {
            thread.join().unwrap();
        }
        self.plane.reopened();
    }

    /// Opens `backing` on the device of `key`.
    fn open(&mut self, backing: u64, key: u8, backings: &mut Backings) {
        if backings.saved.contains_key(&backing) {
            return;
        }
        let asked = Asked {
            key: format!("key{key}"),
            shares: true,
            source: SharedSource::Memory {
                spec: Box::new(spec(&self.life.dir)),
                below: None,
            },
        };
        let (member, events) = member(backing);
        let opened = self.devices.found_or_join(asked, member, |_| {
            Ok(Founded {
                device: self.plane.bring_up(MEMORY, SIZE, Box::new(Empty(SIZE)))?,
                shape: MEMORY,
                size: SIZE,
                reads: None,
                part_map: None,
            })
        });
        // An answer that the process did not live to give is none.
        let (Ok(opened), false) = (opened, self.life.is_dead()) else {
            return;
        };
        let sequence = opened.record().disk_sequence;
        backings.saved.insert(backing, opened.name().to_owned());
        // One that failed under a process that did not live to notice serves nobody for long.
        if !self.life.kernel.broken.lock().contains(&sequence) {
            backings.running.insert(backing, sequence);
        }
        self.members.insert(backing, (opened, events));
    }

    fn close(&mut self, backing: u64, backings: &mut Backings) {
        backings.running.remove(&backing);
        if let Some((membership, _)) = self.members.remove(&backing) {
            let _ = ServedBacking::close(Box::new(membership));
        }
        if !self.life.is_dead() {
            backings.saved.remove(&backing);
        }
    }

    /// The device that `backing` uses fails.
    fn fail(&mut self, backing: u64, backings: &mut Backings) {
        let Some(failed) = backings.running.get(&backing).copied() else {
            return;
        };
        self.life.kernel.broken.lock().insert(failed);
        backings.running.retain(|_, sequence| *sequence != failed);
        self.devices.check();
    }

    /// The process ends as it is asked to.
    fn end(mut self) {
        self.devices.stopping();
        self.members.clear();
        self.devices.leave_devices();
        self.stock.close();
        self.life.kill();
    }

    /// The process is killed: nothing it began reaches the host any more, and no thread of it is
    /// left.
    fn killed(self) {
        self.life.kill();
        // Else what stops a device asks the dead process's driver for it without end.
        self.devices.stopping();
        self.stock.close();
    }

    /// Every guest that ran on has its own disk, served by this process, and nothing else is
    /// left on the host.
    fn check(&mut self, backings: &mut Backings) -> std::result::Result<(), TestCaseError> {
        let strangers: Vec<u64> = backings.saved.keys().copied().collect();
        for backing in strangers {
            if !backings.running.contains_key(&backing) {
                self.close(backing, backings);
            }
        }
        for (backing, sequence) in &backings.running {
            let member = self.members.get(backing);
            let ended = member.map(|(_, events)| events.ended());
            prop_assert_eq!(ended, Some(None), "backing {} lost its device", backing);
            let server = self.life.kernel.server_of(*sequence);
            prop_assert_eq!(server.map(|(_, pid)| pid), Some(self.life.pid));
        }
        let mut used: Vec<u64> = backings.running.values().copied().collect();
        used.sort_unstable();
        used.dedup();
        until(
            "nothing is left on the host but what the guests use",
            || self.life.kernel.count() == used.len(),
        );
        until("each device has one record", || {
            let names = self.devices.names();
            let started = crate::testkit::stock::ids_in(&self.life.dir.join("started-disks"));
            let presents = |name: &String| self.devices.standing(name) == Some(Standing::Presented);
            started.is_empty() && names.len() == used.len() && names.iter().all(presents)
        });
        let faults = self.life.kernel.faults.lock().clone();
        prop_assert!(faults.is_empty(), "{:?}", faults);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Open(u64, u8),
    Close(u64),
    Fail(u64),
}

/// What a process does until it is killed after some of its commands, or ends.
type Run = (Option<u8>, Vec<Step>);

fn runs() -> impl Strategy<Value = Vec<Run>> {
    let step = prop_oneof![
        5 => (0..5u64, 0..3u8).prop_map(|(backing, key)| Step::Open(backing, key)),
        2 => (0..5u64).prop_map(Step::Close),
        1 => (0..5u64).prop_map(Step::Fail),
    ];
    let steps = prop::collection::vec(step, 0..8);
    let kill = prop::option::weighted(0.8, 0..70u8);
    prop::collection::vec((kill, steps), 1..5)
}

fn live(runs: Vec<Run>) -> std::result::Result<(), TestCaseError> {
    let node = Node::new();
    node.kernel.reuses_ids.store(true, Ordering::Relaxed);
    let mut backings = Backings::default();
    let last = (None, Vec::new());
    let count = runs.len();
    let mut may_end = false;
    for (at, (kill, steps)) in runs.into_iter().chain([last]).enumerate() {
        let pid = i32::try_from(at).unwrap() + 1;
        let dir = node.dir.path().join(format!("process-{pid}"));
        let budget = kill.map_or(-1, i64::from);
        let (mut process, is_through) = Process::begin(&node, dir, pid, budget, &backings);
        if may_end {
            // The last process was killed as it took devices back: one it had begun with is not
            // taken back twice, and its guests end.
            let members = &process.members;
            let has_its_device = |backing: &u64| {
                members
                    .get(backing)
                    .is_some_and(|(_, events)| events.ended().is_none())
            };
            if is_through {
                backings
                    .running
                    .retain(|backing, _| has_its_device(backing));
            }
        }
        may_end = !is_through;
        if is_through && kill.is_none() {
            process.check(&mut backings)?;
        }
        for step in steps {
            if process.life.is_dead() {
                break;
            }
            match step {
                Step::Open(backing, key) => process.open(backing, key, &mut backings),
                Step::Close(backing) => process.close(backing, &mut backings),
                Step::Fail(backing) => process.fail(backing, &mut backings),
            }
        }
        if kill.is_none() && at < count {
            process.check(&mut backings)?;
            process.end();
        } else {
            process.killed();
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Wherever a process is killed, the next one gives every guest its own disk back, begins no
    /// recovery twice, stops no device of another disk, and leaves nothing behind.
    #[test]
    fn a_kill_costs_no_guest_its_disk_and_leaves_no_device(runs in runs()) {
        live(runs)?;
    }
}
