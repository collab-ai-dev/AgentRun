use super::*;
use crate::sys::nr;

fn served(_ctx: &mut ThreadContext) -> SysResult<u64> {
    Ok(1)
}

#[test]
fn the_kernels_table_has_no_duplicate() {
    let t = CallTable::build();
    assert!(
        t.duplicates().is_empty(),
        "registered twice: {:?}",
        t.duplicates()
    );
}

#[test]
fn registration_records_duplicates_and_numbers_past_the_table() {
    let mut t = CallTable::empty();
    t.handle(nr::READ, served);
    t.handle(nr::READ, served);
    t.refuse(nr::REBOOT, Errno::EPERM);
    t.handle(600, served);
    assert_eq!(t.duplicates(), [nr::READ, 600]);
    assert_eq!(t.armed().collect::<Vec<_>>(), [nr::READ, nr::REBOOT]);
    assert!(matches!(t.arm(u64::from(nr::READ)), Arm::Handler(_)));
    assert!(matches!(t.arm(u64::from(nr::REBOOT)), Arm::Fixed(e) if e == Errno::EPERM));
    assert!(matches!(t.arm(600), Arm::Default));
    assert!(matches!(t.arm(0x4000_0000), Arm::Default));
    assert!(matches!(t.arm(u64::MAX), Arm::Default));
}

#[test]
fn the_named_numbers() {
    assert_eq!(nr::NAMED.len(), 321);
    assert_eq!(nr::name(0), Some("read"));
    assert_eq!(nr::name(u64::from(nr::FCHMODAT2)), Some("fchmodat2"));
    assert_eq!(nr::name(134), None);
    assert_eq!(nr::name(u64::MAX), None);
    assert!(nr::NAMED.windows(2).all(|w| w[0].0 < w[1].0));
    assert!(nr::NAMED.iter().all(|&(n, _)| (n as usize) < TABLE_SIZE));
}
