#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use agentrun_domain::ProviderName;
use agentrun_error::BoxError;
use agentrun_mounts::provider::{AcquireDisposition, AcquireRequest, Health};
use agentrun_mounts::{Endpoint, Provider, SessionRecord};
use agentrun_node_config::{MountProvider, NodeConfiguration, ProviderKind};
use agentrun_vmm_ir::{Backend, CapabilityMatrix};

use super::{
    LiveProviders, MountInputs, NoLiveProviders, NodeMounts, SCRATCH_DELTAS_DIR, exporter_dir,
};

/// A provider that serves nothing: the composition only registers it.
#[derive(Debug)]
struct Idle;

impl Provider for Idle {
    fn acquire(&self, _request: &AcquireRequest<'_>) -> Result<Endpoint, BoxError> {
        Ok(Endpoint::NfsServer { port: 20_049 })
    }

    fn disposition(&self, _session: &SessionRecord) -> Result<AcquireDisposition, BoxError> {
        Ok(AcquireDisposition::NotApplied)
    }

    fn probe(&self, _session: &SessionRecord) -> Result<Health, BoxError> {
        Ok(Health::Healthy)
    }

    fn reacquire(&self, request: &AcquireRequest<'_>) -> Result<Endpoint, BoxError> {
        self.acquire(request)
    }

    fn release(&self, _session: &SessionRecord) -> Result<(), BoxError> {
        Ok(())
    }
}

/// A build that serves every provider the node file names.
struct Every;

impl LiveProviders for Every {
    fn provider(
        &self,
        _name: &ProviderName,
        _settings: &MountProvider,
    ) -> Option<Arc<dyn Provider>> {
        Some(Arc::new(Idle))
    }
}

fn configuration(root: &std::path::Path) -> NodeConfiguration {
    let mut configuration = NodeConfiguration::default();
    configuration.node.system_dir = root.join("system");
    configuration.node.run_dir = root.join("run");
    configuration.mounts.credentials_dir = Some(root.join("credentials"));
    configuration.mounts.providers.insert(
        "lake".to_owned(),
        MountProvider {
            kind: ProviderKind::S3,
            max_mounts: 3,
            server: PathBuf::from("/usr/libexec/mount-server"),
            endpoint: "https://s3.example".to_owned(),
            region: None,
            product: None,
            cache_max_bytes: None,
        },
    );
    configuration
}

fn matrix(backend: Backend) -> CapabilityMatrix {
    let mut matrix = CapabilityMatrix::simulated();
    matrix.backend = backend;
    matrix
}

#[test]
fn the_plane_registers_the_scratch_bases_always_and_the_exporter_where_a_virtiofsd_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = configuration(dir.path());
    let data_dir = dir.path().join("data");
    let simulated = matrix(Backend::Simulated);
    let inputs = MountInputs {
        configuration: &configuration,
        matrix: &simulated,
        data_dir: &data_dir,
        sellable_disk_bytes: 8 << 30,
    };
    let mounts = NodeMounts::compose_with(&inputs, &NoLiveProviders).unwrap();
    let plane = mounts.plane();
    assert_eq!(
        plane.providers().scratch().dir().as_path(),
        data_dir.join("scratch-bases")
    );
    assert_eq!(
        plane.settings().scratch_deltas_dir.as_path(),
        data_dir.join(SCRATCH_DELTAS_DIR)
    );
    assert_eq!(plane.settings().sellable_disk_bytes, 8 << 30);
    assert!(
        !plane.providers().has_exporter(),
        "no virtiofsd, no exporter"
    );
    assert!(
        plane.providers().live_providers().next().is_none(),
        "this build serves no live mount provider"
    );
    assert!(!plane.is_reconciled(), "reconciliation runs at start");

    configuration.vmm.virtiofsd = Some(PathBuf::from("/usr/libexec/virtiofsd"));
    let inputs = MountInputs {
        configuration: &configuration,
        matrix: &simulated,
        data_dir: &data_dir,
        sellable_disk_bytes: 8 << 30,
    };
    let mounts = NodeMounts::compose_with(&inputs, &NoLiveProviders).unwrap();
    assert!(mounts.plane().providers().has_exporter());
    assert_eq!(
        exporter_dir(&configuration.node.run_dir),
        dir.path().join("run").join("virtiofsd")
    );
}

#[test]
fn each_live_mount_provider_a_build_serves_is_registered_with_its_room() {
    let dir = tempfile::tempdir().unwrap();
    let configuration = configuration(dir.path());
    let firecracker = matrix(Backend::Firecracker);
    let inputs = MountInputs {
        configuration: &configuration,
        matrix: &firecracker,
        data_dir: dir.path(),
        sellable_disk_bytes: 8 << 30,
    };
    let mounts = NodeMounts::compose_with(&inputs, &Every).unwrap();
    let lake = ProviderName::parse("lake").unwrap();
    let registered = mounts.plane().providers().live(&lake).unwrap();
    assert_eq!(registered.spec.max_mounts, 3);
    assert_eq!(registered.spec.driver, "s3");
    assert!(!registered.spec.node_local);
    assert_eq!(mounts.plane().room().room(&lake), Some(3));
}

#[test]
fn a_provider_name_the_plane_cannot_hold_refuses_the_composition() {
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = configuration(dir.path());
    let provider = configuration.mounts.providers.remove("lake").unwrap();
    configuration
        .mounts
        .providers
        .insert("Not A Name".to_owned(), provider);
    let simulated = matrix(Backend::Simulated);
    let inputs = MountInputs {
        configuration: &configuration,
        matrix: &simulated,
        data_dir: dir.path(),
        sellable_disk_bytes: 8 << 30,
    };
    assert!(NodeMounts::compose_with(&inputs, &Every).is_err());
}
