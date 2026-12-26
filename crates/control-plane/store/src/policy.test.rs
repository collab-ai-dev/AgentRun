use agentrun_internal_api::models::{
    ArchiveTarget, NetworkPolicyReference, SandboxClass, TenantPolicy,
};

use super::*;

fn policy(epoch: u64) -> TenantPolicy {
    TenantPolicy {
        tenant_id: "tenant01".to_owned(),
        auth_epoch: epoch,
        archive_target: ArchiveTarget::ObjectStorage,
        default_class: SandboxClass::LatencySensitive,
        max_class: SandboxClass::LatencySensitive,
        ..TenantPolicy::default()
    }
}

fn refused(held: &TenantPolicy, new: &TenantPolicy) -> bool {
    match may_replace(held, new) {
        Ok(_) => false,
        Err(e) => {
            assert_eq!(e.refusal(), Some(Refusal::AuthEpochConflict), "{e:?}");
            true
        }
    }
}

#[test]
fn an_equal_policy_changes_nothing_whenever_it_was_written() {
    let mut later = policy(3);
    later.updated_at = 77;
    assert_eq!(may_replace(&policy(3), &later).unwrap(), Change::Nothing);
}

#[test]
fn an_epoch_orders_the_revocation_and_the_ceiling() {
    let mut revoked = policy(2);
    revoked.revoked = true;
    let mut capped = policy(2);
    capped.network_ceiling = Some(NetworkPolicyReference {
        policy_id: "egress".to_owned(),
        version: "1".to_owned(),
    });
    for changed in [&revoked, &capped] {
        assert!(refused(&policy(2), changed), "a tightening at one epoch");
        assert!(refused(changed, &policy(2)), "a loosening at one epoch");
        assert!(refused(changed, &policy(1)), "an older file");
        assert_eq!(may_replace(changed, &policy(3)).unwrap(), Change::Write);
    }
}

#[test]
fn within_an_epoch_the_operator_s_revision_orders_the_other_settings() {
    let with = |revision: Option<u64>, limit: u64| {
        let mut policy = policy(1);
        policy.config_revision = revision;
        policy.quota_limit = limit;
        policy
    };
    // Without a revision the last write wins.
    assert_eq!(
        may_replace(&with(None, 1), &with(None, 2)).unwrap(),
        Change::Write
    );
    assert_eq!(
        may_replace(&with(None, 1), &with(Some(1), 2)).unwrap(),
        Change::Write
    );
    assert_eq!(
        may_replace(&with(Some(1), 1), &with(Some(2), 2)).unwrap(),
        Change::Write
    );
    assert!(refused(&with(Some(2), 1), &with(Some(1), 2)));
    assert!(refused(&with(Some(2), 1), &with(Some(2), 2)));
    assert!(refused(&with(Some(2), 1), &with(None, 2)));
}

#[test]
fn a_policy_whose_fields_contradict_each_other_is_refused() {
    type Break = fn(&mut TenantPolicy);
    let broken: [(&str, Break); 5] = [
        ("archive_after_secs", |p| {
            p.archive_target = ArchiveTarget::None;
            p.archive_after_secs = 60;
        }),
        ("replica", |p| {
            p.archive_target = ArchiveTarget::None;
            p.replica_period_secs = Some(60);
        }),
        ("default_class", |p| p.max_class = SandboxClass::BestEffort),
        ("quota_limit", |p| {
            p.quota_limit = i64::MAX.unsigned_abs();
            p.quota_margin = 1;
        }),
        ("local_refill_per_second", |p| {
            p.local_refill_per_second = f64::NAN;
        }),
    ];
    check(&policy(1)).unwrap();
    for (names, change) in broken {
        let mut policy = policy(1);
        change(&mut policy);
        let error = check(&policy).unwrap_err();
        assert_eq!(error.refusal(), Some(Refusal::InvalidRequest));
        assert!(error.to_string().contains(names), "{error}");
    }
}
