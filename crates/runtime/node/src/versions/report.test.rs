use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use agentrun_identity::{NodeTag, TenantId};

use super::*;
use crate::versions::record::UploadRefused;
use crate::versions::testing::{ListsCell as Cell, NextCall as Fate};

fn sandbox(n: u128) -> SandboxId {
    let tenant = TenantId::from_value(1).unwrap();
    SandboxId::new(tenant, n, NodeTag::from_value(7).unwrap())
}

fn uuid(n: u8) -> Uuid {
    let mut bytes = [0; 16];
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    bytes[15] = n;
    Uuid::from_bytes(bytes)
}

fn record(of: SandboxId, n: u8) -> VersionRecord {
    VersionRecord {
        id: DiskVersionId::new(of, uuid(n)),
        sequence: u64::from(n),
        cuts: BTreeMap::new(),
        source: agentrun_chains::versions::VersionSource::Call,
        taken_at_ms: 1_000 + u64::from(n),
        labels: BTreeMap::new(),
        keep: false,
        durability: Durability::LOCAL,
        expires_at_ms: None,
        upload_refused: None,
        amendments: 0,
    }
}

fn listed(record: VersionRecord) -> Listed {
    let sum = sum_of(format!("{record:?}").as_bytes());
    Listed { record, sum }
}

/// The lists of a node, which a test changes as calls would.
#[derive(Default)]
struct Node {
    reports: Reports,
    lists: Mutex<BTreeMap<SandboxId, BTreeMap<u8, VersionRecord>>>,
    broken: Mutex<BTreeSet<SandboxId>>,
}

impl Node {
    fn new() -> Self {
        let node = Node::default();
        node.reports.open();
        node
    }

    fn take(&self, of: SandboxId, n: u8) {
        let mut lists = self.lists.lock();
        lists.entry(of).or_default().insert(n, record(of, n));
        self.reports.changed(of);
    }

    fn keep(&self, of: SandboxId, n: u8) {
        self.lists
            .lock()
            .get_mut(&of)
            .unwrap()
            .get_mut(&n)
            .unwrap()
            .keep = true;
        self.reports.changed(of);
    }

    fn drop(&self, of: SandboxId, n: u8) -> VersionRecord {
        let gone = self.lists.lock().get_mut(&of).unwrap().remove(&n).unwrap();
        self.reports.changed(of);
        gone
    }

    fn end(&self, of: SandboxId, n: u8, now_ms: u64) {
        let gone = self.drop(of, n);
        self.reports.ended(&gone, now_ms);
    }

    fn gone(&self, of: SandboxId) {
        self.lists.lock().remove(&of);
        self.reports.changed(of);
    }
}

impl Lists for Node {
    fn sandboxes(&self) -> Vec<SandboxId> {
        self.lists.lock().keys().rev().copied().collect()
    }

    fn list(&self, of: SandboxId) -> Result<Option<ListNow>, BoxError> {
        if self.broken.lock().contains(&of) {
            return Err(BoxError::new(crate::error::EngineError::invalid("broken")));
        }
        let lists = self.lists.lock();
        Ok(lists.get(&of).map(|list| ListNow {
            size_bytes: 1 << 30,
            held_bytes: 4_096 * list.len() as u64,
            versions: list.values().cloned().map(listed).collect(),
        }))
    }
}

/// Whether the cell has exactly the lists of the node.
fn has_all_of(cell: &Cell, node: &Node) {
    let lists = node.lists.lock();
    let rows = cell.rows.lock();
    for (id, list) in lists.iter() {
        let row = rows.get(id).unwrap_or_else(|| panic!("{id} is not told"));
        assert!(row.open, "{id}");
        let told: Vec<&VersionRecord> = row.versions.values().collect();
        assert_eq!(told, list.values().collect::<Vec<_>>(), "{id}");
    }
    for (id, row) in rows.iter() {
        assert!(!row.open || lists.contains_key(id), "{id} is gone");
    }
}

/// A reporter with a clock that a test moves.
struct Bed {
    node: Node,
    cell: Cell,
    reporter: Reporter,
    now: Instant,
}

impl Bed {
    fn new() -> Self {
        Bed {
            node: Node::new(),
            cell: Cell::default(),
            reporter: Reporter::default(),
            now: Instant::now(),
        }
    }

    fn turn(&mut self) -> (ToldNow, Duration) {
        let (told, due) = self
            .reporter
            .turn(&self.node.reports, &self.cell, &self.node, self.now);
        (told, due.saturating_duration_since(self.now))
    }

    fn later(&mut self, by: Duration) -> (ToldNow, Duration) {
        // A change is stamped by the host's clock, which went on by parts of a second.
        self.now = self.now.max(Instant::now()) + by;
        self.turn()
    }

    /// Turns until nothing waits.
    fn settle(&mut self) {
        for _ in 0..50 {
            self.later(AFTER_NO_ANSWER + GATHER);
            if self.node.reports.waiting() == 0 {
                return;
            }
        }
        panic!("the reports never end");
    }
}

/// The digest is a format of its own between a process and the ones after it: these values were
/// computed apart from this code.
#[test]
fn the_digest_of_a_list_is_over_its_sizes_and_its_versions_in_order() {
    let empty = Told::default().digest();
    let zeros = "sha256:374708fff7719dd5979ec875d56cd2286f6d3cf7ec317a3b25632aab28ec37bb";
    assert_eq!(empty, zeros);
    let told = |versions: &[(u8, u8)]| Told {
        size_bytes: 1 << 30,
        held_bytes: 4_097,
        versions: versions
            .iter()
            .map(|(n, sum)| (uuid(*n), [*sum; 16]))
            .collect(),
    };
    let one = told(&[(1, 0xaa)]).digest();
    assert_eq!(one, ONE);
    let two = told(&[(1, 0xaa), (2, 0xbb)]).digest();
    assert_eq!(two, TWO);
    // However the list has them.
    let list = |order: [u8; 2]| ListNow {
        size_bytes: 1 << 30,
        held_bytes: 4_097,
        versions: order.map(|n| listed(record(sandbox(1), n))).to_vec(),
    };
    assert_eq!(
        Told::of(&list([1, 2])).digest(),
        Told::of(&list([2, 1])).digest()
    );
    assert_eq!(sum_of(b"{}")[..4], [0x44, 0x13, 0x6f, 0xa3]);
}

const ONE: &str = "sha256:4a99a2cb82277567c006a1bcdb486fcc88136cf43c95ebdaeab4c487975dabeb";
const TWO: &str = "sha256:f0b8e9ae06fb56913b971d23d45c33f9150ce05f7884cdbf046c3e2d77741a0b";

#[test]
fn the_roster_comes_first_and_changes_of_one_moment_are_one_report() {
    let mut bed = Bed::new();
    let of = sandbox(1);
    bed.node.take(of, 1);
    bed.cell.away.store(true, Ordering::SeqCst);
    // A node that the cell has not accepted yet tells nothing.
    assert_eq!(bed.turn(), (ToldNow::default(), UNTIL_REGISTERED));
    bed.cell.away.store(false, Ordering::SeqCst);
    let (told, due) = bed.turn();
    assert_eq!((told.whole, told.reports), (1, 0));
    // The cell asked for the sandbox after the turn began.
    assert!(due < GATHER + Duration::from_secs(2), "{due:?}");
    assert_eq!(bed.cell.calls(), ["roster 1"]);
    bed.node.take(of, 2);
    let (told, due) = bed.later(GATHER);
    assert_eq!((told.reports, due), (1, GATHER));
    assert_eq!(bed.cell.calls(), ["report 3"]);
    has_all_of(&bed.cell, &bed.node);
    // Nothing changed: the next thing is the roster of the next hour, and it finds no
    // difference.
    let (told, due) = bed.later(GATHER);
    assert_eq!(told, ToldNow::default());
    assert!(due > ROSTER_EVERY / 2);
    let (told, _) = bed.later(due);
    assert_eq!(told, ToldNow::default());
    assert_eq!(bed.cell.calls(), ["roster 1"]);
    // A change that is taken back before its report is none.
    bed.node.take(of, 3);
    bed.node.drop(of, 3);
    let (told, _) = bed.later(GATHER);
    assert_eq!(told, ToldNow::default());
}

#[test]
fn a_difference_says_what_ended_what_was_dropped_and_what_changed() {
    let mut bed = Bed::new();
    let of = sandbox(1);
    for n in 1..=4 {
        bed.node.take(of, n);
    }
    bed.settle();
    bed.node.keep(of, 1);
    bed.node.drop(of, 2);
    bed.node.end(of, 3, 77);
    // One that was taken and ended between two reports is in the list as ended; one that a
    // rule dropped before anybody was told of it is not mentioned.
    bed.node.take(of, 5);
    bed.node.end(of, 5, 88);
    bed.node.take(of, 6);
    bed.node.drop(of, 6);
    bed.cell.calls();
    bed.settle();
    assert_eq!(bed.cell.calls(), ["report 5"]);
    let row = bed.cell.row(of);
    let id = |n| DiskVersionId::new(of, uuid(n));
    assert_eq!(row.ended, BTreeMap::from([(id(3), 77), (id(5), 88)]));
    assert_eq!(row.dropped, 1);
    has_all_of(&bed.cell, &bed.node);

    // The end of a durable version is in its record: nobody tells of it here. An end time that
    // passed is the end, and not when the sweep came.
    let mut durable = record(of, 1);
    durable.durability = Durability::Durable {
        chain: crate::versions::DurableChain {
            document: "d".to_owned(),
            layers: Vec::new(),
        },
    };
    bed.node.drop(of, 1);
    bed.node.reports.ended(&durable, 99);
    let mut timed = bed.node.drop(of, 4);
    timed.expires_at_ms = Some(90);
    timed.upload_refused = Some(UploadRefused::Failed);
    bed.node.reports.ended(&timed, 99);
    bed.settle();
    let row = bed.cell.row(of);
    assert_eq!(row.ended.get(&id(1)), None);
    assert_eq!(row.ended[&id(4)], 90);

    // The end of the sandbox is one row.
    bed.node.gone(of);
    bed.cell.calls();
    bed.settle();
    assert_eq!(bed.cell.calls(), ["report 1"]);
    assert!(!bed.cell.row(of).open);
    assert!(bed.node.reports.state.lock().disks.is_empty());
}

#[test]
fn a_list_longer_than_a_report_goes_in_parts_without_a_wait() {
    let mut bed = Bed::new();
    let (long, short) = (sandbox(1), sandbox(2));
    for n in 1..=200 {
        bed.node.take(long, n);
    }
    bed.turn();
    bed.node.take(short, 1);
    bed.cell.calls();
    let (told, due) = bed.later(GATHER);
    // 79 of the first, and then the rest after the other's: nobody waits for a long list.
    assert_eq!(bed.cell.calls(), ["report 80", "report 80", "report 45"]);
    assert_eq!((told.reports, due), (3, GATHER));
    has_all_of(&bed.cell, &bed.node);

    // All of them end at once: the ends that find no row wait, and no more than 256 do.
    for n in 1..=200 {
        bed.node.end(long, n, 5);
    }
    bed.later(GATHER);
    assert_eq!(bed.cell.row(long).ended.len(), 200);
    has_all_of(&bed.cell, &bed.node);
    let many = sandbox(3);
    for round in 0..3 {
        for n in 1..=100 {
            let mut ended = record(many, n);
            ended.id = DiskVersionId::new(
                many,
                Uuid::from_bytes({
                    let mut bytes = *uuid(n).as_bytes();
                    bytes[15] = n;
                    bytes[14] = round;
                    bytes
                }),
            );
            bed.node.reports.ended(&ended, 5);
        }
    }
    bed.node.take(many, 1);
    bed.later(GATHER);
    assert_eq!(bed.cell.row(many).ended.len(), ENDED_WAITING);

    // Ten full reports, and then the wait: the cell has other work.
    for n in 10..30 {
        for version in 1..=79 {
            bed.node.take(sandbox(n), version);
        }
    }
    bed.cell.calls();
    let (told, due) = bed.later(GATHER);
    assert_eq!((told.reports, due), (IN_A_ROW as u64, GATHER));
    bed.settle();
    has_all_of(&bed.cell, &bed.node);
}

#[test]
fn whatever_becomes_of_a_report_the_cell_has_the_list_in_the_end() {
    let of = sandbox(1);
    for fate in [Fate::Lost, Fate::Unheard] {
        for changes_meanwhile in [false, true] {
            let mut bed = Bed::new();
            bed.node.take(of, 1);
            bed.settle();
            bed.node.take(of, 2);
            bed.node.end(of, 1, 5);
            bed.cell.fates.lock().push_back(fate);
            let (told, due) = bed.later(GATHER);
            assert_eq!((told.unanswered, due), (1, AFTER_NO_ANSWER));
            assert!(bed.node.reports.behind().is_some());
            if changes_meanwhile {
                bed.node.take(of, 3);
            }
            // Nothing is sent before the wait ends.
            bed.cell.calls();
            let (told, _) = bed.later(GATHER);
            assert_eq!((told, bed.cell.calls().len()), (ToldNow::default(), 0));
            bed.settle();
            assert_eq!(bed.node.reports.behind(), None, "the cell knows all");
            has_all_of(&bed.cell, &bed.node);
            let ended = DiskVersionId::new(of, uuid(1));
            assert_eq!(bed.cell.row(of).ended.get(&ended), Some(&5), "{fate:?}");
        }
    }
}

#[test]
fn a_node_that_starts_again_sends_only_what_differs() {
    let mut bed = Bed::new();
    for n in 1..=5 {
        bed.node.take(sandbox(n), 1);
    }
    bed.settle();
    // The process ends with changes that nobody was told of.
    bed.node.take(sandbox(1), 2);
    bed.node.drop(sandbox(2), 1);
    bed.node.gone(sandbox(3));
    bed.node.reports = Reports::default();
    bed.node.reports.open();
    bed.reporter = Reporter::default();
    // One of the others cannot be read now: the cell keeps what it has of it, until it asks.
    bed.node.broken.lock().insert(sandbox(4));
    bed.cell.calls();
    bed.cell.fates.lock().push_back(Fate::Lost);
    let (told, due) = bed.turn();
    assert_eq!((told.unanswered, due), (1, AFTER_NO_ANSWER));
    let (told, _) = bed.later(due);
    assert_eq!(told.whole, 3);
    bed.settle();
    // Sandbox 5 is as it was told, and is not told again.
    assert_eq!(bed.cell.calls(), ["roster 4", "roster 4", "report 4"]);
    assert!(bed.cell.row(sandbox(4)).open);
    assert!(!bed.cell.row(sandbox(3)).open);
    // The next roster asks for it again.
    bed.node.broken.lock().clear();
    bed.later(ROSTER_EVERY);
    bed.settle();
    has_all_of(&bed.cell, &bed.node);
}

#[test]
fn a_roster_goes_in_pages_and_a_node_with_nothing_sends_an_empty_one() {
    let mut bed = Bed::new();
    bed.turn();
    assert_eq!(bed.cell.calls(), ["roster 0"]);
    let mut bed = Bed::new();
    for n in 1..=(ROSTER_PAGE as u128 + 1) {
        bed.node.lists.lock().insert(sandbox(n), BTreeMap::new());
    }
    let (told, _) = bed.turn();
    assert_eq!(told.whole, ROSTER_PAGE as u64 + 1);
    assert_eq!(bed.cell.calls(), ["roster 1000", "roster 1"]);
    // One row each: they are told in a few turns, and then the roster finds them all.
    bed.settle();
    bed.cell.calls();
    let (told, _) = bed.later(ROSTER_EVERY);
    assert_eq!(told, ToldNow::default());
    assert_eq!(bed.cell.calls(), ["roster 1000", "roster 1"]);
}

#[test]
fn a_change_wakes_the_thread_and_a_node_without_a_cell_notes_nothing() {
    let reports = Reports::default();
    reports.changed(sandbox(1));
    reports.ended(&record(sandbox(1), 1), 5);
    assert_eq!(reports.waiting(), 0);
    assert!(reports.state.lock().disks.is_empty());
    assert!(!reports.wait(Instant::now() + Duration::from_secs(60)));

    let reports = Arc::new(Reports::default());
    reports.open();
    let long = Instant::now() + Duration::from_secs(60);
    let sleeper = Arc::clone(&reports);
    let thread = std::thread::spawn(move || (sleeper.wait(long), sleeper.wait(long)));
    std::thread::sleep(Duration::from_millis(20));
    reports.changed(sandbox(1));
    // The second wait is one that has something to wait for: only its end or a close ends it.
    std::thread::sleep(Duration::from_millis(20));
    reports.close();
    assert_eq!(thread.join().unwrap(), (true, false));
    assert!(Instant::now() < long);
}

/// Random changes, fates and restarts: in the end the cell has what the node has.
#[test]
fn any_history_ends_at_the_same_lists() {
    for seed in 0..60_u64 {
        let mut bed = Bed::new();
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let mut draw = |below: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) % below
        };
        let mut next = BTreeMap::new();
        for _ in 0..120 {
            let of = sandbox(1 + u128::from(draw(3)));
            let there: Vec<u8> = (bed.node.lists.lock().get(&of))
                .map(|list| list.keys().copied().collect())
                .unwrap_or_default();
            let one = there.get(usize::try_from(draw(1 + there.len() as u64)).unwrap());
            match (draw(10), one) {
                (0..=3, _) => {
                    let n = next.entry(of).or_insert(0_u8);
                    *n += 1;
                    bed.node.take(of, *n);
                }
                (4, Some(n)) => bed.node.keep(of, *n),
                (5, Some(n)) => bed.node.end(of, *n, 5),
                (6, Some(n)) => drop(bed.node.drop(of, *n)),
                (7, _) if draw(8) == 0 => bed.node.gone(of),
                (8, _) => {
                    let fate = [Fate::Lost, Fate::Unheard][usize::try_from(draw(2)).unwrap()];
                    bed.cell.fates.lock().push_back(fate);
                }
                (9, _) if draw(4) == 0 => {
                    bed.node.reports = Reports::default();
                    bed.node.reports.open();
                    bed.reporter = Reporter::default();
                }
                _ => drop(bed.later(Duration::from_secs(1 + draw(40)))),
            }
        }
        bed.cell.fates.lock().clear();
        bed.later(AFTER_NO_ANSWER);
        bed.settle();
        bed.later(ROSTER_EVERY);
        bed.settle();
        has_all_of(&bed.cell, &bed.node);
    }
}
