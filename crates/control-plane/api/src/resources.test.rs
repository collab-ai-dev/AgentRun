use agentrun_api::models as public;
use agentrun_internal_api::models as internal;

use super::*;

#[test]
fn a_deleted_toolkit_is_not_one() {
    let stored = internal::StoreToolkit {
        id: "art1-tenant01-0190f0e87c1a70008000000000000001".into(),
        tenant_id: "tenant01".into(),
        state: internal::StoreToolkitState::Ready,
        description: Some("tools".into()),
        owner: Default::default(),
        pushed: true,
        digest: None,
        size_bytes: Some(10),
        error: None,
        operation_id: None,
        created_at: 5,
    };
    let toolkit = toolkit(&stored).unwrap();
    assert_eq!(toolkit.state, public::ToolkitState::Ready);
    assert_eq!(toolkit.created_at_ms, 5);
    let deleted = internal::StoreToolkit {
        state: internal::StoreToolkitState::Deleted,
        ..stored
    };
    assert!(super::toolkit(&deleted).is_none());
}

#[test]
fn a_page_limit_is_one_to_a_thousand() {
    assert_eq!(page_limit(None).unwrap(), 100);
    assert_eq!(page_limit(Some(1_000)).unwrap(), 1_000);
    assert!(page_limit(Some(0)).is_err());
    assert!(page_limit(Some(1_001)).is_err());
}
