#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;

use agentrun_domain::ProviderName;
use agentrun_error::BoxError;
use agentrun_mounts::provider::{AcquireDisposition, AcquireRequest, Health, Release};
use agentrun_mounts::{Endpoint, Provider, SessionRecord};
use agentrun_node_config::{MountProvider, NodeConfiguration, ProviderKind};
use agentrun_vmm_ir::{Backend, CapabilityMatrix};

use super::{
    LOOK_EVERY, LiveProviders, MountInputs, NoLiveProviders, NodeMounts, Pace, SCRATCH_DELTAS_DIR,
    STEADY, exporter_dir,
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

    fn release(
        &self,
        _session: &SessionRecord,
        _deadline: std::time::Instant,
    ) -> Result<Release, BoxError> {
        Ok(Release::Done)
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

/// A mount server that ends once is started at once; one that ends as soon as it serves, or
/// whose store is away, is tried at growing distances.
#[test]
fn a_mount_server_in_trouble_is_started_at_growing_distances() {
    use std::time::{Duration, Instant};
    let secs = Duration::from_secs;
    let mut pace = Pace::default();
    let mut now = Instant::now();
    assert_eq!(pace.look(), LOOK_EVERY);
    let mut waits = Vec::new();
    for _ in 0..6 {
        waits.push(pace.ended(now).as_secs());
        pace.looked(0, now);
        now += secs(5);
    }
    assert_eq!(waits, [0, 1, 2, 4, 8, 15]);
    // It serves for a while: the next end is a first one again.
    now += STEADY;
    pace.looked(0, now);
    assert_eq!((pace.look(), pace.ended(now)), (LOOK_EVERY, secs(0)));
    now += STEADY;
    let mut looks = Vec::new();
    for _ in 0..6 {
        pace.looked(1, now);
        looks.push(pace.look().as_secs());
    }
    assert_eq!(looks, [1, 2, 4, 8, 15, 15]);
    pace.looked(0, now);
    assert_eq!(pace.look(), LOOK_EVERY);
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
            file_mode: None,
            keep_attributes: None,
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

/// A live mount through the plane, over the node's mount server and a fake S3 store: the
/// credential reaches the store's signer and no file of the server's directory; the guest's
/// writes (an NFS client on the forward's port) reach the store when the plane releases the
/// mount, and a restarted plane's probe finds the server gone.
#[test]
fn a_live_mount_is_served_by_the_mount_server_and_its_writes_reach_the_store_at_release() {
    use agentrun_domain::{GuestPath, MountAccess, Volume};
    use agentrun_identity::{ExecutionGeneration, OperationId, SandboxId, Tenancy};
    use agentrun_mount_server::daemon::Daemon;
    use agentrun_mount_server::fake_s3::FakeS3;
    use agentrun_mount_server::test_nfs::Nfs;
    use agentrun_mounts::credential::Credentials;
    use agentrun_mounts::declaration::{ProviderMount, SecretRef, SnapshotPolicy, Subpath};
    use agentrun_mounts::scratch::SparseDeltas;
    use agentrun_mounts::{
        AdmissionRequest, Declaration, DeclarationFields, LiveFsCapture, LiveProviderSpec,
        MemoryLedger, MountName, MountPlane, PlaneSettings, Providers, RemountGeneration,
        ScratchBases, Source, StartKind,
    };
    use agentrun_vmm_ir::{GuestOs, HostPath};

    use super::{ServerProviders, UnformattedBases, mount_server_dir};

    let dir = tempfile::tempdir().unwrap();
    let s3 = FakeS3::start("lake-volume", "AKPROVIDERTEST");
    let mut configuration = configuration(dir.path());
    let settings = configuration.mounts.providers.get_mut("lake").unwrap();
    settings.endpoint = s3.endpoint();
    let settings = settings.clone();
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    let credentials = dir.path().join("credentials");
    let tenant = credentials.join(sandbox.tenant().as_str());
    std::fs::create_dir_all(&tenant).unwrap();
    std::fs::write(tenant.join("key"), s3.credential()).unwrap();
    std::fs::set_permissions(
        tenant.join("key"),
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();

    // The daemon the node would start, in this process.
    let server_dir = mount_server_dir(&configuration.node.system_dir);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let daemon = Arc::new(Daemon::open(&server_dir).unwrap());
    let shutdown = tokio_util::sync::CancellationToken::new();
    runtime.spawn(Arc::clone(&daemon).serve(shutdown.clone()));
    // The daemon answers before the plane's first acquire, which would otherwise start one.
    let client = agentrun_mount_server::client::Client::new(&server_dir, "/nonexistent");
    let ready = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while client.hello().is_err() {
        assert!(
            std::time::Instant::now() < ready,
            "the daemon never answered"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let lake = ProviderName::parse("lake").unwrap();
    let provider = ServerProviders::new(&server_dir)
        .provider(&lake, &settings)
        .unwrap();
    let providers = Providers::new(Arc::new(ScratchBases::new(
        HostPath::from_path(&dir.path().join("bases")).unwrap(),
        Arc::new(UnformattedBases),
    )))
    .with_live(
        lake.clone(),
        LiveProviderSpec {
            driver: "s3".into(),
            max_mounts: 2,
            node_local: false,
        },
        provider,
    );
    let plane = MountPlane::new(
        Arc::new(MemoryLedger::new()),
        providers,
        Credentials::new(Some(credentials)),
        Arc::new(SparseDeltas),
        matrix(Backend::Firecracker),
        PlaneSettings::new(
            HostPath::from_path(&dir.path().join("deltas")).unwrap(),
            8 << 30,
        ),
    );
    let declaration = Declaration::new(DeclarationFields {
        name: MountName::parse("data").unwrap(),
        guest_path: GuestPath::parse("/data").unwrap(),
        source: Source::Provider(ProviderMount {
            provider: lake,
            volume: Volume::parse("lake-volume").unwrap(),
            subpath: Some(Subpath::parse("team/a").unwrap()),
            secret_ref: Some(SecretRef::parse("key").unwrap()),
            access: MountAccess::Exclusive,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap();
    let admitted = plane
        .admit(&AdmissionRequest {
            sandbox,
            start: StartKind::Boot,
            template: &[],
            request: std::slice::from_ref(&declaration),
            live_fs: Some(LiveFsCapture::DetachOnPause),
            os: GuestOs::Linux,
            networked: true,
            unattended: agentrun_mounts::Unattended::default(),
        })
        .unwrap();
    plane.prepare(sandbox, &admitted.set).unwrap();
    plane.acquire(sandbox, OperationId::new_create()).unwrap();
    let armed = plane
        .arm(
            sandbox,
            RemountGeneration::new(Tenancy(1), ExecutionGeneration(1)),
        )
        .unwrap();
    assert_eq!(armed.forwards.len(), 1);
    assert_eq!(armed.forwards[0].gateway_port, 2049);
    let port = armed.forwards[0].server_port;

    // The guest writes through its forward.
    let mut nfs = Nfs::connect(port);
    let root = nfs.mount_root();
    let file = nfs.create(&root, "result.txt").unwrap();
    nfs.write(&file, 0, b"written by the guest").unwrap();
    drop(nfs);
    for entry in walk(&server_dir) {
        let text = std::fs::read(&entry).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        assert!(
            !text.contains("fake-secret-AKPROVIDERTEST"),
            "{} holds the credential",
            entry.display()
        );
    }

    // The capture's release stops the server once the store has every write.
    let teardown = plane.release_live(sandbox).unwrap();
    assert_eq!(teardown.released.len(), 1, "{teardown:?}");
    assert_eq!(
        s3.get("team/a/result.txt").unwrap(),
        b"written by the guest"
    );
    assert!(!agentrun_mount_server::client::probe(
        port,
        std::time::Duration::from_millis(300)
    ));
    // The resume acquires it again: a fresh server of the same volume.
    let again = agentrun_mounts::declaration::MountSet::new(vec![declaration]).unwrap();
    plane.prepare(sandbox, &again).unwrap();
    plane.acquire(sandbox, OperationId::new_create()).unwrap();
    let armed = plane
        .arm(
            sandbox,
            RemountGeneration::new(Tenancy(1), ExecutionGeneration(2)),
        )
        .unwrap();
    let mut nfs = Nfs::connect(armed.forwards[0].server_port);
    let root = nfs.mount_root();
    let file = nfs.lookup(&root, "result.txt").unwrap();
    assert_eq!(nfs.read(&file, 0, 100).unwrap(), b"written by the guest");
    drop(nfs);
    plane.teardown(sandbox).unwrap();
    shutdown.cancel();
}

fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                files.extend(walk(&path));
            } else if !path.to_string_lossy().ends_with(".sock") {
                files.push(path);
            }
        }
    }
    files
}

#[test]
fn a_driver_with_no_pool_starts_no_refill_and_a_failed_start_is_only_logged() {
    use agentrun_vmm_driver::DriverError;
    assert!(super::refill_started(Ok(())));
    assert!(!super::refill_started(Err(DriverError::unsupported(
        "start_pool_refill",
        "the simulated driver keeps no pool",
    ))));
    assert!(!super::refill_started(Err(DriverError::io(
        "start_pool_refill",
        agentrun_error::Disposition::NotApplied,
        std::io::Error::other("no thread"),
    ))));
}
