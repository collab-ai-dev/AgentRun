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
