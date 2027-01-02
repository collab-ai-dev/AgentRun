#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use agentrun_vmm_ir::JailNetwork;

use super::*;
use crate::exit::{ExitSignal, ExitStatus};
use crate::pool::PoolConfig;

const ISOLATED: JailShape = JailShape::new(JailNetwork::Isolated, false);
const RESIZABLE: JailShape = JailShape::new(JailNetwork::Isolated, true);
/// What a wait of these tests has at most.
const BOUND: Duration = Duration::from_secs(10);

#[derive(Debug)]
struct Unit {
    number: u64,
    signal: Arc<ExitSignal>,
}

impl StockUnit for Unit {
    fn exit(&self) -> ExitWatch {
        self.signal.watch()
    }
}

/// A backend whose units are numbers, built in the shapes' order.
#[derive(Debug, Default)]
struct Keeper {
    made: AtomicU64,
    signals: Mutex<Vec<(u64, Arc<ExitSignal>)>>,
    ended: Mutex<Vec<u64>>,
    /// The builds of this shape panic.
    panics: AtomicBool,
    panicked: AtomicUsize,
    /// A build waits while this is set.
    slow: AtomicBool,
    building: AtomicUsize,
}

impl StockKeeper<Unit> for Keeper {
    fn build(&self, shape: JailShape) -> BuildOutcome<Unit> {
        self.building.fetch_add(1, Ordering::SeqCst);
        while self.slow.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        if shape == ISOLATED && self.panics.load(Ordering::SeqCst) {
            self.panicked.fetch_add(1, Ordering::SeqCst);
            panic!("a test's build");
        }
        let number = self.made.fetch_add(1, Ordering::SeqCst) + 1;
        let signal = Arc::new(ExitSignal::new().0);
        self.signals.lock().push((number, Arc::clone(&signal)));
        BuildOutcome::Built {
            slot: Unit { number, signal },
            took: Duration::from_millis(1),
        }
    }

    fn end(&self, units: Vec<Unit>) {
        for unit in units {
            unit.signal.fire(ExitStatus::KILLED);
            self.ended.lock().push(unit.number);
        }
    }
}

impl Keeper {
    /// The process of the unit `number` dies.
    fn dies(&self, number: u64) {
        let signals = self.signals.lock();
        let of = signals.iter().find(|(n, _)| *n == number);
        let signal = Arc::clone(&of.unwrap().1);
        drop(signals);
        signal.fire(ExitStatus::Signaled(9));
    }
}

fn stock(floor: usize, shapes: &[JailShape]) -> Arc<Stock<Unit>> {
    let config = PoolConfig {
        low_watermark: floor,
        high_watermark: floor * 4,
        resizable_percent: 100,
        refill_concurrency: 4,
        ..PoolConfig::default()
    };
    Stock::new(ProcessPool::new(config, shapes, Instant::now()).unwrap())
}

fn until(what: impl Fn() -> bool) -> Duration {
    let started = Instant::now();
    while !what() {
        assert!(started.elapsed() < BOUND, "it never came");
        std::thread::sleep(Duration::from_micros(200));
    }
    started.elapsed()
}

#[test]
fn the_workers_fill_the_stock_and_a_miss_wakes_them_at_once() {
    let stock = stock(3, &[ISOLATED]);
    let keeper = Arc::new(Keeper::default());
    stock
        .start("test-stock", 4, &Arc::downgrade(&keeper))
        .unwrap();
    until(|| stock.ready(ISOLATED) == 3);
    // Asleep: nothing is left to do.
    std::thread::sleep(Duration::from_millis(50));
    let mut slowest = Duration::ZERO;
    for _ in 0..5 {
        let before = keeper.made.load(Ordering::SeqCst);
        assert!(matches!(stock.take(ISOLATED), Take::Slot(_)));
        slowest = slowest.max(until(|| keeper.made.load(Ordering::SeqCst) > before));
        until(|| stock.ready(ISOLATED) == 3);
        std::thread::sleep(Duration::from_millis(5));
    }
    // Far under the bound of a sleep, however busy the host is.
    assert!(slowest < LOOK_AGAIN / 4, "{slowest:?}");
    let left = stock.stop();
    assert_eq!(left.len(), 3);
}

#[test]
fn a_build_that_panics_is_a_failed_one_and_the_other_shapes_go_on() {
    let stock = stock(2, &[ISOLATED, RESIZABLE]);
    let keeper = Arc::new(Keeper::default());
    keeper.panics.store(true, Ordering::SeqCst);
    stock
        .start("test-stock", 2, &Arc::downgrade(&keeper))
        .unwrap();
    until(|| stock.ready(RESIZABLE) == 2);
    // Every worker panicked at least once if the panics had ended them: none could be left.
    until(|| keeper.panicked.load(Ordering::SeqCst) > 3);
    assert_eq!(stock.ready(ISOLATED), 0);
    keeper.panics.store(false, Ordering::SeqCst);
    until(|| stock.ready(ISOLATED) == 2);
    let _ = stock.stop();
}

#[test]
fn a_stocked_unit_that_dies_is_ended_and_built_again() {
    let stock = stock(4, &[ISOLATED]);
    let keeper = Arc::new(Keeper::default());
    stock
        .start("test-stock", 2, &Arc::downgrade(&keeper))
        .unwrap();
    until(|| stock.ready(ISOLATED) == 4);
    let watched = keeper.signals.lock()[0].0;
    keeper.dies(watched);
    until(|| *keeper.ended.lock() == [watched] && stock.ready(ISOLATED) == 4);
    for _ in 0..4 {
        let Take::Slot(unit) = stock.take(ISOLATED) else {
            panic!("a live unit was there");
        };
        assert_ne!(unit.number, watched);
        assert_eq!(unit.exit().status(), None);
    }
    let _ = stock.stop();
}

#[test]
fn a_take_goes_on_to_the_next_live_unit_and_a_taken_one_is_no_more_the_stock_s() {
    let stock = stock(3, &[ISOLATED]);
    let keeper = Keeper::default();
    assert_eq!(stock.pass(&keeper), 3);
    let Take::Slot(first) = stock.take(ISOLATED) else {
        panic!("the stock was full");
    };
    // The VMM of a start ends: the stock has nothing to do with it.
    first.signal.fire(ExitStatus::KILLED);
    assert_eq!(stock.ready(ISOLATED), 2);
    keeper.dies(2);
    let Take::Slot(next) = stock.take(ISOLATED) else {
        panic!("a live unit was there");
    };
    assert_eq!(next.number, 3);
    stock.keep_house(&keeper);
    assert_eq!(*keeper.ended.lock(), [2]);
}

#[test]
fn a_stop_waits_for_no_sleep_and_a_late_build_is_ended() {
    let stock = stock(1, &[ISOLATED]);
    let keeper = Arc::new(Keeper::default());
    keeper.slow.store(true, Ordering::SeqCst);
    stock
        .start("test-stock", 3, &Arc::downgrade(&keeper))
        .unwrap();
    until(|| keeper.building.load(Ordering::SeqCst) == 1);
    let stops = Arc::clone(&stock);
    let stopping = std::thread::spawn(move || stops.stop());
    until(|| stock.state.lock().stopping);
    keeper.slow.store(false, Ordering::SeqCst);
    let started = Instant::now();
    assert!(stopping.join().unwrap().is_empty());
    assert!(started.elapsed() < LOOK_AGAIN / 4);
    assert_eq!(*keeper.ended.lock(), [1], "the build that ended late");
    assert_eq!(stock.ready(ISOLATED), 0);
}

#[test]
fn an_idle_stock_wakes_no_thread() {
    let stock = stock(2, &[ISOLATED, RESIZABLE]);
    let keeper = Arc::new(Keeper::default());
    stock
        .start("test-stock", 4, &Arc::downgrade(&keeper))
        .unwrap();
    until(|| stock.ready(ISOLATED) + stock.ready(RESIZABLE) == 4);
    // Every worker sleeps, and no instant is waited for: only the long look is left.
    until(|| {
        let state = stock.state.lock();
        state.awaited.is_none() && state.pool.next_change(Instant::now()).is_none()
    });
    let _ = stock.stop();
}

#[test]
fn the_depth_is_of_all_shapes_together_and_counts_nothing_past_a_target() {
    let stock = stock(2, &[ISOLATED, RESIZABLE]);
    let depth = |ready, wanted| Some(StockDepth { ready, wanted });
    assert_eq!(stock.depth(), depth(0, 4));
    let keeper = Arc::new(Keeper::default());
    stock
        .start("test-stock", 2, &Arc::downgrade(&keeper))
        .unwrap();
    until(|| stock.depth() == depth(4, 4));
    // One shape that stands empty is not made up for by the other.
    keeper.slow.store(true, Ordering::SeqCst);
    for _ in 0..2 {
        assert!(matches!(stock.take(ISOLATED), Take::Slot(_)));
    }
    assert_eq!(stock.depth(), depth(2, 4));
    keeper.slow.store(false, Ordering::SeqCst);
    stock.stop();
    // A stock that keeps none ready is none.
    let none = Stock::new(
        ProcessPool::new(
            PoolConfig {
                low_watermark: 0,
                high_watermark: 0,
                ..PoolConfig::default()
            },
            &[ISOLATED],
            Instant::now(),
        )
        .unwrap(),
    );
    let none: Arc<Stock<Unit>> = none;
    assert_eq!(none.depth(), None);
}
