use super::*;

fn config(core_dumps: bool) -> AccountConfig {
    AccountConfig {
        base: DEFAULT_ACCOUNT_BASE,
        group_gid: 990,
        kvm_gid: 36,
        core_dumps,
    }
}

#[test]
fn each_vmm_has_an_account_of_its_own() {
    let account = config(true).account(4242).unwrap();
    assert_eq!(account.uid, 1_879_048_192 + 4242);
    assert_eq!(account.gid, account.uid);
    assert_eq!(account.groups, [990, 36]);
    assert_eq!(account.umask, 0o077);
    assert_eq!(account.core_limit, None);
    assert_eq!(config(false).account(1).unwrap().core_limit, Some(1));
    assert_ne!(
        config(true).account(1).unwrap().uid,
        config(true).account(2).unwrap().uid
    );
}

#[test]
fn an_account_past_the_id_space_is_refused() {
    let mut c = config(true);
    c.base = u32::MAX - 10;
    assert!(c.account(10).is_err());
    assert!(c.account(11).is_err());
    assert!(c.account(9).is_ok());
}

#[test]
fn reclamation_gives_back_the_accounts_of_ended_vmms() {
    let c = config(true);
    assert_eq!(c.pid_of(DEFAULT_ACCOUNT_BASE + 7), Some(7));
    assert_eq!(c.pid_of(DEFAULT_ACCOUNT_BASE), None);
    assert_eq!(c.pid_of(1000), None);
    let owners = [
        DEFAULT_ACCOUNT_BASE + 7,
        DEFAULT_ACCOUNT_BASE + 8,
        1000,
        DEFAULT_ACCOUNT_BASE + 7,
    ];
    assert_eq!(
        c.reclaimable(&owners, |pid| pid == 8),
        [DEFAULT_ACCOUNT_BASE + 7]
    );
}

#[test]
fn a_file_already_of_the_group_and_mode_is_left_as_it_is() {
    // Sealed, of the group, read-only: nothing changes.
    assert!(share_change(0o100440, 7, Some(7)).is_none());
    // Written before, of the group: the owner keeps the write bit, nothing changes.
    assert!(share_change(0o100640, 7, Some(7)).is_none());
    // No group asked (the node does not change owners): only the mode counts.
    assert!(share_change(0o100440, 0, None).is_none());
    // Another group, the right mode: only the group.
    assert_eq!(
        share_change(0o100440, 0, Some(7)),
        ShareChange {
            group: Some(7),
            mode: None
        }
    );
    // A mode the others read: narrowed, the owner's write bit kept.
    assert_eq!(
        share_change(0o100644, 7, Some(7)),
        ShareChange {
            group: None,
            mode: Some(0o640)
        }
    );
    assert_eq!(share_change(0o100444, 7, Some(7)).mode, Some(0o440));
}

#[test]
fn sharing_a_file_twice_changes_it_once() {
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("memory");
    std::fs::write(&file, b"m").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let gid = std::fs::metadata(&file).unwrap().gid();
    let chowned = std::cell::Cell::new(0);
    let chown = |_: &std::path::Path, _: u32| {
        chowned.set(chowned.get() + 1);
        Ok(())
    };
    let first = share_file(&file, Some(gid), chown).unwrap();
    assert_eq!(first.mode, Some(0o640));
    assert_eq!(first.group, None, "the file is of the group already");
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o7777,
        0o640
    );
    let second = share_file(&file, Some(gid), chown).unwrap();
    assert!(second.is_none());
    // Another group asks a chown.
    let third = share_file(&file, Some(gid.wrapping_add(1)), chown).unwrap();
    assert_eq!(third.group, Some(gid.wrapping_add(1)));
    assert_eq!(chowned.get(), 1);
}
