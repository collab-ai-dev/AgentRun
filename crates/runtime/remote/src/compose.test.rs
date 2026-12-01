use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use agentrun_origin::{FilesystemConfig, OriginConfig};
use agentrun_ublk::{BlockBacking, DeviceShape};
use parking_lot::Mutex;

use super::{Composition, NoPresentCopies, compose, load_or_mint_identity};
use crate::channel::PeerCheck;
use crate::driver::{DevicePlane, PlaneDevice};
use crate::error::Result;
use crate::records::backing::DeviceRecord;
use crate::settings::ProcessSettings;
use crate::testkit::{content, memory_chain, memory_spec};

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
    fn failed(&self) -> bool {
        false
    }
    fn in_flight(&self) -> u64 {
        0
    }
    fn open_block(&self) -> Result<OwnedFd> {
        Ok(OwnedFd::from(std::fs::File::open(&self.path).unwrap()))
    }
    fn take_down(self: Box<Self>) -> Result<()> {
        Ok(())
    }
    fn leave(self: Box<Self>) {}
}

impl DevicePlane for FilePlane {
    fn mark(&self) -> u64 {
        9
    }
    fn bring_up(
        &self,
        _shape: DeviceShape,
        _size: u64,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        let dev_id = self.next.fetch_add(1, Ordering::Relaxed);
        let path = self.dir.join(format!("ublkb{dev_id}"));
        std::fs::write(&path, b"device").unwrap();
        self.served.lock().push(Arc::from(backing));
        Ok(Box::new(FileDevice { dev_id, path }))
    }
    fn recover(
        &self,
        record: &DeviceRecord,
        backing: Box<dyn BlockBacking>,
    ) -> Result<Box<dyn PlaneDevice>> {
        self.served.lock().push(Arc::from(backing));
        Ok(Box::new(FileDevice {
            dev_id: record.device_id,
            path: self.dir.join(format!("ublkb{}", record.device_id)),
        }))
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
        origin: origin.then(|| {
            OriginConfig::Filesystem(FilesystemConfig {
                id: "drill".into(),
                root: root.join("origin"),
            })
        }),
        node_instance: "node1/1".into(),
        producer: "node1".into(),
        channel: PeerCheck::any(),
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
    assert_eq!(composed.endpoint.len(), 64);
    let parts = &composed.parts;
    assert!(parts.service.origin.is_some(), "the durable origin client");
    assert!(parts.service.publications.is_some(), "publication steps");
    assert!(parts.service.imports.is_some(), "named-peer imports");
    let (_, listener) = parts.provider.as_ref().unwrap();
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
    assert!(parts.service.origin.is_none() && parts.service.publications.is_none());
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
        bucket: "b".into(),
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
    assert_eq!(converted.bucket, "b");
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

#[tokio::test]
async fn no_copy_is_present_to_a_node_that_asks_none() {
    use agentrun_publication::target::CopyRegistry;
    let names = [content(b"a"), content(b"b")];
    let present = NoPresentCopies.present("drill", &names).await.unwrap();
    assert_eq!(present, vec![None, None]);
}
