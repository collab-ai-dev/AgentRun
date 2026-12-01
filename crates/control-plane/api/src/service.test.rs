use agentrun_api::models as public;
use agentrun_domain::IdempotencyKey;
use agentrun_identity::{DigestRoute, SandboxId, TenantId};
use agentrun_internal_api::models as internal;

use super::*;

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001").unwrap()
}

fn tenant() -> TenantId {
    TenantId::parse("tenant01").unwrap()
}

#[test]
fn a_mutation_names_its_operation_by_tenant_resource_and_key() {
    let key = IdempotencyKey::parse("key-1").unwrap();
    let body = public::ResizeRequest {
        vcpus: Some(4),
        mem_mib: None,
    };
    let (a, ma) = mutation(
        tenant(),
        &sandbox(),
        DigestRoute::SandboxesResize,
        &body,
        &key,
    )
    .unwrap();
    let (b, mb) = mutation(
        tenant(),
        &sandbox(),
        DigestRoute::SandboxesResize,
        &body,
        &key,
    )
    .unwrap();
    assert_eq!(a, b);
    assert_eq!(ma.operation_digest, mb.operation_digest);
    assert_eq!(
        a,
        OperationId::mutation(tenant(), &sandbox().to_string(), "key-1")
    );
    let other = public::ResizeRequest {
        vcpus: Some(8),
        mem_mib: None,
    };
    let (c, mc) = mutation(
        tenant(),
        &sandbox(),
        DigestRoute::SandboxesResize,
        &other,
        &key,
    )
    .unwrap();
    assert_eq!(a, c, "the same key names the same operation");
    assert_ne!(
        ma.operation_digest, mc.operation_digest,
        "another body is another digest"
    );
    let (_, md) = mutation(
        tenant(),
        &sandbox(),
        DigestRoute::SandboxesPause,
        &body,
        &key,
    )
    .unwrap();
    assert_ne!(
        ma.operation_digest, md.operation_digest,
        "the route is part of the digest"
    );
    let absent = public::ResizeRequest {
        vcpus: Some(4),
        mem_mib: None,
    };
    let (_, me) = mutation(
        tenant(),
        &sandbox(),
        DigestRoute::SandboxesResize,
        &absent,
        &key,
    )
    .unwrap();
    assert_eq!(ma.operation_digest, me.operation_digest);
}

#[test]
fn a_lifecycle_patch_merges_over_the_lifecycle_in_force() {
    let current = internal::LifecyclePolicy {
        ttl_secs: Some(100),
        on_expiry: Some(internal::ExpiryAction::Kill),
        auto_resume: Some(true),
        expiry_pause_kind: None,
        idle_timeout_secs: Some(5),
    };
    let asked = public::LifecycleRequest {
        ttl_secs: Some(200),
        on_expiry: None,
        expiry_pause_kind: None,
        auto_resume: Some(false),
        idle_timeout_secs: None,
    };
    let merged = merge_lifecycle(&current, &asked).unwrap();
    assert_eq!(merged.ttl_secs, Some(200));
    assert_eq!(merged.on_expiry, Some(internal::ExpiryAction::Kill));
    assert_eq!(merged.auto_resume, Some(false));
    assert_eq!(merged.idle_timeout_secs, Some(5));
    let too_long = public::LifecycleRequest {
        ttl_secs: Some(10_000_000),
        ..asked
    };
    assert!(merge_lifecycle(&current, &too_long).is_err());
}

#[test]
fn a_list_cursor_round_trips_and_refuses_another() {
    let mut cursor = ListCursor::default();
    cursor.nodes.insert("nodea".into(), Some("c1".into()));
    cursor.nodes.insert("nodeb".into(), None);
    cursor.anchors_after = Some("x".into());
    assert_eq!(ListCursor::decode(&cursor.encode()).unwrap(), cursor);
    assert!(ListCursor::decode("!!").is_err());
}
