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
    assert!(holder.revision().is_none());
    assert!(holder.install(snapshot(3, vec![policy("tenant01", 1, false)])));
    assert!(!holder.install(snapshot(3, vec![])));
    assert!(!holder.install(snapshot(2, vec![])));
    assert!(holder.get(tenant()).is_some());
    assert!(holder.install(snapshot(4, vec![])));
    assert!(holder.get(tenant()).is_none());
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
                tenant: tenant(),
                epoch: 3,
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
