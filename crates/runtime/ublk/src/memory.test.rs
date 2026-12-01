use super::*;
use crate::error::UblkError;

#[test]
fn members_join_and_the_last_one_stops_it() {
    let mut device = MemoryDevice::found("k".to_owned(), 3, 1u32, true);
    assert_eq!(device.founder(), &1);
    device.join(2).unwrap();
    device.join(2).unwrap();
    assert_eq!(device.members().count(), 2);
    assert_eq!(device.leave(&1), Leave::Stay);
    assert_eq!(device.leave(&9), Leave::NotMember);
    assert_eq!(device.leave(&2), Leave::LastLeft);
    assert_eq!(device.key(), "k");
    assert_eq!(device.dev_id(), 3);
}

#[test]
fn an_ended_device_tells_its_members_once_and_takes_no_one() {
    let mut device = MemoryDevice::found("k".to_owned(), 3, 1u32, false);
    device.join(2).unwrap();
    assert_eq!(device.end(), vec![1, 2]);
    assert_eq!(device.state(), DeviceState::Ended);
    assert!(device.end().is_empty());
    assert!(matches!(device.join(3), Err(UblkError::Ended { .. })));
    assert_eq!(device.state(), DeviceState::Ended);
}

#[test]
fn read_ahead_is_set_again_only_on_a_new_device() {
    let fresh = MemoryDevice::found("k".to_owned(), 3, 1u32, true);
    assert_eq!(fresh.read_ahead_again().len(), 4);
    assert_eq!(
        fresh.read_ahead_again()[3],
        std::time::Duration::from_millis(1600)
    );
    let ahead = MemoryDevice::found("k".to_owned(), 3, 1u32, false);
    assert!(ahead.read_ahead_again().is_empty());
}
