use agentrun_ublk::BlockFile;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use agentrun_origin::{FilesystemConfig, OriginConfig};
use agentrun_ublk::{BlockBacking, DeviceShape};
use parking_lot::Mutex;

use super::{Composition, compose, load_or_mint_identity};
use crate::channel::PeerCheck;
use crate::driver::{DevicePlane, PlaneDevice, Stands, Unserved};
use crate::error::Result;
use crate::records::backing::DeviceRecord;
use crate::settings::ProcessSettings;
use crate::testkit::{content, copy, memory_chain, memory_spec};

/// A plane whose devices are files; each keeps the backing it serves for the test to read.
#[derive(Default)]
struct FilePlane {
    dir: PathBuf,
    next: AtomicU32,
    served: Arc<Mutex<Vec<Arc<dyn BlockBacking>>>>,
}

impl std::fmt::Debug for FilePlane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilePlane").field("dir", &self.dir).finish()
    }
}

#[derive(Debug)]
struct FileDevice {
    dev_id: u32,
    path: PathBuf,
}

impl PlaneDevice for FileDevice {
    fn dev_id(&self) -> u32 {
        self.dev_id
    }
    fn block_path(&self) -> PathBuf {
        self.path.clone()
    }
    fn failure(&self) -> Option<String> {
        None
    }
    fn open_block(&self) -> Result<BlockFile> {
        Ok(BlockFile::hold(std::fs::File::open(&self.path).unwrap()))
    }
    fn take_down(&self) -> Result<()> {
        Ok(())
    }
    fn leave(&self) {}
}

impl DevicePlane for FilePlane {
    fn bring_up(
        &self,
        _shape: DeviceShape,
        _size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> std::result::Result<Box<dyn PlaneDevice>, Box<Unserved>> {
        let dev_id = self.next.fetch_add(1, Ordering::Relaxed);
        let path = self.dir.join(format!("ublkb{dev_id}"));
        std::fs::write(&path, b"device").unwrap();
        self.served.lock().push(Arc::from(backing));
        Ok(Box::new(FileDevice { dev_id, path }))
    }
    fn stands(&self, _record: &DeviceRecord) -> Stands {
        Stands::No
    }
    fn settled(&self, _record: &DeviceRecord) -> Result<()> {
        Ok(())
    }
    fn recovery(&self) -> agentrun_node_channel::remote::v1::DeviceRecovery {
        agentrun_node_channel::remote::v1::DeviceRecovery::ReattachWorker
    }
}

fn settings(root: &Path) -> ProcessSettings {
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    configuration.node.system_dir = root.join("system");
    configuration.node.run_dir = root.join("run");
    configuration.remote_block.range_provider.bind_addr = "127.0.0.1:0".parse().unwrap();
    ProcessSettings::from_section(&configuration.remote(), 32)
}

fn composition(root: &Path, origin: bool) -> Composition {
    Composition {
        pid: 1,
        start_time: 1,
        hydration_dirs: vec![root.join("data").join("hydrated")],
        artifact_root: root.join("data").join("artifacts"),
        template_dirs: Vec::new(),
        sparse_cache_dir: root.join("system").join("sparse-chunks"),
        origin: origin.then(|| {
            OriginConfig::Filesystem(FilesystemConfig {
                id: "drill".into(),
                root: root.join("origin"),
            })
        }),
        node_instance: "node1/1".into(),
        producer: "node1".into(),
        channel: PeerCheck::any(),
        cell: None,
        device_reads: None,
        background: None,
        left_guests: Arc::default(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_composed_process_serves_a_memory_backing_through_its_device_plane() {
    let dir = tempfile::tempdir().unwrap();
    let settings = settings(dir.path());
    let composition = composition(dir.path(), true);
    let chain = memory_chain(32);
    chain.write_to(&composition.hydration_dirs[0]);
    std::fs::create_dir_all(dir.path().join("dev")).unwrap();
    let plane = FilePlane {
        dir: dir.path().join("dev"),
        ..FilePlane::default()
    };
    let served = Arc::clone(&plane.served);
    let composed = compose(&settings, composition, Some(plane)).await.unwrap();
    assert!(composed.serves_devices);
    assert_eq!(composed.endpoint.as_ref().unwrap().len(), 64);
    let parts = &composed.parts;
    assert!(parts.service.origin.is_some(), "the durable origin client");
    assert!(parts.service.publications.is_some(), "publication steps");
    assert!(parts.service.imports.is_some(), "named-peer imports");
    let listener = parts.provider.as_ref().unwrap().listen().await.unwrap();
    assert!(listener.local_addr().unwrap().ip().is_loopback());
    assert!(parts.members.is_some() && parts.admission.is_some());

    let mut spec = memory_spec(&settings.unit.system_dir, 1, "inc-1");
    spec.manifest = chain.text.clone();
    parts
        .service
        .backings
        .open_memory(&serde_json::to_vec(&spec).unwrap())
        .await
        .unwrap();
    let served = served.lock().first().cloned().unwrap();
    let mut image = vec![0u8; chain.image.len()];
    served.read_at(0, &mut image).unwrap();
    assert_eq!(image, chain.image, "the device serves the chain's pages");
}

/// A key file that does not read, an origin whose directory cannot be made and a publication store
/// whose cannot either: the process is composed all the same, and serves a guest's device.
#[tokio::test(flavor = "multi_thread")]
async fn what_no_guest_s_device_needs_keeps_the_process_from_no_start() {
    let dir = tempfile::tempdir().unwrap();
    let settings = settings(dir.path());
    let mut composition = composition(dir.path(), true);
    let chain = memory_chain(32);
    chain.write_to(&composition.hydration_dirs[0]);
    let in_the_way = dir.path().join("in-the-way");
    std::fs::write(&in_the_way, b"no directory").unwrap();
    composition.artifact_root = in_the_way.join("artifacts");
    composition.origin = Some(OriginConfig::Filesystem(FilesystemConfig {
        id: "drill".into(),
        root: in_the_way.join("origin"),
    }));
    let identity = settings.range_identity.parent().unwrap();
    std::fs::create_dir_all(identity).unwrap();
    std::fs::write(&settings.range_identity, b"torn").unwrap();
    std::fs::create_dir_all(dir.path().join("dev")).unwrap();
    let plane = FilePlane {
        dir: dir.path().join("dev"),
        ..FilePlane::default()
    };
    let composed = compose(&settings, composition, Some(plane)).await.unwrap();
    assert!(composed.endpoint.is_none());
    let parts = &composed.parts;
    assert!(parts.provider.is_none() && parts.members.is_none());
    assert!(parts.service.imports.is_none());
    assert!(parts.service.origin.is_some() && parts.service.publications.is_some());
    let mut spec = memory_spec(&settings.unit.system_dir, 1, "inc-1");
    spec.manifest = chain.text.clone();
    parts
        .service
        .backings
        .open_memory(&serde_json::to_vec(&spec).unwrap())
        .await
        .unwrap();
    // The identity stays as it is: another one would be another node to its peers.
    assert_eq!(std::fs::read(&settings.range_identity).unwrap(), b"torn");
}

/// A port that another program has: no record names the endpoint until it is free, and then the
/// node's peers reach it.
#[tokio::test(flavor = "multi_thread")]
async fn a_peer_endpoint_that_cannot_be_bound_is_bound_later() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = settings(dir.path());
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    settings.provider_bind = taken.local_addr().unwrap();
    let mut composed = compose::<FilePlane>(&settings, composition(dir.path(), false), None)
        .await
        .unwrap();
    let provider = composed.parts.provider.take().unwrap();
    let record = provider.record.clone();
    std::fs::create_dir_all(record.parent().unwrap()).unwrap();
    std::fs::write(&record, b"of the process before").unwrap();
    let refused = provider.listen().await;
    assert!(refused.is_err());
    assert!(!record.exists());
    let stop = tokio_util::sync::CancellationToken::new();
    let serving = tokio::spawn(provider.serve(refused, stop.clone()));
    drop(taken);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !record.exists() {
        assert!(std::time::Instant::now() < until, "it is not bound");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    let written = std::fs::read(&record).unwrap();
    let bound: crate::records::peer::PeerEndpointRecord = serde_json::from_slice(&written).unwrap();
    assert_eq!(bound.bound, settings.provider_bind);
    assert_eq!(Some(bound.endpoint), composed.endpoint);
    tokio::net::TcpStream::connect(bound.bound).await.unwrap();
    stop.cancel();
    serving.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backing_reads_whole_the_objects_a_peer_import_installed_for_the_node() {
    // A handoff's target restores over the objects its hold imported, which the node installs
    // beside the imports root, outside the publication store: no origin holds them.
    let dir = tempfile::tempdir().unwrap();
    let settings = settings(dir.path());
    let composition = composition(dir.path(), false);
    let chain = memory_chain(32);
    chain.write_to(&dir.path().join("data").join("published").join("objects"));
    std::fs::create_dir_all(dir.path().join("dev")).unwrap();
    let plane = FilePlane {
        dir: dir.path().join("dev"),
        ..FilePlane::default()
    };
    let served = Arc::clone(&plane.served);
    let composed = compose(&settings, composition, Some(plane)).await.unwrap();
    let mut spec = memory_spec(&settings.unit.system_dir, 1, "inc-1");
    spec.manifest = chain.text.clone();
    composed
        .parts
        .service
        .backings
        .open_memory(&serde_json::to_vec(&spec).unwrap())
        .await
        .unwrap();
    let served = served.lock().first().cloned().unwrap();
    let mut image = vec![0u8; chain.image.len()];
    served.read_at(0, &mut image).unwrap();
    assert_eq!(
        image, chain.image,
        "the device serves the installed chain's pages"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_plane_or_an_origin_a_backing_open_is_refused_and_nothing_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = settings(dir.path());
    settings.provider_enabled = false;
    let composed = compose::<FilePlane>(&settings, composition(dir.path(), false), None)
        .await
        .unwrap();
    assert!(!composed.serves_devices);
    let parts = &composed.parts;
    assert!(parts.provider.is_none() && parts.members.is_none());
    assert!(parts.service.origin.is_none());
    // The publisher stands all the same: what a handoff encodes for the node's peers needs no
    // origin.
    assert!(parts.service.publications.is_some());
    let spec = memory_spec(&settings.unit.system_dir, 1, "inc-1");
    let refused = parts
        .service
        .backings
        .open_memory(&serde_json::to_vec(&spec).unwrap())
        .await;
    assert!(refused.is_err(), "no device plane: an open is refused");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_allow_list_selects_the_endpoint_authorization() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = settings(dir.path());
    settings.allowed_endpoints = vec!["ab".repeat(32)];
    let composed = compose::<FilePlane>(&settings, composition(dir.path(), false), None)
        .await
        .unwrap();
    assert!(composed.parts.provider.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_process_with_no_plane_refuses_a_backing_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = settings(dir.path());
    settings.provider_enabled = false;
    let composed = compose::<super::NoPlane>(&settings, composition(dir.path(), true), None)
        .await
        .unwrap();
    assert!(!composed.serves_devices);
    assert!(composed.parts.service.origin.is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_composed_engine_runs_the_node_file_s_scheduler_and_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    configuration.node.system_dir = dir.path().join("system");
    configuration.node.run_dir = dir.path().join("run");
    configuration.remote_block.range_provider.bind_addr = "127.0.0.1:0".parse().unwrap();
    configuration.remote.demand_ceiling = 48;
    configuration.remote.background_budget = 24;
    configuration.remote.startup_floor = 6;
    configuration.remote.memory_fill_floor = 5;
    configuration.remote.disk_fill_floor = 3;
    configuration.remote.publish_floor = 2;
    configuration.remote.window_budget_mib = 96;
    let mut settings = ProcessSettings::from_section(&configuration.remote(), 32);
    settings.provider_enabled = false;
    let composed = compose::<super::NoPlane>(&settings, composition(dir.path(), false), None)
        .await
        .unwrap();
    let engine = composed.parts.service.engine.as_ref().unwrap();
    let scheduler = engine.scheduler();
    let rules = scheduler.settings();
    assert_eq!((rules.demand_ceiling, rules.background_budget), (48, 24));
    assert_eq!(scheduler.snapshot().floors, [6, 5, 3, 2]);
    assert_eq!(engine.window_budget().capacity(), 96 << 20);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_engine_the_process_composes_counts_into_the_families_it_serves() {
    use agentrun_remote_reads::{METRICS, ObjectRef, ReadKind, ReadsKind, RequestClass};
    static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();
    for collection in crate::metrics::collections() {
        REGISTRY.register_collection(*collection);
    }
    let dir = tempfile::tempdir().unwrap();
    let mut settings = settings(dir.path());
    settings.provider_enabled = false;
    let composition = composition(dir.path(), true);
    // The node's origin holds an object the process has never read.
    let bytes: Vec<u8> = (0..(1 << 20) + 77).map(|i| (i % 251) as u8).collect();
    let name = content(&bytes);
    super::open_origin(composition.origin.as_ref().unwrap(), 50)
        .unwrap()
        .put(
            &agentrun_origin::PhysicalCopy::new(name, copy()).key(),
            bytes.clone().into(),
        )
        .await
        .unwrap();
    let composed = compose::<super::NoPlane>(&settings, composition, None)
        .await
        .unwrap();
    let broker = composed
        .parts
        .service
        .fills
        .as_ref()
        .unwrap()
        .broker(RequestClass::DiskFill)
        .unwrap();
    let before = METRICS.reads_of(ReadsKind::Fill);
    let object = ObjectRef::new(name, bytes.len() as u64).with_copy(copy());
    let mut back = vec![0u8; bytes.len()];
    broker
        .read(&object, 0, &mut back, ReadKind::Fill)
        .await
        .unwrap();
    assert_eq!(back, bytes, "the read answers the origin's object");
    let own = broker.stats();
    assert_eq!(own.fetched_bytes, bytes.len() as u64);
    assert!(own.source_attempts >= 1);
    // The composed engine's brokers count into the process's families (other tests count there
    // too, so each grows by at least this broker's counts)...
    let after = METRICS.reads_of(ReadsKind::Fill);
    assert!(after.fetched_bytes - before.fetched_bytes >= own.fetched_bytes);
    assert!(after.source_attempts - before.source_attempts >= own.source_attempts);
    // ...and those are the families the process serves.
    let text = agentrun_metrics::TextEncoder::encode_to_string(&REGISTRY);
    let served = |series: &str| -> u64 {
        text.lines()
            .find_map(|line| line.strip_prefix(series)?.strip_prefix(' ')?.parse().ok())
            .unwrap_or_else(|| panic!("{series} is not served: {text}"))
    };
    assert!(served("agentrun_remote_fetched_bytes_total{kind=\"fill\"}") >= after.fetched_bytes);
    assert!(
        served("agentrun_remote_source_attempts_total{kind=\"fill\"}") >= after.source_attempts
    );
}

#[test]
fn the_node_file_s_origin_is_the_client_s() {
    use agentrun_node_config as config;
    let fs = config::Origin::Filesystem {
        id: "drill".into(),
        root: "/srv/origin".into(),
    };
    assert_eq!(
        super::origin_config(&fs),
        OriginConfig::Filesystem(FilesystemConfig {
            id: "drill".into(),
            root: "/srv/origin".into(),
        })
    );
    let s3 = config::Origin::S3(config::S3Origin {
        id: "cell".into(),
        endpoint: "https://s3.example.net".into(),
        region: "eu".into(),
        bucket: "bkt".into(),
        prefix: String::new(),
        addressing: config::Addressing::VirtualHost,
        credentials: config::Credentials::Environment {},
        conditional_create: None,
        part_bytes: 0,
        max_concurrent_parts: 8,
        request_timeout_secs: 0,
    });
    let OriginConfig::S3(converted) = super::origin_config(&s3) else {
        panic!("an S3 origin stays one");
    };
    assert_eq!(converted.id, "cell");
    assert_eq!(converted.bucket, "bkt");
    assert_eq!(
        converted.addressing,
        agentrun_origin::Addressing::VirtualHost
    );
    assert_eq!(converted.max_concurrent_parts, 8);
    assert!(OriginConfig::S3(converted).validate().is_ok());
}

#[test]
fn the_range_identity_is_minted_once_and_loaded_after() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("keys").join("range-identity.key");
    let minted = load_or_mint_identity(&path).unwrap();
    let again = load_or_mint_identity(&path).unwrap();
    assert_eq!(minted.public_key(), again.public_key());
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    std::fs::write(&path, b"short").unwrap();
    assert!(
        load_or_mint_identity(&path).is_err(),
        "a bad file is refused"
    );
}

/// The provider of a composed process, serving; and a consumer it admits.
struct Serving {
    client: Arc<crate::peer::PeerClient>,
    peer: agentrun_remote_reads::PeerEndpoint,
    stop: tokio_util::sync::CancellationToken,
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// The stores of a composed node, each in turn: where it publishes, and where it installs what it
/// imported from a peer.
fn stores(root: &Path) -> [PathBuf; 2] {
    let [published, installed] = ["data/artifacts", "data"];
    [published, installed].map(|dir| root.join(dir).join(super::PUBLISHED_DIR))
}

async fn serving(root: &Path) -> Serving {
    use crate::peer::{ClientSettings, PeerClient, RangeIdentity};
    let consumer = RangeIdentity::from_secret(&[7; 32]).unwrap();
    let mut settings = settings(root);
    settings.allowed_endpoints = vec![consumer.endpoint_id()];
    let mut composed = compose::<FilePlane>(&settings, composition(root, true), None)
        .await
        .unwrap();
    let provider = composed.parts.provider.take().unwrap();
    let listener = provider.listen().await.unwrap();
    let server = provider.server;
    let address = listener.local_addr().unwrap();
    let stop = tokio_util::sync::CancellationToken::new();
    let server_id = composed.endpoint.take().unwrap();
    tokio::spawn(server.serve(listener, stop.clone()));
    let peer =
        agentrun_remote_reads::PeerEndpoint::parse(server_id.as_str(), "node1/1", vec![address])
            .unwrap();
    Serving {
        client: PeerClient::new(consumer, "node2/1".into(), ClientSettings::default()),
        peer,
        stop,
    }
}

fn soon() -> tokio::time::Instant {
    tokio::time::Instant::now() + std::time::Duration::from_secs(10)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_provider_serves_the_objects_and_chain_documents_the_node_published_or_imported() {
    use crate::peer::PeerFailure;
    use crate::peer::wire::{DocumentRead, RangePriority, RangeRead, version};
    let dir = tempfile::tempdir().unwrap();
    let serving = serving(dir.path()).await;
    let digest_of = |name: agentrun_artifact_format::ObjectName| {
        let agentrun_artifact_format::ObjectName::Content(digest) = name else {
            unreachable!()
        };
        digest.as_bytes().to_vec()
    };
    let read = |name| DocumentRead {
        version: version(),
        request_id: crate::peer::PeerClient::request_id(),
        digest: digest_of(name),
        ends: Some(serving.client.ends(&serving.peer)),
        maximum_bytes: 1 << 20,
    };
    for store in stores(dir.path()) {
        let store = agentrun_publication::store::PublicationStore::open(&store).unwrap();
        let document = format!(r#"{{"kept at":"{}"}}"#, store.root().display());
        let name = content(document.as_bytes());
        std::fs::write(store.object_path(&name), &document).unwrap();
        let served = serving
            .client
            .document(&serving.peer, read(name), soon())
            .await
            .unwrap();
        assert_eq!(served.as_ref(), document.as_bytes());
        let size = document.len() as u64;
        let range = RangeRead {
            version: version(),
            request_id: crate::peer::PeerClient::request_id(),
            artifact_id: String::new(),
            manifest_digest: vec![0; 32],
            blob: "memory".into(),
            object: name.to_string(),
            object_size: size,
            first_chunk: 0,
            chunk_count: 1,
            offset: 0,
            length: size,
            tenant_id: "t0a1b2c3".into(),
            ends: Some(serving.client.ends(&serving.peer)),
            max_returned_bytes: size,
            deadline_ms: 2_000,
            priority: RangePriority::Foreground as i32,
        };
        let served = serving
            .client
            .range(&serving.peer, range, soon())
            .await
            .unwrap();
        assert_eq!(served.as_ref(), document.as_bytes());
    }
    let absent = serving
        .client
        .document(
            &serving.peer,
            read(content(b"a document no store holds")),
            soon(),
        )
        .await;
    assert!(matches!(absent, Err(PeerFailure::NotHeld)), "{absent:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_provider_serves_the_roots_the_node_published_or_imported() {
    use crate::peer::PeerFailure;
    use crate::peer::wire::{RootRead, version};
    use agentrun_artifact_format::{PublicationRoot, root_name};
    let dir = tempfile::tempdir().unwrap();
    let serving = serving(dir.path()).await;
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../fixtures/vectors/artifacts/root.valid.bin"),
    )
    .unwrap();
    let decoded = PublicationRoot::decode(&bytes).unwrap();
    let artifact = decoded.root().artifact_id;
    let manifest = agentrun_identity::ContentDigest::of_bytes(decoded.root().manifest.bytes());
    let read = |root: agentrun_identity::ObjectDigest| RootRead {
        version: version(),
        request_id: crate::peer::PeerClient::request_id(),
        artifact_id: artifact.to_string(),
        manifest_digest: manifest.as_bytes().to_vec(),
        root_digest: root.as_bytes().to_vec(),
        tenant_id: artifact.tenant().to_string(),
        ends: Some(serving.client.ends(&serving.peer)),
        operation_id: Vec::new(),
        maximum_bytes: 4 << 20,
    };
    let digest = root_name(&bytes);
    let before = serving
        .client
        .root(&serving.peer, read(digest), soon())
        .await;
    assert!(
        matches!(before, Err(PeerFailure::NotHeld)),
        "a root the node does not keep is absent: {before:?}"
    );
    for store in stores(dir.path()) {
        let store = agentrun_publication::store::PublicationStore::open(&store).unwrap();
        assert_eq!(store.keep_root(&artifact, &bytes).unwrap(), digest);
        let served = serving
            .client
            .root(&serving.peer, read(digest), soon())
            .await
            .unwrap();
        assert_eq!(served.as_ref(), bytes.as_slice());
        std::fs::remove_file(store.root_path(&digest)).unwrap();
    }
}
