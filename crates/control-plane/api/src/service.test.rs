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
    // A node reads the digest as one.
    let read = agentrun_identity::SemanticDigest::parse(&ma.operation_digest).unwrap();
    assert_eq!(read.to_string(), ma.operation_digest);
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
fn a_lifecycle_patch_names_what_changes_and_nothing_else() {
    let asked = public::LifecycleRequest {
        ttl_secs: Some(200),
        on_expiry: None,
        expiry_pause_kind: None,
        auto_resume: Some(false),
        idle_timeout_secs: None,
    };
    let sent = serde_json::to_value(lifecycle_patch(&asked).unwrap()).unwrap();
    assert_eq!(
        sent,
        serde_json::json!({"ttl_secs": 200, "auto_resume": false})
    );
    let too_long = public::LifecycleRequest {
        ttl_secs: Some(10_000_000),
        ..asked.clone()
    };
    assert_eq!(
        code_of(lifecycle_patch(&too_long)),
        PublicCode::InvalidRequest
    );
    let kind = public::LifecycleRequest {
        expiry_pause_kind: Some(public::PauseKind::Memory),
        ..asked
    };
    assert!(lifecycle_patch(&kind).is_ok(), "the node knows the expiry");
    let killed = public::LifecycleRequest {
        on_expiry: Some(public::ExpiryAction::Kill),
        ..kind
    };
    assert_eq!(
        code_of(lifecycle_patch(&killed)),
        PublicCode::UnsupportedCombination
    );
}

#[test]
fn a_toolkit_request_s_identity_holds_no_key_and_no_query() {
    let request: public::ToolkitRequest = serde_json::from_value(serde_json::json!({
        "source": {
            "url": "https://a.example.com/kits/a.tar?versionId=7#x",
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
    assert_eq!(kept.source.url, "https://a.example.com/kits/a.tar");
    assert_eq!(
        kept.source.endpoint.as_deref(),
        Some("https://minio.example.com:9000/")
    );
    assert_eq!(kept.source.region.as_deref(), Some("eu-1"));
    let text = serde_json::to_string(&kept).unwrap();
    for gone in ["AKID", "secret", "session", "versionId", "token"] {
        assert!(!text.contains(gone), "{gone} in {text}");
    }
    // A log line that prints the request as it came has no secret of it either.
    let mut request = request;
    request.source.secret_access_key = Some("s3cr3t".to_owned());
    request.source.session_token = Some("s3ss10n".to_owned());
    let printed = format!("{request:?} {kept:?}");
    for gone in ["s3cr3t", "s3ss10n"] {
        assert!(!printed.contains(gone), "{printed}");
    }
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
        scratch_mib: None,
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
            scratch_mib: None,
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
    // Between two steps no boot runs, and a memory restore is told so before it starts.
    for mode in [ColdBoot, MemoryRestore] {
        assert_eq!(
            code_of(check_archived_size(&shrinkable, mode, None, Some(600))),
            InvalidRequest
        );
    }
}

#[test]
fn a_memory_restore_is_placed_with_room_for_the_larger_of_each_dimension() {
    use internal::ResumeMode::{ColdBoot, MemoryRestore};
    let paused = internal::ResourceRequest {
        vcpus: 2,
        mem_mib: 1024,
        disk_mib: 4096,
        scratch_mib: None,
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
