use std::cell::{Cell, RefCell};

use super::*;

type OnPause = RefCell<Option<Box<dyn Fn(&Fake)>>>;

/// A cgroup whose files are set by the test; each pause moves the clock.
#[derive(Default)]
struct Fake {
    events: RefCell<String>,
    stat: RefCell<String>,
    high: RefCell<String>,
    max: RefCell<String>,
    clock: Cell<u64>,
    on_pause: OnPause,
}

impl Cgroup for Fake {
    fn read(&self, file: File, buf: &mut [u8]) -> Result<usize, i32> {
        let text = match file {
            File::Events => self.events.borrow().clone(),
            File::Stat => self.stat.borrow().clone(),
            File::High => self.high.borrow().clone(),
            File::Max => self.max.borrow().clone(),
        };
        if text.is_empty() {
            return Err(2);
        }
        buf[..text.len()].copy_from_slice(text.as_bytes());
        Ok(text.len())
    }
    fn wait(&self, _: Option<Duration>) {}
    fn now(&self) -> Duration {
        Duration::from_millis(self.clock.get())
    }
    fn pause(&self, d: Duration) {
        self.clock.set(self.clock.get() + d.as_millis() as u64);
        if let Some(f) = &*self.on_pause.borrow() {
            f(self);
        }
    }
}

#[derive(Default)]
struct Table {
    procs: Vec<Victim>,
    ended: RefCell<Vec<(i32, Cause)>>,
    /// The process ended last has not exited yet.
    holds: Cell<bool>,
}

impl Ender for Table {
    fn candidates(&self, out: &mut Vec<Victim>) {
        out.clear();
        out.extend(self.procs.iter().cloned());
    }
    fn end(&self, v: &Victim, cause: Cause) {
        self.ended.borrow_mut().push((v.pid, cause));
    }
    fn last_holds_memory(&self) -> bool {
        self.holds.get()
    }
}

const MIB: u64 = 1 << 20;

fn fake(anon: u64, high_events: u64) -> Fake {
    let f = Fake::default();
    set(&f, anon, high_events);
    *f.high.borrow_mut() = format!("{}\n", 100 * MIB);
    *f.max.borrow_mut() = format!("{}\n", 107 * MIB);
    f
}

fn set(f: &Fake, anon: u64, high_events: u64) {
    *f.events.borrow_mut() = format!("low 0\nhigh {high_events}\nmax 0\noom 0\noom_kill 0\n");
    *f.stat.borrow_mut() = format!("anon {anon}\nfile 0\nshmem 0\nkernel 0\n");
}

fn table() -> Table {
    Table {
        procs: vec![
            Victim {
                pid: 2,
                comm: "sh".into(),
                pages: 100,
                oom_score_adj: 0,
            },
            Victim {
                pid: 3,
                comm: "big".into(),
                pages: 20_000,
                oom_score_adj: 0,
            },
            Victim {
                pid: 4,
                comm: "kept".into(),
                pages: 30_000,
                oom_score_adj: -1000,
            },
        ],
        ..Table::default()
    }
}

#[test]
fn a_wall_at_the_soft_limit_ends_the_heaviest_process() {
    let f = fake(10 * MIB, 0);
    let t = table();
    let mut w = MemoryWatch::new(Arc::new(AtomicBool::new(false)));
    w.first_look(&f);
    set(&f, 99 * MIB, 1);
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    assert_eq!(*t.ended.borrow(), vec![(3, Cause::Wall)]);
}

#[test]
fn early_kills_off_ends_nothing() {
    let f = fake(10 * MIB, 0);
    let t = table();
    let mut w = MemoryWatch::new(Arc::new(AtomicBool::new(true)));
    w.first_look(&f);
    set(&f, 99 * MIB, 1);
    assert_eq!(w.look(&f, &t), Look::Nothing);
    assert!(t.ended.borrow().is_empty());
}

#[test]
fn no_soft_limit_or_no_rise_ends_nothing() {
    let f = fake(99 * MIB, 0);
    let t = table();
    let mut w = MemoryWatch::new(Arc::new(AtomicBool::new(false)));
    w.first_look(&f);
    assert_eq!(w.look(&f, &t), Look::Nothing, "no event rose");
    *f.high.borrow_mut() = "max\n".into();
    set(&f, 99 * MIB, 5);
    assert_eq!(
        w.look(&f, &t),
        Look::Nothing,
        "a high of max is no soft limit"
    );
}

#[test]
fn the_gap_is_lifted_when_the_memory_comes_back() {
    let f = fake(10 * MIB, 0);
    let t = table();
    let mut w = MemoryWatch::new(Arc::new(AtomicBool::new(false)));
    w.first_look(&f);
    set(&f, 99 * MIB, 1);
    *f.on_pause.borrow_mut() = Some(Box::new(|f: &Fake| set(f, 10 * MIB, 1)));
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    *f.on_pause.borrow_mut() = None;
    set(&f, 99 * MIB, 2);
    assert_eq!(
        w.look(&f, &t),
        Look::Ended(Cause::Wall),
        "the lifted gap lets a second end through"
    );
    assert_eq!(t.ended.borrow().len(), 2);
}

#[test]
fn without_the_lift_the_wait_reads_every_20_ms_for_2_s() {
    let f = fake(10 * MIB, 0);
    let t = table();
    let mut w = MemoryWatch::new(Arc::new(AtomicBool::new(false)));
    w.first_look(&f);
    set(&f, 99 * MIB, 1);
    let before = f.clock.get();
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    assert_eq!(f.clock.get() - before, 2000);
}

/// On a busy host a large process takes longer to exit than the gap between two ends: a second
/// process of the tenant must not go for memory that is already on its way back.
#[test]
fn no_second_process_ends_while_the_first_still_holds_its_memory() {
    let f = fake(10 * MIB, 0);
    let t = table();
    let mut w = MemoryWatch::new(Arc::new(AtomicBool::new(false)));
    w.first_look(&f);
    set(&f, 99 * MIB, 1);
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    let ended = f.clock.get();
    t.holds.set(true);
    let mut events = 1;
    loop {
        events += 1;
        set(&f, 99 * MIB, events);
        if w.look(&f, &t) != Look::Nothing {
            break;
        }
        assert_eq!(t.ended.borrow().len(), 1);
        f.pause(PAUSE);
    }
    // One that does not exit at all is not waited for without end.
    let waited = f.clock.get() - RECOVER.as_millis() as u64 - ended;
    assert!((8_000..12_000).contains(&waited), "{waited} ms");

    // One that has let go is not waited for past the gap.
    t.holds.set(false);
    events += 1;
    set(&f, 99 * MIB, events);
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    assert_eq!(t.ended.borrow().len(), 3);
}

/// Several allocators at the wall: the end of one does not stop the others, whose charges pass
/// the memory on its way back. The watch waits for that memory only while nothing else grows.
#[test]
fn a_second_process_ends_while_others_still_charge_past_the_first() {
    let f = fake(10 * MIB, 0);
    let t = table();
    t.holds.set(true);
    let mut w = MemoryWatch::new(Arc::new(AtomicBool::new(false)));
    w.first_look(&f);
    set(&f, 99 * MIB, 1);
    // Held memory grows by more than the margin (1.5625 MiB of 100) while the first exits.
    *f.on_pause.borrow_mut() = Some(Box::new(|f: &Fake| set(f, 101 * MIB, 1)));
    let before = f.clock.get();
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    assert_eq!(
        f.clock.get() - before,
        20,
        "the growth lifts the gap at the first read"
    );
    *f.on_pause.borrow_mut() = None;
    set(&f, 101 * MIB, 2);
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    assert_eq!(t.ended.borrow().len(), 2);

    // The hard limit met with no growth past the margin: the same.
    *f.events.borrow_mut() = "low 0\nhigh 3\nmax 1\noom 0\noom_kill 0\n".into();
    assert_eq!(w.look(&f, &t), Look::Ended(Cause::Wall));
    assert_eq!(t.ended.borrow().len(), 3);

    // Growth within the margin is memory on its way back: nothing more ends.
    *f.events.borrow_mut() = "low 0\nhigh 4\nmax 1\noom 0\noom_kill 0\n".into();
    *f.stat.borrow_mut() = format!("anon {}\nfile 0\nshmem 0\nkernel 0\n", 102 * MIB);
    assert_eq!(w.look(&f, &t), Look::Nothing);
    assert_eq!(t.ended.borrow().len(), 3);
}
