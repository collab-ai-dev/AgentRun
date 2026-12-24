use agentrun_error::{OperationKind, PublicCode};

use super::*;
use crate::keyring::Role;
use crate::testkit::{policy, snapshot};

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

#[test]
fn only_a_strictly_higher_revision_replaces_the_snapshot() {
    let holder = PolicyHolder::new();
    assert!(holder.mark().is_none());
    assert!(holder.install(snapshot(3, vec![policy("tenant01", 1, false)])));
    assert!(!holder.install(snapshot(3, vec![])));
    assert!(!holder.install(snapshot(2, vec![])));
    assert!(holder.get(tenant()).is_some());
    assert!(holder.install(snapshot(4, vec![])));
    assert!(holder.get(tenant()).is_none());
}

#[test]
fn a_snapshot_of_another_history_replaces_a_higher_revision() {
    let holder = PolicyHolder::new();
    holder.install(snapshot(900, vec![policy("tenant01", 7, false)]));
    // The store was restored to a day before, and counts from there under a new epoch.
    let mut restored = snapshot(3, vec![policy("tenant01", 6, false)]);
    restored.epoch = "restored".to_owned();
    assert!(holder.install(restored.clone()));
    assert_eq!(holder.mark(), Some(FeedMark::new("restored".to_owned(), 3)));
    assert_eq!(holder.get(tenant()).unwrap().auth_epoch, 6);
    // Within a history only a higher revision is news.
    assert!(!holder.install(restored.clone()));
    restored.revision = 2;
    assert!(!holder.install(restored));
    assert_eq!(holder.mark().unwrap().revision, 3);
}

/// A warm profile whose tenant has no policy is a row left behind: it holds back no revocation.
#[test]
fn a_profile_of_nobody_holds_back_no_policy() {
    let holder = PolicyHolder::new();
    assert!(holder.install(snapshot(3, vec![policy("tenant01", 1, false)])));
    let mut next = snapshot(4, vec![policy("tenant01", 1, true)]);
    next.warm_profiles = vec![
        serde_json::from_value(serde_json::json!({
            "tenant_id": "tenant09", "id": "left", "count": 1, "last_failure": null,
            "source": {"kind": "boot", "template": "tenant09/base"},
            "created_at": 1, "updated_at": 1
        }))
        .unwrap(),
    ];
    assert!(holder.install(next));
    assert!(holder.get(tenant()).unwrap().revoked);
}

#[test]
fn a_snapshot_is_as_old_as_the_store_s_last_word_of_it() {
    let hour = Duration::from_secs(3_600);
    let holder = PolicyHolder::new();
    assert_eq!(holder.age_at(Instant::now()), None);
    // A boot from a file an hour old, and a minute since.
    holder.install(snapshot(3, vec![]));
    holder.vouched_ago(hour);
    let minute = Duration::from_secs(60);
    let old = |holder: &PolicyHolder| holder.age_at(Instant::now()).unwrap() >= hour;
    assert!(holder.age_at(Instant::now() + minute).unwrap() >= hour + minute);
    // An older revision says nothing of the one held; the held one again, and a newer one, do.
    assert!(!holder.install(snapshot(2, vec![])));
    assert!(old(&holder));
    assert!(!holder.install(snapshot(3, vec![])));
    assert!(!old(&holder));
    holder.vouched_ago(hour);
    assert!(holder.install(snapshot(4, vec![])));
    assert!(!old(&holder));
}

#[test]
fn a_tenant_is_authorized_against_its_policy() {
    let holder = PolicyHolder::new();
    holder.install(snapshot(1, vec![policy("tenant01", 2, false)]));
    let none = AHashSet::new();
    let ok = authorize_tenant(
        &Credential::Tenant {
            tenant: tenant(),
            epoch: 2,
        },
        &holder,
        &none,
    )
    .unwrap();
    assert_eq!(ok.tenant, tenant());
    for (credential, code) in [
        (
            Credential::Tenant {
                tenant: tenant(),
                epoch: 1,
            },
            PublicCode::Forbidden,
        ),
        (
            Credential::Tenant {
                tenant: TenantId::parse("tenant02").unwrap(),
                epoch: 2,
            },
            PublicCode::Forbidden,
        ),
        (
            Credential::Role(Role::Operator),
            PublicCode::Unauthenticated,
        ),
    ] {
        let refused = authorize_tenant(&credential, &holder, &none).unwrap_err();
        assert_eq!(
            refused.public_code(OperationKind::Other),
            code,
            "{credential}"
        );
    }
    let pending = authorize_tenant(
        &Credential::PendingTenant {
            name: "acme".into(),
        },
        &holder,
        &none,
    )
    .unwrap_err();
    assert!(pending.public_answer(OperationKind::Other).retryable);
}

#[test]
fn a_revoked_tenant_is_forbidden_by_its_policy_or_its_configuration() {
    let holder = PolicyHolder::new();
    holder.install(snapshot(1, vec![policy("tenant01", 1, true)]));
    let credential = Credential::Tenant {
        tenant: tenant(),
        epoch: 1,
    };
    let refused = authorize_tenant(&credential, &holder, &AHashSet::new()).unwrap_err();
    assert_eq!(
        refused.public_code(OperationKind::Other),
        PublicCode::Forbidden
    );
    let holder = PolicyHolder::new();
    holder.install(snapshot(1, vec![policy("tenant01", 1, false)]));
    let revoked: AHashSet<TenantId> = [tenant()].into_iter().collect();
    let refused = authorize_tenant(&credential, &holder, &revoked).unwrap_err();
    assert_eq!(
        refused.public_code(OperationKind::Other),
        PublicCode::Forbidden
    );
}

#[test]
fn a_file_ahead_of_the_store_serves_its_token_until_the_store_catches_up() {
    let holder = PolicyHolder::new();
    holder.install(snapshot(1, vec![policy("tenant01", 2, false)]));
    let none = AHashSet::new();
    let at = |epoch| Credential::Tenant {
        tenant: tenant(),
        epoch,
    };
    let caller = authorize_tenant(&at(3), &holder, &none).unwrap();
    assert_eq!(
        caller.policy.auth_epoch, 2,
        "the settings are still the store's"
    );
    holder.install(snapshot(2, vec![policy("tenant01", 3, false)]));
    authorize_tenant(&at(3), &holder, &none).unwrap();
    authorize_tenant(&at(2), &holder, &none).unwrap_err();
}

#[test]
fn an_old_boot_file_stops_creates_until_the_store_vouches() {
    let holder = PolicyHolder::new();
    holder.install(snapshot(4, Vec::new()));
    holder.vouched_ago(Duration::from_secs(90_000));
    holder.expire();
    assert!(holder.is_expired());
    assert!(!holder.install(snapshot(3, Vec::new())), "an older word");
    assert!(holder.is_expired());
    assert!(
        !holder.install(snapshot(4, Vec::new())),
        "the same, vouched for"
    );
    assert!(!holder.is_expired());
}
