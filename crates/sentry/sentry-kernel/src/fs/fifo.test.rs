use super::*;

#[test]
fn write_opens_count_by_device_and_inode() {
    let f = Fifos::default();
    let id = FileId {
        kind: super::super::types::S_IFIFO,
        dev: 3,
        ino: 9,
    };
    assert_eq!(f.write_opens(&id), 0);
    f.opened_for_write(&id);
    f.opened_for_write(&id);
    assert_eq!(f.write_opens(&id), 2);
    let other = FileId { ino: 10, ..id };
    assert_eq!(f.write_opens(&other), 0);
}
