use std::sync::Arc;
use std::time::Duration;

use agentrun_ublk::DeviceMark;

use super::super::hand::StartedState;
use super::super::stock::PlaneStock;
use crate::testkit::stock::{FLAGS, MEMORY, Node, gone_mark, until};

/// A started device of a gone process and its record.
fn left(node: &Node, stock: &PlaneStock, mark: DeviceMark, state: StartedState) -> u32 {
    let dev_id = node.kernel.add_as(MEMORY, mark.value(), FLAGS);
    node.kernel.start_as(dev_id, 900);
    node.kernel.server_died(900);
    let sequence = node.kernel.sequence(dev_id);
    note(stock, dev_id, mark, sequence, state);
    dev_id
}

fn note(
    stock: &PlaneStock,
    dev_id: u32,
    mark: DeviceMark,
    sequence: Option<u64>,
    state: StartedState,
) {
    let hand = stock.parts().hands.enter(dev_id).unwrap();
    hand.note(mark, sequence, state).unwrap();
    hand.let_go();
}

fn unswept(node: &Node) -> Arc<PlaneStock> {
    node.open_unswept(node.settings(0))
}

#[test]
fn a_started_device_goes_whatever_was_being_done_with_it() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let stock = unswept(&node);
    let states = [
        StartedState::Starting,
        StartedState::Waiting,
        StartedState::Recovering,
        StartedState::Stopping,
    ];
    let devices = states.map(|state| left(&node, &stock, gone, state));
    // One whose start was not begun: the record names a device without a disk.
    let added = node.kernel.add_as(MEMORY, gone.value(), FLAGS);
    note(&stock, added, gone, None, StartedState::Starting);
    // One whose disk's number was not written yet.
    let unnumbered = left(&node, &stock, gone, StartedState::Starting);
    note(&stock, unnumbered, gone, None, StartedState::Starting);
    stock.start_sweep();
    until("each goes", || {
        devices.iter().all(|id| !node.kernel.holds(*id))
            && !node.kernel.holds(added)
            && !node.kernel.holds(unnumbered)
    });
    until("their records go, and the mark's file", || {
        node.started().is_empty() && !node.mark_file(gone)
    });
    assert!(stock.unswept().is_empty());
    stock.close();
}

#[test]
fn a_record_whose_device_is_another_by_now_costs_nobody_a_device() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let other = agentrun_ublk::MarkFile::create(&node.marks, None).unwrap();
    let stock = unswept(&node);
    // The ID went to another process's device.
    let theirs = node.kernel.add_as(MEMORY, other.mark().value(), FLAGS);
    node.kernel.start_as(theirs, 77);
    note(&stock, theirs, gone, Some(1), StartedState::Waiting);
    // The ID went to a later device of the same process, whose own record names it.
    let later = left(&node, &stock, gone, StartedState::Waiting);
    let sequence = node.kernel.sequence(later).map(|sequence| sequence + 40);
    note(&stock, later, gone, sequence, StartedState::Stopping);
    stock.start_sweep();
    until("both records go", || node.started().is_empty());
    std::thread::sleep(Duration::from_millis(50));
    assert!(node.kernel.holds(theirs) && node.kernel.holds(later));
    stock.close();
}

#[test]
fn a_device_that_something_has_open_goes_with_its_opener() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let stock = unswept(&node);
    let held = left(&node, &stock, gone, StartedState::Stopping);
    let free = left(&node, &stock, gone, StartedState::Waiting);
    node.kernel.hold_open(held, true);
    let began = std::time::Instant::now();
    stock.start_sweep();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(stock.unswept(), vec![held]);
    assert!(node.kernel.holds(held));
    node.kernel.hold_open(held, false);
    until("both go", || {
        !node.kernel.holds(held) && !node.kernel.holds(free)
    });
    assert!(began.elapsed() < super::STOP_WAIT);
    until("nothing is left", || node.started().is_empty());
    stock.close();
}

#[test]
fn an_unreadable_record_keeps_its_device() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let stock = unswept(&node);
    let dev_id = left(&node, &stock, gone, StartedState::Waiting);
    std::fs::write(node.started.join(dev_id.to_string()), b"{torn").unwrap();
    stock.start_sweep();
    std::thread::sleep(Duration::from_millis(200));
    assert!(node.kernel.holds(dev_id));
    assert_eq!(node.started(), vec![dev_id]);
    stock.close();
}

#[test]
fn a_device_in_this_process_s_hands_is_not_the_sweep_s() {
    let node = Node::new();
    let gone = gone_mark(&node.marks);
    let stock = unswept(&node);
    let dev_id = left(&node, &stock, gone, StartedState::Recovering);
    let unstarted = node.kernel.add_as(MEMORY, gone.value(), FLAGS);
    let hands = [dev_id, unstarted].map(|id| stock.parts().hands.enter(id).unwrap());
    stock.start_sweep();
    std::thread::sleep(Duration::from_millis(200));
    assert!(node.kernel.holds(dev_id) && node.kernel.holds(unstarted));
    assert_eq!(node.started(), vec![dev_id]);
    drop(hands);
    stock.close();
}

/// A cell that was torn down took its records with it: only the mark's file says whose its
/// started devices were, and that nobody comes back for them.
#[test]
fn the_started_devices_of_a_node_that_is_gone_from_the_host_are_stopped() {
    let node = Node::new();
    let stock = unswept(&node);
    let homes = ["removed", "stands", "lives"].map(|name| node.dir.path().join(name));
    let [removed, stands, lives] = homes.each_ref().map(|home| {
        std::fs::create_dir_all(home).unwrap();
        agentrun_ublk::MarkFile::create(&node.marks, Some(home)).unwrap()
    });
    let started = |mark: DeviceMark, pid: i32| {
        let dev_id = node.kernel.add_as(MEMORY, mark.value(), FLAGS);
        node.kernel.start_as(dev_id, pid);
        dev_id
    };
    let marks = [removed.mark(), stands.mark(), lives.mark()];
    let of_removed = [started(marks[0], 900), started(marks[0], 900)];
    let of_stands = started(marks[1], 901);
    let of_lives = started(marks[2], 902);
    drop((removed, stands));
    node.kernel.server_died(900);
    node.kernel.server_died(901);
    // The process of the third still runs, though someone removed its directory.
    std::fs::remove_dir_all(&homes[0]).unwrap();
    std::fs::remove_dir_all(&homes[2]).unwrap();
    // One mark states no node, as that of a process under test.
    let silent = started(gone_mark(&node.marks), 903);

    stock.start_sweep();
    until("the devices of the removed node go, and its mark", || {
        of_removed.iter().all(|id| !node.kernel.holds(*id)) && !node.mark_file(marks[0])
    });
    assert!(
        [of_stands, of_lives, silent]
            .iter()
            .all(|id| node.kernel.holds(*id))
    );
    assert!(node.mark_file(marks[1]) && node.mark_file(marks[2]));
    // Its next process still takes the lock of a node that stands.
    let taken = agentrun_ublk::probe_mark(&node.marks, marks[1]).unwrap();
    assert!(matches!(taken, agentrun_ublk::MarkState::Free(_)));
    stock.close();
    drop(lives);
}
