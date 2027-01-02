use agentrun_ublk::BlockFile;
use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;

use agentrun_pager::ReadRecord;

use super::*;
use crate::backing::ServedBacking;
use crate::driver::plane::DeviceIdentity;
use crate::records::RecordWaker;
use crate::records::backing::MEMORY_READS;
use crate::testkit::memory_spec;
use crate::testkit::stock::until;

/// What was done with the devices of a test, in order, and the devices whose delete waits.
#[derive(Debug, Default)]
struct Log {
    done: Mutex<Vec<String>>,
    held: Mutex<BTreeSet<u32>>,
    freed: Condvar,
    /// The devices that fail, and those whose stop cannot be recorded.
    failed: Mutex<BTreeSet<u32>>,
    unrecorded: Mutex<BTreeSet<u32>>,
}

impl Log {
    fn says(&self, what: &str) -> usize {
        self.done.lock().iter().filter(|done| *done == what).count()
    }

    fn free(&self, dev_id: u32) {
        self.held.lock().remove(&dev_id);
        self.freed.notify_all();
    }
}

#[derive(Debug)]
struct Device {
    dev_id: u32,
    log: Arc<Log>,
    /// The directory of its records, which the stop looks at.
    dir: PathBuf,
}

impl PlaneDevice for Device {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }
    fn identity(&self) -> DeviceIdentity {
        DeviceIdentity {
            mark: 7,
            disk_sequence: u64::from(self.dev_id) + 100,
        }
    }
    fn block_path(&self) -> PathBuf {
        PathBuf::from(format!("/dev/ublkb{}", self.dev_id))
    }
    fn failure(&self) -> Option<String> {
        let failed = self.log.failed.lock().contains(&self.dev_id);
        failed.then(|| "queue 0 is gone".to_owned())
    }
    fn open_block(&self) -> Result<BlockFile> {
        Ok(BlockFile::hold(std::fs::File::open(&self.dir).unwrap()))
    }
    fn recorded(&self) -> Result<()> {
        let has_record = records_in(&self.dir).contains(&SHARED_DEVICE.to_owned());
        assert!(has_record, "another record names it before its own goes");
        Ok(())
    }
    fn begin_stop(&self) -> Result<()> {
        if self.log.unrecorded.lock().contains(&self.dev_id) {
            return Err(RemoteError::refused("the disk is full", true));
        }
        self.log.done.lock().push(format!("stops {}", self.dev_id));
        Ok(())
    }
    fn take_down(&self) -> Result<()> {
        let recorded = records_in(&self.dir).contains(&SHARED_DEVICE.to_owned());
        assert!(!recorded, "no process takes a stopped device back");
        let mut held = self.log.held.lock();
        while held.contains(&self.dev_id) {
            self.log.freed.wait(&mut held);
        }
        self.log.done.lock().push(format!("gone {}", self.dev_id));
        Ok(())
    }
    fn leave(&self) {
        self.log.done.lock().push(format!("left {}", self.dev_id));
    }
}

fn records_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort_unstable();
    names
}

#[tokio::test]
async fn no_open_founds_a_device_past_the_most_of_them() {
    let mut bed = Bed::new();
    bed.devices = SharedDevices::at_most(shared_dir(bed.dir.path(), "memory"), 1);
    let place = OpenPlace::default();
    let (first, _opening) = bed.member(1, place.clone());
    let joined = (bed.devices)
        .found_or_join(bed.asked("a", true), first, |_| bed.found("a", 1))
        .unwrap();
    let (second, _opening) = bed.member(2, place.clone());
    let refused = bed
        .devices
        .found_or_join(bed.asked("b", true), second, |_| {
            panic!("it is refused before it starts anything")
        })
        .unwrap_err();
    assert!(refused.refusal().1, "{refused}");
    // A device of an open's own is none of them, and one that stands is joined.
    let (third, _opening) = bed.member(3, place.clone());
    let own = (bed.devices)
        .found_or_join(bed.asked("c", false), third, |_| bed.found("c", 2))
        .unwrap();
    let (fourth, _opening) = bed.member(4, place);
    let again = (bed.devices)
        .found_or_join(bed.asked("a", true), fourth, |_| panic!("it stands"))
        .unwrap();
    assert_eq!(again.name(), joined.name());
    drop((own, again, joined));
}

/// The devices of one test and their log.
struct Bed {
    dir: tempfile::TempDir,
    devices: Arc<SharedDevices>,
    log: Arc<Log>,
}

struct Opened {
    membership: Membership,
    events: BackingEvents,
    liveness: Arc<Liveness>,
    records: PathBuf,
}

type Found = std::result::Result<Founded, Box<Unserved>>;

impl Bed {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Bed {
            devices: SharedDevices::new(shared_dir(dir.path(), "memory")),
            log: Arc::default(),
            dir,
        }
    }

    /// The next process on the same directory.
    fn restart(&mut self) {
        self.devices = SharedDevices::new(shared_dir(self.dir.path(), "memory"));
        self.log = Arc::default();
    }

    fn asked(&self, key: &str, shares: bool) -> Asked {
        Asked {
            key: key.to_owned(),
            shares,
            source: SharedSource::Memory {
                spec: Box::new(memory_spec(self.dir.path(), 1, "i")),
                below: None,
            },
        }
    }

    fn member(&self, backing: u64, place: OpenPlace) -> (Member, Opening) {
        let (events, _) = BackingEvents::new();
        let records = self.dir.path().join(format!("backing-{backing}"));
        std::fs::create_dir_all(&records).unwrap();
        let liveness = Liveness::new();
        let member = Member {
            backing,
            records: RecordDir::new(records.clone(), RecordWaker::new().0),
            events: events.clone(),
            liveness: Arc::clone(&liveness),
            place,
        };
        let opening = Opening {
            events,
            liveness,
            records,
        };
        (member, opening)
    }

    /// Device `dev_id` of the instance of `key` that is being founded.
    fn device(&self, key: &str, dev_id: u32) -> Box<Device> {
        let names = self.devices.names();
        let mut starting = names
            .iter()
            .filter(|name| name.starts_with(&format!("{key}-")))
            .filter(|name| self.devices.standing(name) == Some(Standing::Starting));
        Box::new(Device {
            dev_id,
            log: Arc::clone(&self.log),
            dir: self.devices.dir_of(starting.next().unwrap()),
        })
    }

    fn found(&self, key: &str, dev_id: u32) -> Found {
        let device = self.device(key, dev_id);
        // What a new process would serve it by is written before the device is.
        assert_eq!(records_in(&device.dir), [SHARED_SPEC]);
        Ok(Founded {
            device,
            shape: DeviceShape::DEFAULT,
            size: 4096,
            reads: Some(DeviceReads::Memory {
                record: Arc::new(ReadRecord::new(1)),
                plays_recorded: false,
            }),
            part_map: None,
        })
    }

    /// `backing` opens the device of `key`, which is `dev_id` where this open founds it.
    fn open(&self, key: &str, backing: u64, dev_id: u32) -> Opened {
        let (member, opening) = self.member(backing, OpenPlace::none());
        let membership = self
            .devices
            .found_or_join(self.asked(key, true), member, |_| self.found(key, dev_id))
            .unwrap();
        opening.opened(membership)
    }

    fn record(&self, name: &str) -> DeviceRecord {
        let path = self.devices.dir_of(name).join(SHARED_DEVICE);
        records::load(&path).record().unwrap()
    }
}

struct Opening {
    events: BackingEvents,
    liveness: Arc<Liveness>,
    records: PathBuf,
}

impl Opening {
    fn opened(self, membership: Membership) -> Opened {
        Opened {
            membership,
            events: self.events,
            liveness: self.liveness,
            records: self.records,
        }
    }
}

#[test]
fn the_first_open_founds_the_next_joins_and_the_last_to_leave_takes_the_device_along() {
    let bed = Bed::new();
    let first = bed.open("k", 1, 10);
    let name = first.membership.name().to_owned();
    assert_eq!(
        records_in(&bed.devices.dir_of(&name)),
        [SHARED_DEVICE, SHARED_SPEC]
    );
    let record = bed.record(&name);
    assert_eq!((record.device_id, record.disk_sequence), (10, 110));
    let second = bed.open("k", 2, 11);
    assert_eq!(second.membership.name(), name);
    assert_eq!(bed.devices.members(&name), [1, 2]);
    assert_eq!(second.membership.record().device_id, 10);
    assert_eq!(bed.devices.joinable(), 1);
    assert!(
        bed.open("other", 3, 12)
            .membership
            .name()
            .starts_with("other-")
    );
    // The founder leaves first: its device serves on.
    ServedBacking::close(Box::new(first.membership)).unwrap();
    assert_eq!(bed.log.says("stops 10"), 0);
    // A close answers once the device is gone.
    ServedBacking::close(Box::new(second.membership)).unwrap();
    assert_eq!(bed.log.says("gone 10"), 1);
    assert!(!bed.devices.dir_of(&name).exists());
    assert_eq!(bed.devices.of_key("k"), None);
    // The next open of the key founds again, under another name.
    let again = bed.open("k", 4, 13);
    assert_ne!(again.membership.name(), name);
}

#[test]
fn a_membership_that_is_dropped_leaves_and_waits_for_nothing() {
    let bed = Bed::new();
    bed.log.held.lock().insert(10);
    let opened = bed.open("k", 1, 10);
    let name = opened.membership.name().to_owned();
    drop(opened);
    assert_eq!(bed.devices.standing(&name), Some(Standing::Leaving));
    bed.log.free(10);
    until("it goes", || bed.devices.standing(&name).is_none());
}

#[test]
fn a_failed_device_tells_its_members_once_and_is_in_no_way_of_the_next_one() {
    let bed = Bed::new();
    let first = bed.open("k", 1, 10);
    let second = bed.open("k", 2, 11);
    let name = first.membership.name().to_owned();
    // The members' machines have it open, so its delete waits.
    bed.log.held.lock().insert(10);
    bed.log.failed.lock().insert(10);
    bed.devices.check();
    for opened in [&first, &second] {
        assert_eq!(
            opened.events.ended().as_deref(),
            Some("the shared device failed: queue 0 is gone")
        );
    }
    assert!(first.membership.open_block().is_err());
    until("its stop begins", || bed.log.says("stops 10") == 1);
    // An open founds the next one at once.
    let next = bed.open("k", 3, 12);
    assert_ne!(next.membership.name(), name);
    assert!(next.events.ended().is_none());
    // Whatever looks at it again, or leaves it, stops it no second time.
    bed.devices.check();
    let closing = std::thread::spawn(move || ServedBacking::close(Box::new(first.membership)));
    drop(second);
    bed.log.free(10);
    closing.join().unwrap().unwrap();
    assert_eq!(bed.log.says("stops 10"), 1);
    assert_eq!(bed.log.says("gone 10"), 1);
    assert_eq!(bed.devices.names(), [next.membership.name()]);
    assert!(next.membership.open_block().is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_is_told_of_the_founding_in_progress_and_founds_nothing() {
    let bed = Arc::new(Bed::new());
    assert!(bed.devices.not_founding("k").is_ok());
    let (release, released) = std::sync::mpsc::channel::<()>();
    let founding = {
        let bed = Arc::clone(&bed);
        std::thread::spawn(move || {
            let (member, opening) = bed.member(1, OpenPlace::none());
            let asked = bed.asked("k", true);
            let founded = bed.devices.found_or_join(asked, member, |_| {
                released.recv().unwrap();
                bed.found("k", 10)
            });
            opening.opened(founded.unwrap())
        })
    };
    until("the founding begins", || bed.devices.of_key("k").is_some());
    let wait = match bed.devices.not_founding("k") {
        Err(RemoteError::FoundingElsewhere { wait, key, .. }) => {
            assert_eq!(key, "k");
            wait
        }
        other => panic!("a founding in progress is told: {other:?}"),
    };
    let (member, _) = bed.member(2, OpenPlace::none());
    let told = bed
        .devices
        .found_or_join(bed.asked("k", true), member, |_| {
            panic!("an open founds nothing while another one does")
        });
    assert!(matches!(told, Err(RemoteError::FoundingElsewhere { .. })));
    assert!(bed.devices.not_founding("another key").is_ok());
    assert!(!wait.clone().wait(Duration::from_millis(20)).await);
    release.send(()).unwrap();
    assert!(wait.wait(Duration::from_secs(5)).await, "its end is told");
    let founder = founding.join().unwrap();
    assert!(bed.devices.not_founding("k").is_ok());
    let joined = bed.open("k", 2, 11);
    assert_eq!(joined.membership.name(), founder.membership.name());
}

#[test]
fn a_founding_that_fails_leaves_nothing() {
    let bed = Bed::new();
    let founding = |found: &dyn Fn() -> Found| {
        let (member, _) = bed.member(1, OpenPlace::none());
        let founded = bed
            .devices
            .found_or_join(bed.asked("k", true), member, |_| found());
        founded.unwrap_err().to_string()
    };
    // Before there was a device.
    let error = founding(&|| Err(RemoteError::refused("no chain", true).into()));
    assert!(error.contains("no chain"), "{error}");
    assert!(bed.devices.names().is_empty());
    // With one that started: it is stopped as any other.
    founding(&|| {
        Err(Box::new(Unserved {
            error: RemoteError::refused("no node", true),
            device: Some(bed.device("k", 10)),
        }))
    });
    until("the started device goes", || bed.devices.names().is_empty());
    assert_eq!(bed.log.says("gone 10"), 1);
    // By a panic: the opens that wait are told, and the next one founds.
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        founding(&|| panic!("a defect of the chain's reader"))
    }));
    assert!(panicked.is_err());
    assert!(bed.devices.names().is_empty());
    assert!(records_in(&shared_dir(bed.dir.path(), "memory")).is_empty());
    assert_eq!(bed.open("k", 1, 11).membership.record().device_id, 11);
}

#[test]
fn a_device_that_is_not_shared_is_joined_by_nobody() {
    let bed = Bed::new();
    let own = |backing, dev_id| {
        let (member, opening) = bed.member(backing, OpenPlace::none());
        let founded = bed
            .devices
            .found_or_join(bed.asked("k", false), member, |_| bed.found("k", dev_id));
        opening.opened(founded.unwrap())
    };
    let first = own(1, 10);
    assert_eq!((bed.devices.joinable(), bed.devices.of_key("k")), (0, None));
    let second = own(2, 11);
    let shared = bed.open("k", 3, 12);
    let ids = [&first, &second, &shared].map(|opened| opened.membership.record().device_id);
    assert_eq!(ids, [10, 11, 12]);
    drop(first);
    assert_eq!(
        bed.devices.of_key("k").as_deref(),
        Some(shared.membership.name())
    );
}

#[test]
fn a_founding_trades_its_block_file_place_where_a_founding_place_is_free() {
    let bed = Bed::new();
    let places = Arc::new(tokio::sync::Semaphore::new(1));
    let foundings = Arc::new(tokio::sync::Semaphore::new(1));
    let held = Arc::clone(&places).try_acquire_owned().unwrap();
    let place = OpenPlace::block_file(held, foundings);
    let trades = METRICS.device_found_place_trades_total.value();
    let (member, _opening) = bed.member(1, place.clone());
    let founded = bed
        .devices
        .found_or_join(bed.asked("k", true), member, |_| {
            // It runs on a founding place, its block-file place back.
            assert!(place.traded());
            assert_eq!(places.available_permits(), 1);
            bed.found("k", 10)
        });
    assert!(founded.is_ok());
    assert!(METRICS.device_found_place_trades_total.value() > trades);
}

#[test]
fn the_reads_move_the_count_of_one_member_and_then_of_the_next() {
    let bed = Bed::new();
    let served = Mutex::new(None);
    let (member, opening) = bed.member(1, OpenPlace::none());
    let founded = bed
        .devices
        .found_or_join(bed.asked("k", true), member, |counted| {
            *served.lock() = Some(counted);
            bed.found("k", 10)
        });
    let first = opening.opened(founded.unwrap());
    let served = served.into_inner().unwrap();
    let second = bed.open("k", 2, 11);
    served.add(5);
    assert_eq!((first.liveness.count(), second.liveness.count()), (5, 0));
    // The founder's record is its own: a member that joined publishes none of a device that plays
    // no recorded order back.
    second.membership.flush_reads().unwrap();
    first.membership.flush_reads().unwrap();
    assert!(!second.records.join(MEMORY_READS).exists());
    assert!(first.records.join(MEMORY_READS).exists());
    // The device's own count is what every member names to a keeper, the founder gone or not.
    assert_eq!(first.membership.progress(), second.membership.progress());
    assert_eq!(second.membership.progress()[0].answered, 5);
    let told = || bed.devices.answered_since();
    assert_eq!((told(), told()), (5, 0), "each request is told once");
    drop(first.membership);
    served.add(2);
    assert_eq!((first.liveness.count(), second.liveness.count()), (5, 2));
    let left = second.membership.progress();
    assert_eq!((left[0].device_id, left[0].answered), (10, 7));
    drop(second.membership);
    served.add(1);
    assert_eq!(second.liveness.count(), 2);
    // What a device answered last is told though it is gone.
    until("it goes", || bed.devices.names().is_empty());
    let last = told();
    assert!((2..=3).contains(&last), "{last}");
    assert_eq!(told(), 0);
}

#[test]
fn a_stop_that_cannot_be_recorded_is_asked_for_again() {
    let bed = Bed::new();
    bed.log.unrecorded.lock().insert(10);
    let opened = bed.open("k", 1, 10);
    let name = opened.membership.name().to_owned();
    drop(opened);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(bed.log.says("gone 10"), 0);
    // Until its stop is recorded a new process could still take it back.
    assert_eq!(bed.record(&name).device_id, 10);
    bed.log.unrecorded.lock().clear();
    until("it goes", || bed.devices.names().is_empty());
    assert_eq!(bed.log.says("gone 10"), 1);
}

#[test]
fn a_process_that_ends_stops_no_device_and_founds_none() {
    let bed = Bed::new();
    let first = bed.open("k", 1, 10);
    let second = bed.open("other", 2, 11);
    bed.devices.stopping();
    bed.log.failed.lock().insert(10);
    bed.devices.check();
    drop((first, second));
    let (member, _) = bed.member(3, OpenPlace::none());
    let refused = bed
        .devices
        .found_or_join(bed.asked("third", true), member, |_| {
            panic!("an ending process founds nothing")
        });
    assert!(refused.is_err());
    bed.devices.leave_devices();
    let mut done = bed.log.done.lock().clone();
    done.sort_unstable();
    assert_eq!(done, ["left 10", "left 11"]);
    assert_eq!(records_in(&shared_dir(bed.dir.path(), "memory")).len(), 2);
}

/// A gone process's device.
#[derive(Debug)]
struct LeftBehind {
    device: Box<Device>,
    fails: bool,
    taken: Arc<AtomicBool>,
}

impl LeftDevice for LeftBehind {
    fn block_path(&self) -> PathBuf {
        self.device.block_path()
    }
    fn unfinished(&self) -> bool {
        false
    }
    fn take_back(
        self: Box<Self>,
        _backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        self.taken.store(true, Ordering::SeqCst);
        if self.fails {
            return Err(Box::new(Unserved {
                error: RemoteError::refused("END_USER_RECOVERY fails", true),
                device: Some(self.device),
            }));
        }
        Ok(self.device)
    }
    fn give_up(self: Box<Self>) -> Box<dyn PlaneDevice> {
        self.device
    }
}

impl Bed {
    /// Two backings of one device and one of another, whose process is gone.
    fn left_behind() -> (Self, String, String) {
        let mut bed = Bed::new();
        let first = bed.open("k", 1, 10);
        let second = bed.open("k", 2, 11);
        let third = bed.open("other", 3, 12);
        let names = (
            first.membership.name().to_owned(),
            third.membership.name().to_owned(),
        );
        bed.devices.stopping();
        drop((first, second, third));
        bed.devices.leave_devices();
        bed.restart();
        bed.devices.begin_reopen();
        (bed, names.0, names.1)
    }

    fn left(&self, name: &str, fails: bool) -> (Box<dyn LeftDevice>, Arc<AtomicBool>) {
        let taken = Arc::new(AtomicBool::new(false));
        let left = LeftBehind {
            device: Box::new(Device {
                dev_id: self.record(name).device_id,
                log: Arc::clone(&self.log),
                dir: self.devices.dir_of(name),
            }),
            fails,
            taken: Arc::clone(&taken),
        };
        (Box::new(left), taken)
    }

    fn enter_left(&self, name: &str, fails: bool) -> (LeftInstance, Arc<AtomicBool>) {
        let (left, taken) = self.left(name, fails);
        let record = self.record(name);
        let entered = self.devices.enter_left(name, &record, left, |_| None);
        (entered.unwrap(), taken)
    }

    fn enter(&self, name: &str, backing: u64) -> Result<Opened> {
        let (member, opening) = self.member(backing, OpenPlace::none());
        let membership = self.devices.enter(name, member)?;
        Ok(opening.opened(membership))
    }

    fn take_back(&self, left: &LeftInstance, size: u64) {
        let prepare = |_| {
            Ok(TakeBack {
                backing: Box::new(crate::testkit::stock::Empty(size)),
                reads: None,
                part_map: None,
                read_ahead: None,
            })
        };
        let again = Duration::from_secs(1);
        assert!(self.devices.take_back(left, again, prepare, || Ok(())));
    }
}

#[test]
fn a_new_process_gives_each_backing_its_own_device_again() {
    let (bed, name, other) = Bed::left_behind();
    // A directory that names no device goes, and one that cannot be read stays.
    let dir = shared_dir(bed.dir.path(), "memory");
    std::fs::create_dir_all(dir.join("k-0000000000000001")).unwrap();
    std::fs::create_dir_all(dir.join("k-0000000000000002")).unwrap();
    std::fs::write(dir.join("k-0000000000000002").join(SHARED_DEVICE), b"{torn").unwrap();
    let left: Vec<String> = bed
        .devices
        .left()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(left, [name.clone(), other.clone()], "the oldest first");
    assert!(!dir.join("k-0000000000000001").exists());
    assert!(dir.join("k-0000000000000002").exists());

    let (taking, _) = bed.enter_left(&name, false);
    let (_, other_taken) = bed.enter_left(&other, false);
    // A backing has its device before it is taken back; a new open waits for it.
    let first = bed.enter(&name, 1).unwrap();
    assert_eq!(first.membership.record().device_id, 10);
    assert_eq!(first.membership.block_path(), Path::new("/dev/ublkb10"));
    assert!(
        first.membership.open_block().is_err(),
        "it serves nothing yet"
    );
    assert!(bed.devices.not_founding("k").is_err());
    bed.take_back(&taking, 4096);
    assert_eq!(bed.devices.standing(&name), Some(Standing::Presented));
    let second = bed.enter(&name, 2).unwrap();
    assert_eq!(bed.open("k", 4, 13).membership.name(), name);
    assert!(second.membership.open_block().is_ok());
    // Nothing goes before every backing had its say.
    std::thread::sleep(Duration::from_millis(20));
    assert!(bed.log.done.lock().is_empty());
    // Nobody named the other one, which no thread took back yet: it goes.
    bed.devices.end_reopen(false);
    until("the unused device goes", || bed.log.says("gone 12") == 1);
    assert!(!other_taken.load(Ordering::SeqCst));
    assert!(bed.enter(&other, 3).is_err());
    assert!(first.events.ended().is_none() && second.events.ended().is_none());
    ServedBacking::close(Box::new(first.membership)).unwrap();
    ServedBacking::close(Box::new(second.membership)).unwrap();
    assert_eq!(bed.log.says("gone 10"), 1);
}

#[test]
fn an_unused_device_stays_where_a_backing_could_not_be_read() {
    let (bed, name, other) = Bed::left_behind();
    for name in [&name, &other] {
        let (taking, _) = bed.enter_left(name, false);
        bed.take_back(&taking, 4096);
    }
    let first = bed.enter(&name, 1).unwrap();
    bed.devices.end_reopen(true);
    drop(first);
    std::thread::sleep(Duration::from_millis(50));
    assert!(bed.log.done.lock().is_empty());
    // One that this process founded goes with its last member.
    drop(bed.open("mine", 7, 20));
    until("its own goes", || bed.log.says("gone 20") == 1);
    // One that failed goes, whoever uses it.
    bed.log.failed.lock().insert(12);
    bed.devices.check();
    until("the failed one goes", || bed.log.says("gone 12") == 1);
}

#[test]
fn a_device_that_is_not_taken_back_ends_its_backings() {
    // Its driver's command fails; its chain does not open; its chain is of another size.
    for how in ["command", "chain", "size"] {
        let (bed, name, _) = Bed::left_behind();
        let (taking, taken) = bed.enter_left(&name, how == "command");
        let first = bed.enter(&name, 1).unwrap();
        match how {
            "chain" => assert!(bed.devices.take_back(
                &taking,
                Duration::from_secs(1),
                |_| Err(RemoteError::refused("no such object", false)),
                || panic!("nothing waits for a device that is given up"),
            )),
            "size" => bed.take_back(&taking, 8192),
            _ => bed.take_back(&taking, 4096),
        }
        assert_eq!(taken.load(Ordering::SeqCst), how == "command");
        let reason = first.events.ended().unwrap();
        assert!(!reason.is_empty(), "{how}");
        // One that comes later is told as it enters.
        assert!(bed.enter(&name, 2).is_err());
        bed.devices.end_reopen(false);
        until("it goes", || bed.log.says("gone 10") == 1);
        // A new open founds the next one meanwhile.
        assert_eq!(bed.open("k", 5, 30).membership.record().device_id, 30);
    }
}

/// An origin that is down as the process starts ends no guest: the device stays as it is, and it is
/// taken back once its chain is read, until no further try would begin in time.
#[test]
fn a_device_whose_chain_cannot_be_read_yet_waits_and_is_tried_again() {
    let (bed, name, other) = Bed::left_behind();
    let (taking, taken) = bed.enter_left(&name, false);
    let (late, _) = bed.enter_left(&other, false);
    let first = bed.enter(&name, 1).unwrap();
    let last = bed.enter(&other, 3).unwrap();
    bed.devices.end_reopen(false);
    let fails = |taking: &LeftInstance, again| {
        bed.devices.take_back(
            taking,
            again,
            |_| Err(RemoteError::refused("the origin is down", true)),
            || panic!("the driver is not asked before the chain is there"),
        )
    };
    for _ in 0..3 {
        assert!(!fails(&taking, Duration::from_secs(1)));
    }
    bed.devices.check();
    assert!(first.events.ended().is_none());
    assert_eq!(bed.devices.standing(&name), Some(Standing::Starting));
    assert!(!taken.load(Ordering::SeqCst));
    bed.take_back(&taking, 4096);
    assert_eq!(bed.devices.standing(&name), Some(Standing::Presented));
    assert!(first.events.ended().is_none());
    // The next try would begin too late: the device ends, with what the last one said.
    assert!(fails(&late, RECOVERY_WAITS));
    let reason = last.events.ended().unwrap();
    assert!(reason.contains("the origin is down"), "{reason}");
}

#[test]
fn a_device_that_is_refused_or_not_described_is_only_stopped() {
    let (bed, name, other) = Bed::left_behind();
    let record = bed.record(&name);
    let (left, _) = bed.left(&name, false);
    let entered = bed
        .devices
        .enter_left(&name, &record, left, |_| Some("not here"));
    assert!(entered.is_none());
    std::fs::write(bed.devices.dir_of(&other).join(SHARED_SPEC), b"{torn").unwrap();
    let record = bed.record(&other);
    let (left, _) = bed.left(&other, false);
    let entered = bed.devices.enter_left(&other, &record, left, |_| {
        panic!("nothing is asked of an unread specification")
    });
    assert!(entered.is_none());
    let refused = bed.enter(&name, 1).err().unwrap().to_string();
    assert!(refused.contains("not here"), "{refused}");
    assert_eq!(bed.devices.joinable(), 0);
    bed.devices.end_reopen(true);
    until("both go", || {
        bed.log.says("gone 10") == 1 && bed.log.says("gone 12") == 1
    });
}

#[test]
fn a_device_that_is_not_taken_back_in_time_is_given_up() {
    let (bed, name, _) = Bed::left_behind();
    let (taking, taken) = bed.enter_left(&name, false);
    let first = bed.enter(&name, 1).unwrap();
    bed.devices.end_reopen(false);
    bed.devices.check();
    assert!(first.events.ended().is_none());
    let mut table = bed.devices.table.lock();
    table.instances.get_mut(&name).unwrap().deadline = Some(Instant::now());
    drop(table);
    bed.devices.check();
    assert!(first.events.ended().unwrap().contains("in time"));
    until("it goes", || bed.log.says("gone 10") == 1);
    // The thread that was to take it back comes to it at last, and commands nothing.
    bed.take_back(&taking, 4096);
    assert!(!taken.load(Ordering::SeqCst));
    assert_eq!(bed.log.says("stops 10"), 1);
}

#[test]
fn a_process_that_ends_as_it_takes_devices_back_leaves_them_as_they_are() {
    let (bed, name, _) = Bed::left_behind();
    let (taking, taken) = bed.enter_left(&name, false);
    let first = bed.enter(&name, 1).unwrap();
    bed.devices.stopping();
    bed.take_back(&taking, 4096);
    drop(first);
    bed.devices.end_reopen(false);
    bed.devices.leave_devices();
    assert!(!taken.load(Ordering::SeqCst));
    assert!(bed.log.done.lock().is_empty());
    assert_eq!(bed.record(&name).device_id, 10);
}

#[test]
fn names_are_never_used_again_and_sort_by_their_age() {
    let names: Vec<String> = (0..5).map(|at| new_name(["b", "a"][at % 2])).collect();
    let ages: Vec<&str> = names.iter().map(|name| age_of(name)).collect();
    assert!(ages.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
}

fn keeping(bed: &mut Bed, most: usize, idle: usize, time: Duration) {
    let keeps = IdleDevices { most: idle, time };
    bed.devices = SharedDevices::keeping(shared_dir(bed.dir.path(), "disks"), most, keeps);
}

const LONG: Duration = Duration::from_secs(3600);

#[test]
fn a_device_that_nobody_uses_stays_for_the_next_open_of_its_bytes() {
    let mut bed = Bed::new();
    keeping(&mut bed, usize::MAX, 2, LONG);
    let first = bed.open("k", 1, 10);
    let name = first.membership.name().to_owned();
    ServedBacking::close(Box::new(first.membership)).unwrap();
    assert_eq!(bed.devices.standing(&name), Some(Standing::Presented));
    assert_eq!((bed.devices.idle(), bed.devices.joinable()), (1, 1));
    bed.devices.check();
    // The next one starts nothing, and the device's reads move its own count.
    let next = bed.open("k", 2, 11);
    assert_eq!(next.membership.name(), name);
    assert_eq!((bed.devices.idle(), next.events.ended()), (0, None));
    let table = bed.devices.table.lock();
    table.instances[&name].served.add(3);
    drop(table);
    assert_eq!(next.liveness.count(), 3);
    drop(next);

    // Of three that nobody uses the one longest so goes, and one that fails goes at once.
    drop(bed.open("l", 3, 12));
    drop(bed.open("m", 4, 13));
    until("the third goes", || bed.log.says("gone 10") == 1);
    assert_eq!(bed.devices.idle(), 2);
    bed.log.failed.lock().insert(12);
    bed.devices.check();
    until("the failed one goes", || bed.log.says("gone 12") == 1);
    // What is asked back goes, and says when.
    let ends = bed.devices.end_all_idle();
    assert_eq!(ends.len(), 1);
    ends[0].wait(Instant::now() + LONG).unwrap();
    assert_eq!(bed.log.says("gone 13"), 1);
    assert!(bed.devices.names().is_empty());
}

#[test]
fn a_device_that_nobody_used_for_its_time_goes() {
    let mut bed = Bed::new();
    keeping(&mut bed, usize::MAX, 2, Duration::from_millis(50));
    drop(bed.open("k", 1, 10));
    until("it goes", || {
        bed.devices.check();
        bed.devices.names().is_empty()
    });
    // With no time it goes with its last member.
    keeping(&mut bed, usize::MAX, 2, Duration::ZERO);
    let opened = bed.open("k", 2, 11);
    ServedBacking::close(Box::new(opened.membership)).unwrap();
    assert_eq!(bed.log.says("gone 11"), 1);
}

/// A grant of a copy of its own.
fn grant() -> Grant {
    Grant {
        blob: "layer".to_owned(),
        copy: agentrun_identity::CopyId::new_v7(),
    }
}

impl Bed {
    /// Opens the device of the key `k` under `grants`: the started device `dev_id` where it founds.
    fn open_under(&self, backing: u64, dev_id: u32, grants: &[Grant]) -> Opened {
        let mut asked = self.asked("k", true);
        if let SharedSource::Memory { spec, .. } = &mut asked.source {
            spec.grants = grants.to_vec();
        }
        let (member, opening) = self.member(backing, OpenPlace::none());
        let founds = |_| self.found("k", dev_id);
        opening.opened(self.devices.found_or_join(asked, member, founds).unwrap())
    }
}

/// The copies that a device's founder read under may be deleted once nobody uses it.
#[test]
fn an_open_that_names_other_copies_joins_no_device_that_nobody_uses() {
    let mut bed = Bed::new();
    keeping(&mut bed, usize::MAX, 2, LONG);
    let (own, other) = (grant(), grant());
    drop(bed.open_under(1, 10, std::slice::from_ref(&own)));
    let both = bed.open_under(2, 11, &[other.clone(), own]);
    assert_eq!(both.membership.record().device_id, 10);
    // One that is in use is joined whatever copies are named: its members claim their names.
    let joined = bed.open_under(3, 12, std::slice::from_ref(&other));
    assert_eq!(joined.membership.record().device_id, 10);
    drop((both, joined));
    let next = bed.open_under(4, 13, &[other]);
    assert_eq!(next.membership.record().device_id, 13);
    until("the one nobody used goes", || bed.log.says("gone 10") == 1);
}

/// A process that takes a device back knows the copies its founder read under, as the one that
/// founded it did.
#[test]
fn an_open_that_names_other_copies_joins_no_unused_device_of_a_gone_process() {
    let mut bed = Bed::new();
    keeping(&mut bed, usize::MAX, 2, LONG);
    let (own, other) = (grant(), grant());
    let opened = bed.open_under(1, 10, std::slice::from_ref(&own));
    let name = opened.membership.name().to_owned();
    bed.devices.stopping();
    bed.devices.leave_devices();
    drop(opened);
    bed.restart();
    keeping(&mut bed, usize::MAX, 2, LONG);
    bed.devices.begin_reopen();
    let (taking, _) = bed.enter_left(&name, false);
    let first = bed.enter(&name, 1).unwrap();
    bed.take_back(&taking, 4096);
    bed.devices.end_reopen(false);
    drop(first);
    assert_eq!(bed.devices.idle(), 1);
    drop(bed.open_under(2, 11, &[own]));
    assert_eq!((bed.devices.idle(), bed.log.says("gone 10")), (1, 0));
    let next = bed.open_under(3, 12, &[other]);
    assert_eq!(next.membership.record().device_id, 12);
    until("the one nobody used goes", || bed.log.says("gone 10") == 1);
}

#[test]
fn a_device_that_nobody_uses_gives_way_to_a_founding_and_goes_before_the_process() {
    let mut bed = Bed::new();
    keeping(&mut bed, 1, 4, LONG);
    drop(bed.open("k", 1, 10));
    let next = bed.open("l", 2, 11);
    until("it goes", || bed.log.says("gone 10") == 1);
    assert_eq!(bed.devices.names(), [next.membership.name()]);

    keeping(&mut bed, usize::MAX, 4, LONG);
    drop(bed.open("m", 3, 12));
    let used = bed.open("n", 4, 13);
    bed.devices.stopping();
    bed.devices.leave_devices();
    assert_eq!((bed.log.says("gone 12"), bed.log.says("left 13")), (1, 1));
    assert_eq!(bed.log.says("stops 13"), 0);
    drop(used);
}

/// However many devices go at once, no more than the bound of them are stopped at once, and each
/// goes in the end.
#[test]
fn many_devices_that_go_share_the_threads_that_stop_them() {
    let bed = Bed::new();
    let count = u32::try_from(STOP_THREADS).unwrap() + 3;
    let opened: Vec<_> = (0..count)
        .map(|n| bed.open(&format!("k{n}"), u64::from(n) + 1, n))
        .collect();
    bed.log.held.lock().extend(0..count);
    drop(opened);
    let begun = || {
        let done = bed.log.done.lock();
        done.iter().filter(|done| done.starts_with("stops")).count()
    };
    until("every thread has one", || begun() == STOP_THREADS);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(begun(), STOP_THREADS);
    assert_eq!(bed.devices.table.lock().stoppers, STOP_THREADS);
    for n in 0..count {
        bed.log.free(n);
    }
    until("they go", || bed.devices.names().is_empty());
    until("no thread stays", || bed.devices.table.lock().stoppers == 0);
    assert_eq!(begun(), STOP_THREADS + 3);
}
