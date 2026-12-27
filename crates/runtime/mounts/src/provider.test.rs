use std::os::unix::net::UnixListener;
use std::time::Duration;

use agentrun_domain::MountAccess;

use super::*;
use crate::domain::MountDomain;
use crate::scratch::{BaseFormatter, ScratchBases};
use crate::test_support::{provider as provider_name, sandbox};

#[derive(Debug)]
struct NoFormat;

impl BaseFormatter for NoFormat {
    fn format(
        &self,
        _fs: crate::declaration::ScratchFs,
        _file: &std::path::Path,
    ) -> std::result::Result<(), String> {
        Ok(())
    }
}

fn scratch_bases() -> Arc<ScratchBases> {
    Arc::new(ScratchBases::new(
        agentrun_vmm_ir::HostPath::new("/nonexistent/scratch-bases").unwrap(),
        Arc::new(NoFormat),
    ))
}

fn record(identity: SessionIdentity) -> SessionRecord {
    SessionRecord::acquiring(identity, OperationId::new_create(), 0)
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn request(session: &SessionRecord) -> AcquireRequest<'_> {
    AcquireRequest {
        session,
        operation: session.operation,
        credential: None,
        inner: None,
        deadline: soon(),
    }
}

#[test]
fn a_directory_provider_proves_and_probes_its_directory() {
    let dir = tempfile::tempdir().unwrap();
    let path = agentrun_vmm_ir::HostPath::from_path(dir.path()).unwrap();
    let session = record(SessionIdentity::Directory {
        path: path.clone(),
        access: MountAccess::ReadOnly,
        domain: MountDomain::of_sandbox(&sandbox()),
    });
    let provider = DirectoryProvider;
    let endpoint = provider.acquire(&request(&session)).unwrap();
    assert_eq!(endpoint, Endpoint::Directory { path });
    assert_eq!(
        provider.disposition(&session).unwrap(),
        AcquireDisposition::Applied(endpoint.clone())
    );
    let ready = session.ready(endpoint);
    assert_eq!(provider.probe(&ready).unwrap(), Health::Healthy);
    assert_eq!(provider.release(&ready, soon()).unwrap(), Release::Done);
    drop(dir);
    assert_eq!(provider.probe(&ready).unwrap(), Health::Missing);
    assert_eq!(
        provider.disposition(&session).unwrap(),
        AcquireDisposition::NotApplied
    );
    assert!(provider.acquire(&request(&session)).is_err());
}

#[test]
fn a_socket_provider_never_owns_the_daemon() {
    let dir = tempfile::Builder::new().prefix("p").tempdir().unwrap();
    let path = dir.path().join("fs.sock");
    let listener = UnixListener::bind(&path).unwrap();
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let host_path = agentrun_vmm_ir::HostPath::from_path(&path).unwrap();
    let session = record(SessionIdentity::Socket {
        path: host_path.clone(),
        access: MountAccess::Exclusive,
        domain: MountDomain::of_sandbox(&sandbox()),
    });
    let provider = SocketProvider;
    let endpoint = provider.acquire(&request(&session)).unwrap();
    assert_eq!(endpoint, Endpoint::Socket { path: host_path });
    assert_eq!(
        provider
            .release(&session.ready(endpoint.clone()), soon())
            .unwrap(),
        Release::Done
    );
    assert!(path.exists(), "a release leaves someone else's socket");
    drop(listener);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        provider.probe(&session.ready(endpoint)).unwrap(),
        Health::Missing
    );
}

#[test]
fn a_provider_refuses_a_session_of_another_kind() {
    let base = record(SessionIdentity::ScratchBase {
        shape: crate::scratch::ScratchShape::new(crate::declaration::ScratchFs::Ext4, 1).unwrap(),
    });
    assert!(DirectoryProvider.acquire(&request(&base)).is_err());
    assert!(SocketProvider.probe(&base).is_err());
}

#[derive(Debug)]
struct Fixed;

impl Provider for Fixed {
    fn acquire(&self, _: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        Ok(Endpoint::NfsServer { port: 1 })
    }
    fn disposition(&self, _: &SessionRecord) -> std::result::Result<AcquireDisposition, BoxError> {
        Ok(AcquireDisposition::Unknown)
    }
    fn probe(&self, _: &SessionRecord) -> std::result::Result<Health, BoxError> {
        Ok(Health::Healthy)
    }
    fn reacquire(&self, _: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        Ok(Endpoint::NfsServer { port: 1 })
    }
    fn release(&self, _: &SessionRecord, _: Instant) -> std::result::Result<Release, BoxError> {
        Ok(Release::Done)
    }
}

#[test]
fn the_registry_finds_each_sessions_provider() {
    let providers = Providers::new(scratch_bases());
    let domain = MountDomain::of_sandbox(&sandbox());
    let dir = SessionIdentity::Directory {
        path: agentrun_vmm_ir::HostPath::new("/srv").unwrap(),
        access: MountAccess::ReadOnly,
        domain,
    };
    let exporter = SessionIdentity::Exporter {
        inner: dir.id(),
        access: MountAccess::ReadOnly,
        cache: crate::declaration::CachePreset::SharedConservative,
        holder: crate::test_support::sandbox(),
    };
    let live = SessionIdentity::Provider {
        provider: provider_name("s3"),
        driver: "s3".to_string(),
        volume: agentrun_domain::Volume::parse("v").unwrap(),
        subpath: None,
        access: MountAccess::ReadOnly,
        credential: None,
        domain,
        holder: None,
    };
    assert!(providers.for_identity(&dir).is_some());
    assert!(
        providers.for_identity(&exporter).is_none(),
        "no virtiofsd, no exporter"
    );
    assert!(providers.for_identity(&live).is_none());
    assert!(!providers.has_exporter());

    let spec = LiveProviderSpec {
        driver: "s3".to_string(),
        max_mounts: 4,
        node_local: false,
    };
    let providers = providers.with_exporter(Arc::new(Fixed)).with_live(
        provider_name("s3"),
        spec.clone(),
        Arc::new(Fixed),
    );
    assert!(providers.has_exporter());
    assert!(providers.for_identity(&exporter).is_some());
    assert!(providers.for_identity(&live).is_some());
    assert_eq!(providers.live(&provider_name("s3")).unwrap().spec, spec);
    assert_eq!(providers.live_providers().count(), 1);
    assert_eq!(Providers::label(&live), "s3");
    assert_eq!(Providers::label(&dir), "directory");
}
