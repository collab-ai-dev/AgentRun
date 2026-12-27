use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_aspace_sys::numbers::{Named, NumberSlot};

use super::*;
use crate::fs::fd::{FdTable, OpenFileInit};
use crate::fs::types::{FileId, O_CLOEXEC, O_PATH, O_RDONLY, O_WRONLY};
use crate::platform::numbers::HeapNumbers;
use crate::platform::{Host, HostFd, SpaceCore};
use crate::testhost::fs::Caller;
use crate::testhost::{TestHost, TestSpace};

// ------------------------------------------------------------------ the table's store

struct Fixture {
    host: Arc<dyn Host>,
    space: Arc<TestSpace>,
    dyn_space: Arc<dyn Space>,
    map: Arc<dyn Any + Send + Sync>,
}

impl Fixture {
    fn new() -> Fixture {
        let space = Arc::new(TestSpace::new());
        space.offers_numbers.store(true, Ordering::SeqCst);
        Fixture {
            host: Arc::new(TestHost::new()),
            dyn_space: Arc::clone(&space) as Arc<dyn Space>,
            space,
            map: Arc::new(0u8),
        }
    }

    fn regular(&self, real: i32) -> Arc<OpenFile> {
        OpenFile::new(OpenFileInit {
            kind: FileKind::Regular,
            status: O_RDONLY,
            real: Some(HostFd::new(real, Arc::clone(&self.host))),
            path: None,
            mount: 0,
            id: FileId::default(),
            object: None,
        })
    }

    fn pages(&self) -> Arc<HeapNumbers> {
        self.space
            .heap_numbers()
            .unwrap_or_else(|| panic!("the space made its pages"))
    }

    fn slot(&self, n: i32) -> Named {
        self.pages()
            .pages
            .read(n)
            .map_or(Named::Nothing, NumberSlot::named)
    }

    /// One ask for the slot of `n` (holding `file`), `real` named.
    fn ask(&self, t: &FdTable, n: i32, file: &Arc<OpenFile>, real: Option<i32>) -> bool {
        let map = Arc::downgrade(&self.map);
        t.name(
            n,
            file,
            &Ask {
                space: &self.dyn_space,
                map: &map,
                real,
                units: ASK_UNITS,
            },
        )
    }

    /// A table that took the pages: 22 asks of a file at number 0 (the last names it).
    fn table_with_pages(&self) -> (FdTable, Arc<OpenFile>) {
        let t = FdTable::default();
        let f = self.regular(100);
        assert_eq!(
            t.insert(Arc::clone(&f), 0, false, 1 << 20).map(|x| x.0),
            Ok(0)
        );
        for _ in 0..21 {
            assert!(!self.ask(&t, 0, &f, Some(100)), "below 64 units nothing");
        }
        assert!(
            self.ask(&t, 0, &f, Some(100)),
            "the 22nd ask takes the pages"
        );
        (t, f)
    }
}

#[test]
fn a_table_takes_the_pages_at_64_units_of_asks() {
    let fx = Fixture::new();
    let (t, _) = fx.table_with_pages();
    assert!(matches!(fx.slot(0), Named::File { fd: 100, .. }));
    assert_eq!(t.slots_state(), (1, false));
}

#[test]
fn a_table_takes_the_pages_at_its_32nd_open() {
    let fx = Fixture::new();
    let t = FdTable::default();
    for i in 0..31 {
        let f = fx.regular(200 + i);
        let (_, _, naming) = t
            .insert_naming(f, 0, false, 1 << 20, &fx.dyn_space, 200 + i, true)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(naming, OpenNaming::Nothing, "open {i}");
    }
    let f = fx.regular(231);
    let (n, _, naming) = t
        .insert_naming(f, 0, false, 1 << 20, &fx.dyn_space, 231, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((n, naming), (31, OpenNaming::Due));
    assert!(
        fx.space.heap_numbers().is_none(),
        "a due open takes nothing"
    );
}

#[test]
fn an_open_on_a_table_with_pages_enters_or_binds() {
    let fx = Fixture::new();
    let (t, _) = fx.table_with_pages();
    let f = fx.regular(300);
    let (n, _, naming) = t
        .insert_naming(f, 0, false, 1 << 20, &fx.dyn_space, 300, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((n, naming), (1, OpenNaming::Entered));
    assert!(matches!(fx.slot(1), Named::File { fd: 300, .. }));
    let g = fx.regular(301);
    let (n, _, naming) = t
        .insert_naming(g, 0, false, 1 << 20, &fx.dyn_space, 301, false)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((n, naming), (2, OpenNaming::Bound));
    assert_eq!(fx.slot(2), Named::Nothing);
    // Another space's open answers "due": the slower path judges the record.
    let other: Arc<dyn Space> = Arc::new(TestSpace::new());
    let h = fx.regular(302);
    let (_, _, naming) = t
        .insert_naming(h, 0, false, 1 << 20, &other, 302, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(naming, OpenNaming::Due);
}

#[test]
fn every_way_out_of_a_number_clears_its_slot_first() {
    let fx = Fixture::new();
    let (t, f) = fx.table_with_pages();
    let name = |n: i32, real: i32| {
        let g = fx.regular(real);
        t.set(n, Arc::clone(&g), false).unwrap();
        assert!(fx.ask(&t, n, &g, Some(real)));
        assert!(matches!(fx.slot(n), Named::File { fd, .. } if fd == real));
        g
    };
    // A remove.
    assert!(t.remove(0).is_some());
    assert_eq!(fx.slot(0), Named::Nothing);
    drop(f);
    // A replace (`dup2`): the slot is clear before the new file is at the number.
    let _g = name(5, 105);
    let pipe = OpenFile::new(OpenFileInit {
        kind: FileKind::Pipe,
        status: 0,
        real: None,
        path: None,
        mount: 0,
        id: FileId::default(),
        object: None,
    });
    let old = t.set(5, pipe, false).unwrap();
    assert!(old.is_some_and(|e| !e.named()));
    assert_eq!(fx.slot(5), Named::Nothing);
    // `close_range`, close-on-exec and the end of every entry.
    let _a = name(6, 106);
    let _b = name(7, 107);
    assert_eq!(t.remove_range(6, 6).len(), 1);
    assert_eq!(fx.slot(6), Named::Nothing);
    assert!(t.set_cloexec(7, true).is_ok());
    assert!(
        matches!(fx.slot(7), Named::File { .. }),
        "a flag change keeps it"
    );
    assert_eq!(t.take_cloexec().len(), 1);
    assert_eq!(fx.slot(7), Named::Nothing);
    let _c = name(8, 108);
    let _d = name(9, 109);
    assert_eq!(t.slots_state().0, 2);
    t.take_all();
    assert_eq!((fx.slot(8), fx.slot(9)), (Named::Nothing, Named::Nothing));
    assert_eq!(t.slots_state().0, 0);
}

#[test]
fn the_end_of_a_table_clears_every_slot_it_wrote() {
    let fx = Fixture::new();
    let (t, f) = fx.table_with_pages();
    let pages = fx.pages();
    drop(t);
    drop(f);
    assert_eq!(pages.pages.read(0), Some(NumberSlot::EMPTY));
}

#[test]
fn a_copy_holds_no_pages_and_no_slot() {
    let fx = Fixture::new();
    let (t, f) = fx.table_with_pages();
    let copy = t.copy();
    assert_eq!(copy.slots_state(), (0, false));
    assert!(copy.entry(0).is_some_and(|e| !e.named()));
    // The copy's removal clears nothing of the original's.
    drop(copy.remove(0));
    assert!(matches!(fx.slot(0), Named::File { .. }));
    // The copy starts its own units: one ask does not name.
    let copy = t.copy();
    assert!(!fx.ask(&copy, 0, &f, Some(100)));
    let off = t.copy_off();
    assert_eq!(off.slots_state(), (0, true));
}

#[test]
fn a_number_that_holds_another_file_or_a_shared_map_is_not_named() {
    let fx = Fixture::new();
    let (t, f) = fx.table_with_pages();
    let g = fx.regular(120);
    assert!(!fx.ask(&t, 0, &g, Some(120)), "another file");
    assert!(!fx.ask(&t, 3, &f, Some(100)), "a free number");
    let h = fx.regular(121);
    assert_eq!(
        t.insert(Arc::clone(&h), 0, false, 1 << 20).map(|x| x.0),
        Ok(1)
    );
    let sharer = Arc::clone(&fx.map);
    assert!(!fx.ask(&t, 1, &h, Some(121)), "a second hold of the map");
    drop(sharer);
    assert!(fx.ask(&t, 1, &h, Some(121)));
    // An entry named already answers yes and writes nothing new.
    let before = fx.pages().pages.read(1);
    assert!(fx.ask(&t, 1, &h, Some(121)));
    assert_eq!(fx.pages().pages.read(1), before);
}

#[test]
fn a_clone_sharing_the_map_keeps_opens_from_naming_while_it_holds_it() {
    let fx = Fixture::new();
    let (t, _f) = fx.table_with_pages();
    let child = Arc::clone(&fx.map);
    t.map_shared(Arc::downgrade(&fx.map));
    assert_eq!(fx.slot(0), Named::Nothing, "the parent's slots go");
    let g = fx.regular(130);
    let (n, _, naming) = t
        .insert_naming(g, 0, false, 1 << 20, &fx.dyn_space, 130, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(naming, OpenNaming::Nothing);
    drop(child);
    let h = fx.regular(131);
    let (m, _, naming) = t
        .insert_naming(h, 0, false, 1 << 20, &fx.dyn_space, 131, true)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((m, naming), (n + 1, OpenNaming::Entered));
}

#[test]
fn another_live_space_turns_naming_off_and_an_ended_one_starts_over() {
    let fx = Fixture::new();
    let (t, f) = fx.table_with_pages();
    // The same table met by a thread of another space (`CLONE_FILES` without `CLONE_VM`).
    let other = Fixture::new();
    let map = Arc::downgrade(&fx.map);
    let ask = Ask {
        space: &other.dyn_space,
        map: &map,
        real: Some(100),
        units: ASK_UNITS,
    };
    assert!(!t.name(0, &f, &ask));
    assert_eq!(fx.slot(0), Named::Nothing);
    assert_eq!(t.slots_state(), (0, true));
    assert!(!fx.ask(&t, 0, &f, Some(100)), "naming stays off");
    // An exec starts over.
    t.reset_slots();
    assert_eq!(t.slots_state(), (0, false));

    let (t, f) = fx.table_with_pages();
    fx.pages().end();
    // The ended space's pages go; the units start at 0, so one ask names nothing.
    assert!(!fx.ask(&t, 0, &f, Some(100)));
    assert_eq!(t.slots_state(), (0, false));
}

#[test]
fn a_number_of_a_later_page_maps_it_once() {
    let fx = Fixture::new();
    let (t, _) = fx.table_with_pages();
    let f = fx.regular(140);
    t.set(1000, Arc::clone(&f), false).unwrap();
    assert!(fx.ask(&t, 1000, &f, Some(140)));
    assert!(matches!(fx.slot(1000), Named::File { fd: 140, .. }));
    assert_eq!(fx.pages().pages.mapped(), 2);
    fx.pages().fail_more();
    let g = fx.regular(141);
    t.set(2000, Arc::clone(&g), false).unwrap();
    assert!(!fx.ask(&t, 2000, &g, Some(141)), "a page that fails to map");
    let h = fx.regular(142);
    t.set(300_000, Arc::clone(&h), false).unwrap();
    assert!(!fx.ask(&t, 300_000, &h, Some(142)), "a number with no slot");
}

#[test]
fn a_sink_is_named_by_the_same_store() {
    let fx = Fixture::new();
    let (t, f) = fx.table_with_pages();
    drop(t.remove(0));
    t.set(0, Arc::clone(&f), false).unwrap();
    assert!(fx.ask(&t, 0, &f, None));
    assert!(matches!(fx.slot(0), Named::Sink { .. }));
    drop(t.remove(0));
    assert_eq!(fx.slot(0), Named::Nothing);
}

#[test]
fn the_filesystems_of_the_answers() {
    for m in [
        EXT4_MAGIC,
        TMPFS_MAGIC,
        XFS_MAGIC,
        BTRFS_MAGIC,
        NFS_MAGIC,
        OVERLAY_MAGIC,
    ] {
        assert_eq!(fs_answers(m), FsAnswers::Every, "{m:#x}");
    }
    assert_eq!(fs_answers(FUSE_MAGIC), FsAnswers::IfSeeks);
    assert_eq!(fs_answers(0x9fa0), FsAnswers::None, "procfs");
    assert_eq!(fs_answers(0), FsAnswers::None);
}

#[test]
fn the_direct_count_asks_at_the_8th_call_once() {
    let fx = Fixture::new();
    let f = fx.regular(150);
    let mut asks = 0;
    for _ in 0..7 {
        assert!(!f.direct_turn(|| {
            asks += 1;
            true
        }));
    }
    assert_eq!(asks, 0);
    assert!(f.direct_turn(|| {
        asks += 1;
        true
    }));
    assert!(f.direct_turn(|| panic!("asked once")));
    let g = fx.regular(151);
    for _ in 0..7 {
        g.direct_turn(|| panic!("calls 1 to 7 only count"));
    }
    assert!(!g.direct_turn(|| false));
    assert!(!g.direct_turn(|| panic!("never is kept")));
    let h = fx.regular(152);
    assert!(h.direct_now(|| true));
    assert!(h.direct_turn(|| panic!("an open's answer is kept")));
}

// ------------------------------------------------------------------ the calls

fn caller() -> Caller {
    let c = Caller::new(|fs, dev| {
        fs.dir(dev, b"data", 0o755);
        for i in 0..40 {
            fs.file(dev, format!("data/f{i}").as_bytes(), b"abcdefgh", 0o644);
        }
        fs.dir(dev, b"d", 0o755);
    });
    c.world
        .space_of(&c.ctx)
        .offers_numbers
        .store(true, Ordering::SeqCst);
    c.fs().runs_direct(true);
    c
}

fn space(c: &Caller) -> Arc<TestSpace> {
    c.world.space_of(&c.ctx)
}

fn slot_of(c: &Caller, n: i32) -> Named {
    space(c)
        .heap_numbers()
        .and_then(|p| p.pages.read(n))
        .map_or(Named::Nothing, NumberSlot::named)
}

fn file_answers(c: &Caller) -> usize {
    let p = space(c).published();
    FILE_CALLS
        .iter()
        .filter(|&&n| p.get(&u64::from(n)) == Some(&Answer::File))
        .count()
}

fn open(c: &mut Caller, i: usize) -> i32 {
    c.open(format!("/data/f{i}").as_bytes(), O_RDONLY | O_CLOEXEC, 0)
        .unwrap_or_else(|e| panic!("open {i}: {e}"))
}

#[test]
fn the_32nd_open_takes_the_pages_and_later_opens_are_entered() {
    let mut c = caller();
    let mut numbers = Vec::new();
    for i in 0..31 {
        numbers.push(open(&mut c, i));
    }
    assert!(space(&c).heap_numbers().is_none());
    assert_eq!(file_answers(&c), 0);
    let n = open(&mut c, 31);
    assert!(matches!(slot_of(&c, n), Named::File { .. }));
    assert_eq!(
        file_answers(&c),
        4,
        "the slot publishes the four file answers"
    );
    // The files opened before have no slot; the next open is entered from its first call.
    assert_eq!(slot_of(&c, numbers[0]), Named::Nothing);
    let m = open(&mut c, 32);
    assert!(matches!(slot_of(&c, m), Named::File { .. }));
    // A close clears the slot before the number can name another file.
    assert_eq!(c.call(crate::sys::nr::CLOSE, &[m as u64]), Ok(0));
    assert_eq!(slot_of(&c, m), Named::Nothing);
    // A directory, an `O_PATH` file and `openat2` get no slot at their open.
    let d = c.open(b"/d", O_RDONLY, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(slot_of(&c, d), Named::Nothing);
    let p = c
        .open(b"/data/f1", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(slot_of(&c, p), Named::Nothing);
}

#[test]
fn a_file_asks_at_its_8th_call_and_a_filesystem_that_refuses_is_asked_once() {
    let mut c = caller();
    let n = open(&mut c, 0);
    let buf = c.alloc(8);
    for _ in 0..7 {
        // The test host's real files serve no seek; the ask comes before the call's data.
        let _ = c.call(crate::sys::nr::LSEEK, &[n as u64, 1, 0]);
    }
    assert_eq!(c.fs().direct_asks.load(Ordering::SeqCst), 0);
    let _ = c.call(crate::sys::nr::LSEEK, &[n as u64, 0, 0]);
    assert_eq!(c.fs().direct_asks.load(Ordering::SeqCst), 1);
    // Below 64 units the table takes nothing.
    assert!(space(&c).heap_numbers().is_none());
    // The open counted 2 units: with 20 more asks (3 units each) the 21st takes the pages.
    let stat = c.alloc(144);
    for _ in 0..19 {
        assert_eq!(c.call(crate::sys::nr::FSTAT, &[n as u64, stat]), Ok(0));
    }
    assert!(space(&c).heap_numbers().is_none());
    let _ = c.call(crate::sys::nr::PREAD64, &[n as u64, buf, 2, 0]);
    assert!(matches!(slot_of(&c, n), Named::File { .. }));
    assert_eq!(file_answers(&c), 4);
    assert_eq!(c.fs().direct_asks.load(Ordering::SeqCst), 1, "asked once");

    // A filesystem that refuses is asked once and never again.
    c.fs().runs_direct(false);
    let m = open(&mut c, 1);
    for _ in 0..20 {
        let _ = c.call(crate::sys::nr::READ, &[m as u64, buf, 1]);
    }
    assert_eq!(c.fs().direct_asks.load(Ordering::SeqCst), 2);
    assert_eq!(slot_of(&c, m), Named::Nothing);
}

#[test]
fn a_thread_that_may_not_have_file_answers_asks_nothing() {
    let mut c = caller();
    c.ctx
        .thread
        .set_work(crate::task::thread::WORK_TRACED, false, false, false);
    for i in 0..40 {
        let n = open(&mut c, i);
        let buf = c.alloc(8);
        for _ in 0..10 {
            let _ = c.call(crate::sys::nr::READ, &[n as u64, buf, 1]);
        }
    }
    assert!(space(&c).heap_numbers().is_none());
    assert_eq!(c.fs().direct_asks.load(Ordering::SeqCst), 0);
    assert_eq!(file_answers(&c), 0);
}

#[test]
fn a_null_device_becomes_a_sink_and_a_dup2_onto_it_clears_the_slot_before_it_returns() {
    let mut c = caller();
    let n = match c.open(b"/dev/null", O_WRONLY, 0) {
        Ok(n) => n,
        Err(e) => panic!("/dev/null: {e}"),
    };
    let buf = c.alloc(16);
    let mut writes = 0;
    while slot_of(&c, n) == Named::Nothing {
        assert_eq!(c.call(crate::sys::nr::WRITE, &[n as u64, buf, 16]), Ok(16));
        writes += 1;
        assert!(writes <= 7 + 22, "the sink comes by the 22nd ask");
    }
    assert_eq!(writes, 7 + 22);
    assert!(matches!(slot_of(&c, n), Named::Sink { .. }));
    assert_eq!(
        space(&c).published().get(&u64::from(crate::sys::nr::WRITE)),
        Some(&Answer::File)
    );
    // A dup2 of another file onto the sink's number: the slot is clear when the call returns.
    let fds = c.alloc(8);
    assert_eq!(c.call(crate::sys::nr::PIPE2, &[fds, 0]), Ok(0));
    let w = i32::from_ne_bytes(c.read(fds + 4, 4).try_into().unwrap_or([0; 4]));
    assert_eq!(
        c.call(crate::sys::nr::DUP2, &[w as u64, n as u64]),
        Ok(n as u64)
    );
    assert_eq!(slot_of(&c, n), Named::Nothing);
    // A read-only `/dev/null` asks for nothing.
    let r = c
        .open(b"/dev/null", O_RDONLY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    for _ in 0..40 {
        let _ = c.call(crate::sys::nr::WRITE, &[r as u64, buf, 1]);
    }
    assert_eq!(slot_of(&c, r), Named::Nothing);
}

#[test]
fn an_exec_clears_the_slots_and_starts_the_units_over() {
    let mut c = caller();
    for i in 0..32 {
        open(&mut c, i);
    }
    let n = open(&mut c, 32);
    assert!(matches!(slot_of(&c, n), Named::File { .. }));
    crate::fs::exec_files(&mut c.ctx);
    assert_eq!(slot_of(&c, n), Named::Nothing);
    assert_eq!(crate::fs::fd::table(&mut c.ctx).slots_state(), (0, false));
}

#[test]
fn a_thread_clone_without_its_table_turns_naming_off() {
    let mut c = caller();
    for i in 0..33 {
        open(&mut c, i);
    }
    let named = crate::fs::fd::table(&mut c.ctx).slots_state().0;
    assert!(named > 0);
    // `unshare(CLONE_FILES)` of a table no other thread holds keeps it and its slots.
    assert_eq!(
        c.call(crate::sys::nr::UNSHARE, &[crate::proc::clone::CLONE_FILES]),
        Ok(0)
    );
    let table = crate::fs::fd::table(&mut c.ctx);
    assert_eq!(table.slots_state().0, named);
    // A thread clone without CLONE_FILES: both tables name nothing until an exec.
    table.clear_slots(true);
    assert_eq!(table.slots_state(), (0, true));
    let m = open(&mut c, 34);
    assert_eq!(slot_of(&c, m), Named::Nothing);
}

#[test]
fn space_core_numbers_default_is_none() {
    let s = TestSpace::new();
    assert!(SpaceCore::numbers(&s).is_none());
}

/// The real descriptor of number `n`.
fn real_of(c: &mut Caller, n: i32) -> i32 {
    crate::fs::fd::file(&mut c.ctx, n)
        .ok()
        .and_then(|f| f.raw())
        .unwrap_or_else(|| panic!("number {n} holds no real file"))
}

/// Whether the switcher answers call `nr` of number `n`: the call's published answer is the
/// file's, and the number's slot names the file's real descriptor.
fn switcher_answers(c: &mut Caller, nr: u32, n: i32) -> bool {
    let real = real_of(c, n);
    space(c).published().get(&u64::from(nr)) == Some(&Answer::File)
        && matches!(slot_of(c, n), Named::File { fd, .. } if fd == real)
}

/// Call `nr` of number `args[0]` as the switcher meets it: answered there (0, reaching no
/// handler, counted in `answered`) when the switcher answers it, else served.
fn switcher_call(c: &mut Caller, nr: u32, args: &[u64], answered: &mut usize) -> SysResult<u64> {
    if switcher_answers(c, nr, args[0] as i32) {
        *answered += 1;
        return Ok(0);
    }
    c.call(nr, args)
}

/// The calls armed since the last look, and the thread's flag, which must say the same.
fn take_armed(c: &mut Caller) -> Vec<crate::testhost::ArmedCall> {
    let calls = std::mem::take(&mut *space(c).armed.lock().unwrap());
    let flag = std::mem::replace(&mut c.ctx.carry.armed, false);
    assert_eq!(flag, !calls.is_empty(), "the armed flag for {calls:?}");
    calls
}

fn direct_asks(c: &Caller) -> usize {
    c.fs().direct_asks.load(Ordering::SeqCst)
}

#[test]
fn a_carried_fstat_counts_toward_the_slot_of_a_file_that_had_none_at_its_open() {
    let mut c = caller();
    // 31 opens: 62 units, no pages, no slot, nothing published.
    let numbers: Vec<i32> = (0..31).map(|i| open(&mut c, i)).collect();
    let n = numbers[0];
    assert!(space(&c).heap_numbers().is_none());
    assert_eq!(slot_of(&c, n), Named::Nothing);
    assert_eq!(file_answers(&c), 0);
    let real = real_of(&mut c, n);
    let stat = c.alloc(144);
    space(&c).carries.store(true, Ordering::SeqCst);
    let carried = (nr::FSTAT, [real as u64, stat, 0, 0, 0, 0], u32::MAX, 0);
    // Calls 1 to 7 are carried and only count.
    for i in 1..=7 {
        assert_eq!(c.call(nr::FSTAT, &[n as u64, stat]), Ok(0), "call {i}");
        assert_eq!(take_armed(&mut c), [carried], "call {i}");
        assert_eq!(direct_asks(&c), 0, "call {i}");
        assert!(space(&c).heap_numbers().is_none(), "call {i}");
    }
    // The 8th asks, still carried: its ask brings the table to 65 units, so it takes its pages
    // and the number gets its slot.
    assert_eq!(c.call(nr::FSTAT, &[n as u64, stat]), Ok(0));
    assert_eq!(take_armed(&mut c), [carried]);
    assert_eq!(direct_asks(&c), 1);
    assert!(space(&c).heap_numbers().is_some());
    assert!(matches!(slot_of(&c, n), Named::File { fd, .. } if fd == real));
    assert_eq!(file_answers(&c), 4);
    // Calls 9 to 20 are the switcher's: no handler, nothing armed, no ask.
    let mut answered = 0;
    for i in 9..=20 {
        assert!(switcher_answers(&mut c, nr::FSTAT, n), "call {i}");
        assert_eq!(
            switcher_call(&mut c, nr::FSTAT, &[n as u64, stat], &mut answered),
            Ok(0),
            "call {i}"
        );
        assert!(take_armed(&mut c).is_empty(), "call {i}");
        assert_eq!(direct_asks(&c), 1, "call {i}");
    }
    assert_eq!(answered, 12);
}

#[test]
fn an_o_path_fstat_never_counts() {
    // A fresh caller: no other open adds to the table's units.
    let mut c = caller();
    let p = c
        .open(b"/data/f1", O_PATH, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    let stat = c.alloc(144);
    space(&c).carries.store(true, Ordering::SeqCst);
    for i in 0..10 {
        // Served by the sentry: the guest's `fstat` is refused an `O_PATH` descriptor.
        assert_eq!(c.call(nr::FSTAT, &[p as u64, stat]), Ok(0), "call {i}");
        assert!(take_armed(&mut c).is_empty(), "call {i}");
    }
    assert_eq!(direct_asks(&c), 0);
    assert_eq!(slot_of(&c, p), Named::Nothing);
    assert_eq!(file_answers(&c), 0);
}

#[test]
fn reads_and_fstats_count_toward_the_same_8th_call() {
    let mut c = caller();
    let n = open(&mut c, 0);
    let buf = c.alloc(8);
    let stat = c.alloc(144);
    space(&c).carries.store(true, Ordering::SeqCst);
    for i in 1..=7 {
        let answer = if i % 2 == 1 {
            c.call(nr::READ, &[n as u64, buf, 1])
        } else {
            c.call(nr::FSTAT, &[n as u64, stat])
        };
        assert_eq!(answer, Ok(0), "call {i}");
        assert_eq!(take_armed(&mut c).len(), 1, "call {i}");
        assert_eq!(direct_asks(&c), 0, "call {i}");
    }
    assert_eq!(c.call(nr::FSTAT, &[n as u64, stat]), Ok(0));
    assert_eq!(take_armed(&mut c).len(), 1);
    assert_eq!(direct_asks(&c), 1, "the 8th call asks");
    // The answer is kept: no later call asks again.
    for _ in 0..4 {
        assert_eq!(c.call(nr::READ, &[n as u64, buf, 1]), Ok(0));
        assert_eq!(c.call(nr::FSTAT, &[n as u64, stat]), Ok(0));
        take_armed(&mut c);
    }
    assert_eq!(direct_asks(&c), 1);
}
