use std::collections::{BTreeMap, BTreeSet};
use std::sync::Barrier;

use agentrun_identity::{TenantId, Uuid};
use agentrun_scheduling::WarmKeyText;
use proptest::prelude::*;

use super::*;
use crate::testkit;

const QUIET_MS: u64 = 7_500;
const SILENT_MS: u64 = 15_000;

/// A board, its faults, and the pulses of the channels open to it.
#[derive(Default)]
struct Cell {
    board: TakeBoard,
    faults: FaultBoard,
    pulses: BTreeMap<NodeKey, Pulse>,
}

fn key_of(tenant: usize, text: &str) -> StockKey {
    (testkit::tenant(tenant), WarmKeyText::parse(text).unwrap())
}

fn k1() -> StockKey {
    key_of(0, "k1")
}

fn operation(n: u64) -> OperationId {
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&n.wrapping_mul(0x9e37_79b9_7f4a_7c15).to_be_bytes());
    bytes[8..].copy_from_slice(&n.to_be_bytes());
    OperationId::from_uuid(Uuid::from_bytes(bytes))
}

fn stock(ready: u64, creating: u64) -> WarmStock {
    WarmStock {
        ready,
        creating,
        oldest_ready_age_secs: None,
    }
}

fn view(pulse: &Pulse, held: &[(StockKey, WarmStock)]) -> StockView {
    StockView {
        pulse: pulse.clone(),
        quiet_after_ms: QUIET_MS,
        silent_after_ms: SILENT_MS,
        stock: held.iter().cloned().collect(),
        draining: false,
        pressure: PressureLevel::Normal,
        traffic_degraded: false,
    }
}

impl Cell {
    fn open(&mut self, node: &NodeKey) -> Pulse {
        let pulse = Pulse::new(UnixMs(0));
        self.board.open(node.clone(), pulse.clone());
        self.pulses.insert(node.clone(), pulse.clone());
        pulse
    }

    /// `node` reports `ready` of k1, ranked by `with`.
    fn holds(&mut self, node: &NodeKey, ready: u64, with: impl FnOnce(&mut StockView)) {
        let pulse = match self.pulses.get(node) {
            Some(pulse) => pulse.clone(),
            None => self.open(node),
        };
        let mut view = view(&pulse, &[(k1(), stock(ready, 0))]);
        with(&mut view);
        self.board.publish(node, view);
    }

    fn reserve(&self, op: u64, asked: &[NodeKey], now: u64) -> Option<Reservation> {
        self.board
            .reserve(&self.faults, &k1(), &operation(op), asked, UnixMs(now))
    }

    fn node_of(&self, op: u64, now: u64) -> Option<NodeKey> {
        self.reserve(op, &[], now).map(|held| held.node().clone())
    }

    fn answered(&self, held: Reservation, answer: TakeAnswer, now: u64) {
        self.board.answered(&self.faults, held, answer, UnixMs(now));
    }
}

fn node(n: usize) -> NodeKey {
    testkit::key(&format!("node-{n:03}"), 1)
}

fn elevated(view: &mut StockView) {
    view.pressure = PressureLevel::Elevated;
}

#[test]
fn a_reserved_sandbox_is_not_offered_to_the_next_taker() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 1, |_| {});
    cell.holds(&node(1), 3, elevated);
    let asked: Vec<_> = (0..5).map(|op| cell.node_of(op, 1)).collect();
    let (a, b) = (Some(node(0)), Some(node(1)));
    assert_eq!(asked, [a, b.clone(), b.clone(), b, None]);
}

#[test]
fn takers_of_one_instant_each_get_a_sandbox_of_their_own() {
    let mut cell = Cell::default();
    for n in 0..64 {
        cell.holds(&node(n), 1, |_| {});
    }
    let start = Barrier::new(64);
    let nodes: Vec<Option<NodeKey>> = std::thread::scope(|scope| {
        let takers: Vec<_> = (0..64)
            .map(|op| {
                let (cell, start) = (&cell, &start);
                scope.spawn(move || {
                    start.wait();
                    cell.node_of(op, 1)
                })
            })
            .collect();
        takers.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let asked: BTreeSet<_> = nodes.into_iter().flatten().collect();
    assert_eq!(asked.len(), 64, "no node is asked twice");
    assert_eq!(cell.node_of(64, 1), None);
}

#[test]
fn racing_takers_never_reserve_more_than_the_node_reported() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 5, |_| {});
    let start = Barrier::new(16);
    let reserved: usize = std::thread::scope(|scope| {
        let takers: Vec<_> = (0..16u64)
            .map(|taker| {
                let (cell, start) = (&cell, &start);
                scope.spawn(move || {
                    start.wait();
                    (0..8)
                        .filter(|n| cell.reserve(taker * 8 + n, &[], 1).is_some())
                        .count()
                })
            })
            .collect();
        takers.into_iter().map(|t| t.join().unwrap()).sum()
    });
    assert_eq!(reserved, 5);
    assert_eq!(cell.board.taken(&k1()).get(&node(0)), Some(&5));
}

#[test]
fn a_take_goes_to_the_least_pressed_node_that_holds_stock() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 0, |_| {});
    cell.holds(&node(1), 2, |view| view.pressure = PressureLevel::Critical);
    cell.holds(&node(2), 1, |_| {});
    cell.holds(&node(3), 5, |view| view.traffic_degraded = true);
    assert_eq!(cell.node_of(1, 1), Some(node(2)));
    // Then the pressed one before the one whose traffic is served badly.
    assert_eq!(cell.node_of(1, 1), Some(node(1)));
    assert_eq!(cell.node_of(2, 1), Some(node(1)));
    assert_eq!(cell.node_of(3, 1), Some(node(3)));
}

#[test]
fn a_node_with_recent_faults_is_asked_after_one_without() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 9, |_| {});
    cell.holds(&node(1), 9, elevated);
    cell.faults
        .weigh(&node(0), Answer::TakeFault, &[], 0, UnixMs(1));
    for op in 0..8 {
        assert_eq!(cell.node_of(op, 2), Some(node(1)));
    }
}

#[test]
fn equal_nodes_share_takes_by_the_takes_own_operation() {
    let mut cell = Cell::default();
    for n in 0..3 {
        cell.holds(&node(n), 100, |_| {});
    }
    let first: BTreeSet<_> = (0..64).filter_map(|op| cell.node_of(op, 1)).collect();
    assert_eq!(first.len(), 3);
    let same: BTreeSet<_> = (0..8).filter_map(|_| cell.node_of(7, 1)).collect();
    assert_eq!(same.len(), 1);
}

#[test]
fn a_take_ignores_stock_that_is_not_its_own_or_cannot_be_used() {
    let mut cell = Cell::default();
    let pulse = cell.open(&node(0));
    let other = [
        (key_of(1, "k1"), stock(5, 0)),
        (key_of(0, "k2"), stock(5, 0)),
        (k1(), stock(0, 5)),
    ];
    cell.board.publish(&node(0), view(&pulse, &other));
    assert_eq!(cell.node_of(1, 1), None, "another's, another key, unbuilt");

    cell.holds(&node(1), 5, |view| view.draining = true);
    assert_eq!(cell.node_of(1, 1), None, "it drains");

    // A beat alone keeps the stock of a node usable, and an overdue one ends that: the stock is
    // still counted while the node may only be late.
    cell.holds(&node(2), 5, |_| {});
    assert_eq!(cell.node_of(1, QUIET_MS - 1), Some(node(2)));
    assert_eq!(cell.node_of(1, QUIET_MS), None);
    assert!(cell.board.nodes(&k1(), UnixMs(QUIET_MS)).contains(&node(2)));
    cell.pulses[&node(2)].beat(UnixMs(QUIET_MS));
    assert_eq!(cell.node_of(1, QUIET_MS), Some(node(2)));

    // Nor is a node asked that answered this take already.
    assert!(cell.reserve(1, &[node(2)], QUIET_MS).is_none());
}

#[test]
fn stock_is_of_the_channel_that_said_so() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 3, |_| {});
    let before = cell.pulses[&node(0)].clone();
    // The channel opened again and said nothing yet: a late report of the earlier one is no
    // stock, nor is one of a node without a channel.
    cell.open(&node(0));
    assert_eq!(cell.node_of(1, 1), None);
    cell.board
        .publish(&node(0), view(&before, &[(k1(), stock(3, 0))]));
    assert_eq!(cell.node_of(1, 1), None);
    cell.holds(&node(0), 3, |_| {});
    assert_eq!(cell.node_of(1, 1), Some(node(0)));
    cell.board.withdraw(&node(0));
    assert_eq!(cell.node_of(1, 1), None);
    cell.holds(&node(0), 3, |_| {});
    assert_eq!(cell.node_of(1, 1), None);
}

#[test]
fn what_a_taker_learns_of_a_node_is_kept_until_the_node_says_otherwise() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 3, |_| {});
    let held = cell.reserve(1, &[], 1).unwrap();
    assert_eq!((held.node(), held.key()), (&node(0), &k1()));
    cell.answered(held, TakeAnswer::NoneLeft, 1);
    assert_eq!(cell.node_of(2, 1), None);
    // The report says again what it said before: that is its word, not the count made here.
    cell.holds(&node(0), 3, |_| {});
    assert_eq!(cell.board.taken(&k1()).len(), 0);

    // A take that never left gives its sandbox back; one that was refused does not.
    let held = cell.reserve(3, &[], 1).unwrap();
    cell.answered(held, TakeAnswer::NotSent, 1);
    let held: Vec<_> = (4..7).filter_map(|op| cell.reserve(op, &[], 1)).collect();
    assert_eq!(held.len(), 3);
    for (held, answer) in
        held.into_iter()
            .zip([TakeAnswer::Taken, TakeAnswer::Refused, TakeAnswer::Busy])
    {
        cell.answered(held, answer, 1);
    }
    assert_eq!(cell.node_of(7, 1), None);
}

#[test]
fn older_news_does_not_touch_a_newer_report() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 3, |_| {});
    let none = cell.reserve(1, &[], 1).unwrap();
    let unsent = cell.reserve(2, &[], 1).unwrap();
    cell.holds(&node(0), 2, |_| {});
    cell.answered(none, TakeAnswer::NoneLeft, 1);
    cell.answered(unsent, TakeAnswer::NotSent, 1);
    let held: Vec<_> = (3..9).filter_map(|op| cell.reserve(op, &[], 1)).collect();
    assert_eq!(held.len(), 2);
}

#[test]
fn a_node_that_did_not_answer_is_passed_over_for_two_seconds_whatever_it_reports() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 3, |_| {});
    let held = cell.reserve(1, &[], 1).unwrap();
    cell.answered(held, TakeAnswer::Unanswered, 1);
    assert_eq!(cell.node_of(2, 1), None);
    cell.holds(&node(0), 4, |_| {});
    assert_eq!(cell.node_of(2, 2_000), None);
    assert_eq!(cell.node_of(2, 2_001), Some(node(0)));
    // It weighs against the node wherever nodes are ranked.
    let (_, band) = cell.faults.look(&node(0), &[], 0, UnixMs(2));
    assert_ne!(band, agentrun_scheduling::FaultBand::CLEAR);
}

#[test]
fn an_unchanged_report_only_keeps_the_node_fresh() {
    let mut cell = Cell::default();
    cell.holds(&node(0), 2, |_| {});
    let row = |cell: &Cell| {
        let inner = cell.board.read();
        Arc::as_ptr(inner.channels[&node(0)].row.as_ref().unwrap())
    };
    let first = row(&cell);
    // Said again, in another map and of another age: nothing moved.
    cell.holds(&node(0), 2, |view| {
        let older = WarmStock {
            oldest_ready_age_secs: Some(9),
            ..stock(2, 0)
        };
        view.stock = [(k1(), older)].into_iter().collect();
    });
    assert_eq!(row(&cell), first);
    assert!(cell.reserve(1, &[], 1).is_some());
    assert_eq!(cell.board.taken(&k1())[&node(0)], 1);
    cell.holds(&node(0), 2, |_| {});
    assert_eq!(cell.board.taken(&k1()).len(), 0, "its word is two again");
    cell.holds(&node(0), 1, |_| {});
    let held: Vec<_> = (0..4).filter_map(|op| cell.reserve(op, &[], 1)).collect();
    assert_eq!(held.len(), 1);
}

#[test]
fn a_take_among_many_holders_finds_the_only_node_it_may_use() {
    let mut cell = Cell::default();
    for n in 0..401 {
        let usable = n == 217;
        cell.holds(&node(n), 3, |view| view.draining = !usable);
    }
    let asked: Vec<_> = (0..5).map(|op| cell.node_of(op, 1)).collect();
    let only = Some(node(217));
    assert_eq!(asked, [only.clone(), only.clone(), only, None, None]);
}

#[test]
fn many_holders_hand_out_each_sandbox_once() {
    let mut cell = Cell::default();
    for n in 0..300 {
        cell.holds(&node(n), 1, |_| {});
    }
    let asked: BTreeSet<_> = (0..300).filter_map(|op| cell.node_of(op, 1)).collect();
    assert_eq!(asked.len(), 300);
    assert_eq!(cell.node_of(300, 1), None);
}

#[test]
fn stock_is_counted_as_reported_on_the_nodes_that_serve_it() {
    let mut cell = Cell::default();
    let pulse = cell.open(&node(0));
    cell.board.publish(
        &node(0),
        view(
            &pulse,
            &[(k1(), stock(2, 1)), (key_of(1, "k1"), stock(9, 9))],
        ),
    );
    cell.holds(&node(1), 4, |view| view.draining = true);
    let pulse = cell.open(&node(2));
    cell.board
        .publish(&node(2), view(&pulse, &[(k1(), stock(0, 3))]));
    assert!(cell.reserve(1, &[], 1).is_some());
    let count = |now| cell.board.count(&k1(), UnixMs(now));
    let (ready, creating) = (2, 4);
    assert_eq!(count(1), StockCount { ready, creating });
    // Stock of a node that drains serves nobody, and is found all the same: somebody has to end it.
    assert_eq!(
        cell.board.nodes(&k1(), UnixMs(1)),
        [node(0), node(1), node(2)]
    );
    assert_eq!(cell.board.nodes(&k1(), UnixMs(SILENT_MS)), []);
    assert_eq!(count(SILENT_MS), StockCount::default());
    assert_eq!(
        cell.board.count(&key_of(0, "k9"), UnixMs(1)),
        count(SILENT_MS)
    );
}

#[derive(Clone, Debug)]
enum Step {
    Open(usize),
    Withdraw(usize),
    Publish(usize, Vec<(usize, u64)>, bool),
    Reserve(usize, u64),
    Answer(usize, TakeAnswer),
}

const KEYS: [&str; 4] = ["a", "b", "c", "d"];

fn step() -> impl Strategy<Value = Step> {
    let answer = prop_oneof![
        Just(TakeAnswer::Taken),
        Just(TakeAnswer::NoneLeft),
        Just(TakeAnswer::NotSent),
        Just(TakeAnswer::Refused),
    ];
    prop_oneof![
        1 => (0..6usize).prop_map(Step::Open),
        1 => (0..6usize).prop_map(Step::Withdraw),
        6 => (0..6usize, prop::collection::vec((0..4usize, 0..4u64), 0..4), any::<bool>())
            .prop_map(|(node, held, draining)| Step::Publish(node, held, draining)),
        4 => (0..4usize, any::<u64>()).prop_map(|(key, op)| Step::Reserve(key, op)),
        2 => (any::<usize>(), answer).prop_map(|(at, answer)| Step::Answer(at, answer)),
    ]
}

proptest! {
    /// Whatever comes, each slot knows its place, the lists are those of the rows, no list is
    /// empty, and no count passes what its node reported.
    #[test]
    fn the_index_is_the_one_of_the_rows(steps in prop::collection::vec(step(), 1..80)) {
        let mut cell = Cell::default();
        let mut out: Vec<Reservation> = Vec::new();
        for step in steps {
            match step {
                Step::Open(n) => {
                    cell.open(&node(n));
                }
                Step::Withdraw(n) => cell.board.withdraw(&node(n)),
                Step::Publish(n, held, draining) => {
                    let Some(pulse) = cell.pulses.get(&node(n)) else { continue };
                    let held: BTreeMap<usize, u64> = held.into_iter().collect();
                    let held: Vec<_> = held
                        .into_iter()
                        .map(|(key, ready)| (key_of(0, KEYS[key]), stock(ready, 0)))
                        .collect();
                    let view = StockView { draining, ..view(pulse, &held) };
                    cell.board.publish(&node(n), view);
                }
                Step::Reserve(key, op) => {
                    let key = key_of(0, KEYS[key]);
                    let held =
                        cell.board
                            .reserve(&cell.faults, &key, &operation(op), &[], UnixMs(1));
                    out.extend(held);
                }
                Step::Answer(at, answer) => {
                    if !out.is_empty() {
                        let held = out.swap_remove(at % out.len());
                        cell.answered(held, answer, 1);
                    }
                }
            }
            let inner = cell.board.read();
            let mut listed: BTreeSet<(TenantId, String, NodeKey)> = BTreeSet::new();
            for (key, list) in &inner.holders {
                prop_assert!(!list.is_empty());
                for (at, holder) in list.iter().enumerate() {
                    let slot = holder.slot();
                    prop_assert_eq!(&slot.key, key);
                    prop_assert_eq!(slot.at.load(Ordering::Relaxed), at);
                    prop_assert!(slot.left.load(Ordering::Relaxed) <= slot.reported.ready);
                    let node = holder.row.node.clone();
                    prop_assert!(listed.insert((key.0, key.1.as_str().to_owned(), node)));
                }
            }
            let rows: BTreeSet<(TenantId, String, NodeKey)> = inner
                .channels
                .values()
                .filter_map(|channel| channel.row.as_ref())
                .flat_map(|row| {
                    row.slots.iter().map(|slot| {
                        (slot.key.0, slot.key.1.as_str().to_owned(), row.node.clone())
                    })
                })
                .collect();
            prop_assert_eq!(listed, rows);
        }
    }
}
