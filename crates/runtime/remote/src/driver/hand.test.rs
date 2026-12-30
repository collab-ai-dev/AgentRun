use std::sync::Arc;
use std::time::Duration;

use agentrun_ublk::DeviceMark;

use super::{DevicesInHand, StartedState};
use crate::records::Loaded;

fn mark() -> DeviceMark {
    DeviceMark::new(7).unwrap()
}

#[test]
fn a_device_has_one_owner_until_it_is_gone_with_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let devices = DevicesInHand::new(dir.path().join("started-disks"));
    let first = devices.enter(3).unwrap();
    first.note(mark(), None, StartedState::Starting).unwrap();
    first
        .note(mark(), Some(91), StartedState::Stopping)
        .unwrap();
    assert_eq!(devices.recorded(), [3]);
    let record = devices.record(3).record().unwrap();
    assert_eq!(
        (record.mark, record.disk_sequence, record.state),
        (7, Some(91), StartedState::Stopping)
    );
    assert!(devices.try_enter(3).is_none());
    assert!(devices.try_enter(4).is_some());

    // The kernel gave the ID to a new device already: its owner waits for the file to go, and the
    // record it writes is not removed by the last owner.
    let next = {
        let devices = Arc::clone(&devices);
        std::thread::spawn(move || {
            let next = devices.enter(3).unwrap();
            next.note(mark(), None, StartedState::Starting).unwrap();
        })
    };
    std::thread::sleep(Duration::from_millis(20));
    first.gone();
    next.join().unwrap();
    let record = devices.record(3).record().unwrap();
    assert_eq!(record.state, StartedState::Starting);
}

#[test]
fn a_device_dropped_without_a_word_stays_in_hand_and_one_let_go_keeps_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let devices = DevicesInHand::new(dir.path().to_path_buf());
    drop(devices.enter(1).unwrap());
    assert!(devices.holds(1));
    let two = devices.enter(2).unwrap();
    two.note(mark(), None, StartedState::Waiting).unwrap();
    two.let_go();
    assert!(!devices.holds(2));
    assert!(matches!(devices.record(2), Loaded::Record(_)));
    assert!(matches!(devices.record(1), Loaded::Absent));
}
