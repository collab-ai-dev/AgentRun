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

#[test]
fn a_toolkit_request_s_identity_holds_no_key_and_no_query() {
    let request: public::ToolkitRequest = serde_json::from_value(serde_json::json!({
        "source": {
            "url": "s3://bucket/kits/a.tar?versionId=7#x",
            "endpoint": "https://minio.example.com:9000/?token=t",
            "region": "eu-1",
            "access_key_id": "AKID",
            "secret_access_key": "secret",
            "session_token": "session"
        },
        "format": "tar"
    }))
    .unwrap();
    let kept = keyless(&request);
    assert_eq!(kept.source.url, "s3://bucket/kits/a.tar");
    assert_eq!(
        kept.source.endpoint.as_deref(),
        Some("https://minio.example.com:9000/")
    );
    assert_eq!(kept.source.region.as_deref(), Some("eu-1"));
    let text = serde_json::to_string(&kept).unwrap();
    for gone in ["AKID", "secret", "session", "versionId", "token"] {
        assert!(!text.contains(gone), "{gone} in {text}");
    }
}

#[test]
fn a_source_s_host_is_its_authority_without_user_or_port() {
    assert_eq!(
        source_host("https://u:p@Tools.Example.com:8443/a?b").as_deref(),
        Some("tools.example.com")
    );
    assert_eq!(source_host("s3://bucket/key").as_deref(), Some("bucket"));
    assert_eq!(
        source_host("http://[2001:db8::1]:80/x").as_deref(),
        Some("2001:db8::1")
    );
    assert_eq!(source_host("no-scheme/x"), None);
    assert_eq!(source_host("https:///x"), None);
}

fn code_of<T: std::fmt::Debug>(result: Result<T>) -> agentrun_error::PublicCode {
    result
        .unwrap_err()
        .public_code(agentrun_error::OperationKind::Other)
}

#[test]
fn a_resume_above_the_tenant_s_ceilings_is_invalid() {
    assert!(check_size_ceiling(8, 4096, None, None).is_ok());
    assert!(check_size_ceiling(8, 4096, Some(8), Some(4096)).is_ok());
    assert_eq!(
        code_of(check_size_ceiling(8, 4096, Some(9), None)),
        agentrun_error::PublicCode::InvalidRequest
    );
    assert_eq!(
        code_of(check_size_ceiling(8, 4096, None, Some(4097))),
        agentrun_error::PublicCode::InvalidRequest
    );
}

#[test]
fn a_resume_owes_a_resize_only_where_the_sandbox_runs_at_another_size() {
    let resources = internal::ResourceRequest {
        vcpus: 2,
        mem_mib: 1024,
        disk_mib: 4096,
    };
    assert_eq!(resize_owed(&resources, None, None), None);
    assert_eq!(resize_owed(&resources, Some(2), Some(1024)), None);
    assert_eq!(
        resize_owed(&resources, None, Some(1536)),
        Some(public::ResizeRequest {
            vcpus: Some(2),
            mem_mib: Some(1536)
        }),
        "the resize names the whole target"
    );
    assert_eq!(
        resize_owed(&resources, Some(4), None),
        Some(public::ResizeRequest {
            vcpus: Some(4),
            mem_mib: Some(1024)
        })
    );
}

#[test]
fn the_retried_resume_s_resize_is_one_operation() {
    let resume = OperationId::mutation(tenant(), &sandbox().to_string(), "key-1");
    assert_eq!(
        OperationId::resume_resize(resume),
        OperationId::resume_resize(resume)
    );
    assert_ne!(OperationId::resume_resize(resume), resume);
}

fn spec(mode: internal::MemResizeMode) -> internal::SandboxRestoreSpec {
    internal::SandboxRestoreSpec {
        resources: internal::ResourceRequest {
            vcpus: 2,
            mem_mib: 1024,
            disk_mib: 4096,
        },
        vcpus_max: Some(4),
        mem_resize: Some(internal::MemResize {
            mode,
            max_mib: 2048,
        }),
        ..Default::default()
    }
}

#[test]
fn an_archived_resume_s_size_is_checked_against_its_restore() {
    use agentrun_error::PublicCode::{InvalidRequest, LifecycleConflict};
    use internal::MemResizeMode::{Grow, GrowAndShrink};
    use internal::ResumeMode::{ColdBoot, MemoryRestore};
    let shrinkable = spec(GrowAndShrink);
    let growable = spec(Grow);
    assert!(!check_archived_size(&growable, MemoryRestore, None, None).unwrap());
    assert!(!check_archived_size(&growable, MemoryRestore, Some(2), Some(1024)).unwrap());
    assert!(check_archived_size(&growable, MemoryRestore, None, Some(1536)).unwrap());
    assert!(check_archived_size(&shrinkable, MemoryRestore, None, Some(512)).unwrap());
    assert_eq!(
        code_of(check_archived_size(
            &growable,
            MemoryRestore,
            None,
            Some(512)
        )),
        LifecycleConflict,
        "a memory restore shrinks only a grow_and_shrink boot"
    );
    assert_eq!(
        code_of(check_archived_size(
            &shrinkable,
            MemoryRestore,
            Some(4),
            Some(512)
        )),
        InvalidRequest,
        "a memory restore grows and shrinks apart"
    );
    assert_eq!(
        code_of(check_archived_size(
            &growable,
            MemoryRestore,
            None,
            Some(2176)
        )),
        LifecycleConflict
    );
    assert_eq!(
        code_of(check_archived_size(&growable, MemoryRestore, Some(5), None)),
        LifecycleConflict
    );
    assert_eq!(
        code_of(check_archived_size(&growable, MemoryRestore, Some(0), None)),
        LifecycleConflict
    );
    let fixed = internal::SandboxRestoreSpec {
        vcpus_max: None,
        mem_resize: None,
        ..spec(Grow)
    };
    assert_eq!(
        code_of(check_archived_size(&fixed, MemoryRestore, Some(3), None)),
        LifecycleConflict
    );
    assert_eq!(
        code_of(check_archived_size(&fixed, ColdBoot, None, Some(1152))),
        LifecycleConflict
    );
    // A cold boot takes a smaller memory, and a mixed size, on the 128 MiB steps below the
    // maximum.
    assert!(check_archived_size(&growable, ColdBoot, Some(4), Some(640)).unwrap());
    assert_eq!(
        code_of(check_archived_size(&growable, ColdBoot, None, Some(600))),
        InvalidRequest
    );
}

#[test]
fn a_memory_restore_is_placed_with_room_for_the_larger_of_each_dimension() {
    use internal::ResumeMode::{ColdBoot, MemoryRestore};
    let paused = internal::ResourceRequest {
        vcpus: 2,
        mem_mib: 1024,
        disk_mib: 4096,
    };
    assert_eq!(archived_room(&paused, MemoryRestore, None, None), (2, 1024));
    // Restored at its paused size, then resized: room for both.
    assert_eq!(
        archived_room(&paused, MemoryRestore, Some(4), Some(2048)),
        (4, 2048)
    );
    assert_eq!(
        archived_room(&paused, MemoryRestore, None, Some(512)),
        (2, 1024),
        "a shrink is restored at the paused size first"
    );
    // A cold boot boots at the size it names.
    assert_eq!(
        archived_room(&paused, ColdBoot, Some(1), Some(512)),
        (1, 512)
    );
    assert_eq!(archived_room(&paused, ColdBoot, Some(4), None), (4, 1024));
}
