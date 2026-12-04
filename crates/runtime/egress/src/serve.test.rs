use super::*;

#[test]
#[allow(clippy::useless_conversion)]
fn a_hub_descriptor_must_be_the_named_namespace() {
    let file: OwnedFd = tempfile::tempfile().unwrap().into();
    let stat = rustix::fs::fstat(&file).unwrap();
    let named = wire::NamespaceIdentity {
        device: u64::try_from(stat.st_dev).unwrap(),
        inode: u64::try_from(stat.st_ino).unwrap(),
    };
    assert!(check_jail(&file, Some(&named)).is_ok());
    let other = wire::NamespaceIdentity {
        inode: named.inode + 1,
        ..named
    };
    assert!(check_jail(&file, Some(&other)).is_err());
    assert!(check_jail(&file, None).is_err());
}
