#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode};
use agentrun_identity::{ArtifactId, InstanceId, NodeTag, OperationId, SandboxId, TenantId};
use agentrun_internal_api::models as internal;
use agentrun_node::subsystems::{PublicationReads, PublishedReader, RootRead};
use parking_lot::Mutex;

use super::{ArtifactResolver, PublishedResolver, wire_major};

/// One root read as the remote process was asked it: the artifact, its manifest, the root, the
/// reading tenant and the root's chain.
type AskedRead = (String, String, String, String, Option<String>);

/// A remote process that records the root it was asked for and holds none.
#[derive(Debug, Default)]
struct Asked {
    reads: Mutex<Vec<AskedRead>>,
}

impl PublicationReads for Asked {
    fn read_root(&self, read: RootRead<'_>) -> Result<Vec<u8>, BoxError> {
        self.reads.lock().push((
            read.artifact.to_string(),
            read.manifest.to_owned(),
            read.root.to_owned(),
            read.tenant.to_string(),
            read.rootfs_chain.map(str::to_owned),
        ));
        Err(BoxError::new(agentrun_node::EngineError::RemoteRefused {
            what: "a root's read".to_owned(),
            reason: "the origin holds no root".to_owned(),
            retryable: false,
            location: snafu::location!(),
        }))
    }

    fn fetch_document(&self, key: &str, _deadline_unix_ms: u64) -> Result<Vec<u8>, BoxError> {
        Err(BoxError::new(agentrun_node::EngineError::RemoteRefused {
            what: "a document's fetch".to_owned(),
            reason: format!("no {key}"),
            retryable: false,
            location: snafu::location!(),
        }))
    }
}

fn tenant() -> TenantId {
    TenantId::parse("t0a1b2c3").unwrap()
}

fn sandbox() -> SandboxId {
    SandboxId::create_attempt(
        tenant(),
        OperationId::new_create(),
        InstanceId::from_uuid(agentrun_identity::Uuid::now_v7()),
        NodeTag::parse("n9x8y7w6").unwrap(),
    )
}

fn ready(artifact: ArtifactId) -> internal::AuthorizedArtifactDescriptor {
    let mut descriptor =
        internal::AuthorizedArtifactDescriptor::new(internal::AuthorizedArtifactKind::Ready);
    descriptor.ready = Some(internal::ReadyArtifactDescriptor {
        artifact_id: artifact.to_string(),
        kind: internal::ArtifactKind::Snapshot,
        manifest_digest: format!("sha256:{}", "ab".repeat(32)),
        tenant_id: tenant().to_string(),
        compatibility_fingerprint: "f".to_owned(),
        cpu_template: "T2".to_owned(),
        restore_format: internal::RestoreFormat::new("hardware".to_owned(), 1),
        agent_wire: "1.3".to_owned(),
        memory_base: None,
        boot_fingerprint: "b".to_owned(),
        vcpus: Some(2),
        mem_mib: Some(512),
        disk_mib: Some(1_024),
        ready_revision: 1,
        object_url: "origin://drill/roots/sha256:00.01".to_owned(),
        object_access_expires_at: 0,
        memory_chain: None,
        rootfs_chain: Some(internal::RootfsChainRef {
            document_digest: format!("sha256:{}", "cd".repeat(32)),
        }),
        holders: None,
    });
    descriptor
}

fn resolver() -> (Arc<Asked>, PublishedResolver) {
    let asked = Arc::new(Asked::default());
    let own = internal::RestoreFormat::new("hardware".to_owned(), 2);
    let reader = Arc::new(PublishedReader::new(
        Arc::clone(&asked) as Arc<dyn PublicationReads>
    ));
    let resolver =
        PublishedResolver::new(reader).with_node(&["1.0".to_owned(), "2.1".to_owned()], "T2", own);
    (asked, resolver)
}

/// A restore of the memory.
const MEMORY: internal::ResumeMode = internal::ResumeMode::MemoryRestore;

fn code(error: &BoxError) -> StatusCode {
    error.status_code()
}

#[test]
fn a_wire_names_its_major() {
    assert_eq!(wire_major("1.3"), Some(1));
    assert_eq!(wire_major("12.0"), Some(12));
    assert_eq!(wire_major("1"), None);
    assert_eq!(wire_major("a.b"), None);
}

#[test]
fn a_ready_descriptor_reads_the_root_its_location_names() {
    let (asked, resolver) = resolver();
    let artifact = ArtifactId::new_v7(false, tenant());
    let error = resolver
        .checkpoint(&ready(artifact), sandbox(), MEMORY, u64::MAX)
        .unwrap_err();
    // The origin holds no root: the artifact is unavailable, not a fault of the node.
    assert_eq!(
        code(&error),
        StatusCode::Internal(InternalCode::ArtifactUnavailable)
    );
    let reads = asked.reads.lock();
    assert_eq!(reads.len(), 1);
    let (named, manifest, root, reader, chain) = &reads[0];
    assert_eq!(named, &artifact.to_string());
    assert_eq!(manifest, &format!("sha256:{}", "ab".repeat(32)));
    assert_eq!(root, "origin://drill/roots/sha256:00.01");
    assert_eq!(reader, &tenant().to_string());
    assert_eq!(
        chain.as_deref(),
        Some(format!("sha256:{}", "cd".repeat(32)).as_str())
    );
}

#[test]
fn a_descriptor_the_node_cannot_restore_is_refused_before_any_read() {
    let (asked, resolver) = resolver();
    let artifact = ArtifactId::new_v7(false, tenant());

    let mut wire = ready(artifact);
    if let Some(ready) = wire.ready.as_mut() {
        ready.agent_wire = "3.0".to_owned();
    }
    let error = resolver
        .checkpoint(&wire, sandbox(), MEMORY, u64::MAX)
        .unwrap_err();
    assert_eq!(code(&error), StatusCode::Internal(InternalCode::Infeasible));

    let mut cpu = ready(artifact);
    if let Some(ready) = cpu.ready.as_mut() {
        ready.cpu_template = "T1".to_owned();
    }
    let error = resolver
        .checkpoint(&cpu, sandbox(), MEMORY, u64::MAX)
        .unwrap_err();
    assert_eq!(code(&error), StatusCode::Internal(InternalCode::Infeasible));

    let mut format = ready(artifact);
    for (family, revision) in [("pvm", 1), ("hardware", 3)] {
        if let Some(ready) = format.ready.as_mut() {
            ready.restore_format = internal::RestoreFormat::new(family.to_owned(), revision);
        }
        let error = resolver.checkpoint(&format, sandbox(), MEMORY, u64::MAX);
        assert_eq!(
            code(&error.unwrap_err()),
            StatusCode::Internal(InternalCode::Infeasible)
        );
    }
    assert!(asked.reads.lock().is_empty());
}

#[test]
fn a_cold_boot_takes_the_disks_of_any_node() {
    let (asked, resolver) = resolver();
    let mut other = ready(ArtifactId::new_v7(false, tenant()));
    if let Some(ready) = other.ready.as_mut() {
        ready.agent_wire = "3.0".to_owned();
        ready.cpu_template = "T1".to_owned();
        ready.restore_format = internal::RestoreFormat::new("pvm".to_owned(), 9);
    }
    let boot = internal::ResumeMode::ColdBoot;
    let error = resolver.checkpoint(&other, sandbox(), boot, u64::MAX);
    // It is read: only the origin, which holds no root, stops it.
    assert_eq!(
        code(&error.unwrap_err()),
        StatusCode::Internal(InternalCode::ArtifactUnavailable)
    );
    assert_eq!(asked.reads.lock().len(), 1);
}

#[test]
fn a_held_descriptor_reads_the_root_its_hold_imported_and_never_an_origin() {
    let (asked, resolver) = resolver();
    let artifact = ArtifactId::new_v7(false, tenant());
    let mut held =
        internal::AuthorizedArtifactDescriptor::new(internal::AuthorizedArtifactKind::Held);
    held.held = Some(internal::HeldArtifactDescriptor {
        artifact_id: artifact.to_string(),
        kind: internal::ArtifactKind::Snapshot,
        manifest_digest: format!("sha256:{}", "ab".repeat(32)),
        tenant_id: tenant().to_string(),
        cpu_template: "T2".to_owned(),
        restore_format: internal::RestoreFormat::new("hardware".to_owned(), 2),
        agent_wire: "1.3".to_owned(),
        vcpus: 2,
        mem_mib: 512,
        disk_mib: 1_024,
        root: format!("sha256:{}", "ef".repeat(32)),
        ..internal::HeldArtifactDescriptor::default()
    });
    // The resolver's reader keeps no store: nothing was imported, and no origin is asked.
    let error = resolver
        .checkpoint(&held, sandbox(), MEMORY, u64::MAX)
        .unwrap_err();
    assert_eq!(
        code(&error),
        StatusCode::Internal(InternalCode::ArtifactUnavailable)
    );
    assert!(asked.reads.lock().is_empty());

    // One the node cannot restore is refused before any read.
    if let Some(descriptor) = held.held.as_mut() {
        descriptor.cpu_template = "T1".to_owned();
    }
    let error = resolver
        .checkpoint(&held, sandbox(), MEMORY, u64::MAX)
        .unwrap_err();
    assert_eq!(code(&error), StatusCode::Internal(InternalCode::Infeasible));
}

#[test]
fn sealed_and_empty_descriptors_are_refused_by_kind() {
    let (_, resolver) = resolver();

    let mut sealed =
        internal::AuthorizedArtifactDescriptor::new(internal::AuthorizedArtifactKind::Sealed);
    sealed.sealed = Some(internal::SealedArtifactDescriptor::default());
    let error = resolver
        .checkpoint(&sealed, sandbox(), MEMORY, u64::MAX)
        .unwrap_err();
    assert_eq!(code(&error), StatusCode::Internal(InternalCode::NotHeld));

    let empty =
        internal::AuthorizedArtifactDescriptor::new(internal::AuthorizedArtifactKind::Ready);
    let error = resolver
        .checkpoint(&empty, sandbox(), MEMORY, u64::MAX)
        .unwrap_err();
    assert_eq!(
        code(&error),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
}
