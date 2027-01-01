//! The node's side of the remote channel against a real remote process composed as the daemon
//! composes it, over a filesystem origin that holds a published memory chain and disk chain.
//!
//! - Every host: the control process stores an object in the origin and reads it back, fills a
//!   memory chain's objects into the hydration store, flattens the chain from there into a file
//!   that equals the image, lists the backings and releases the stock.
//! - Linux as root, with the ublk driver: a cold restore's backings. The root's device reads as
//!   the published disk, and a writer laid over its descriptor reads the same through the local
//!   COW engine; the memory device reads as the guest's memory image; each close takes its
//!   device away.
//! - There too: a start over a served root, as the node lays it out, without a guest.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use agentrun_artifact_format::{
    BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, ObjectName, Region,
    RootRole, VmmIdentity,
};
use agentrun_identity::{ArtifactId, CopyId, ObjectDigest, SandboxId, TenantId, Uuid};
use agentrun_layer_codec::{LayerEncoder, OpenLayer};
use agentrun_node::subsystems::{FillTarget, RemoteChannel};
use agentrun_node_channel::records::backing::Grant;
use agentrun_node_channel::records::jobs::{
    Fate, FlattenEnd, FlattenJob, HydrationJob, JobKind, JobObject,
};
use agentrun_node_config::NodeConfiguration;
use agentrun_publication::memory::{EncodedMemory, SeedInput, encode_seed};
use agentrun_publication::store::PublicationStore;
use agentrun_remote::channel::PeerCheck;
use agentrun_remote::compose::{NoPlane, compose};
use agentrun_remote::process::{RemoteProcess, bind_socket};

/// Pages of the guest's memory.
const PAGES: u64 = 256;
/// The disk's size.
const DISK: u64 = 4 << 20;

fn tenant() -> TenantId {
    TenantId::parse("t0a1b2c3").unwrap()
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn node_file(root: &Path) -> String {
    node_file_of(root, "node1", true)
}

/// A node file over `root` for node `node`, its peer endpoint on loopback, with a filesystem
/// origin where `origin`.
fn node_file_of(root: &Path, node: &str, origin: bool) -> String {
    let origin = if origin {
        format!(
            "\n[artifact_storage.origin]\nkind = \"filesystem\"\nid = \"drill\"\nroot = \"{}/origin\"\n",
            root.display()
        )
    } else {
        String::new()
    };
    format!(
        r#"
[node]
node_id = "{node}"
system_dir = "{root}/system"
run_dir = "{root}/run"
stop_drain_secs = 1

[api]
listen = "127.0.0.1:0"

[vmm]
backend = "simulated"

[auth]
ticket_seed_file = "{root}/ticket.seed"
ticket_kid = "k1"
ticket_keys = [{{ kid = "k1", public_key_file = "{root}/ticket-k1.pub" }}]

[network.ingress]
listen = "127.0.0.1:0"
forwarded_metadata_key_file = "{root}/forwarding.key"

[remote_block.range_provider]
bind_addr = "127.0.0.1:0"

[artifact_storage]
root = "{root}/artifacts"
{origin}"#,
        root = root.display()
    )
}

/// The guest's memory: each page a pattern of its index, every fifth page zero.
fn image() -> Vec<u8> {
    let mut image = vec![0u8; (PAGES * 4096) as usize];
    for page in 0..PAGES {
        if page % 5 == 0 {
            continue;
        }
        let at = (page * 4096) as usize;
        for (i, byte) in image[at..at + 4096].iter_mut().enumerate() {
            *byte = ((page as usize * 31 + i) % 251) as u8;
        }
    }
    image
}

/// What the origin holds: a published memory chain and a disk chain, every object a physical
/// copy of its own.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct Published {
    image: Vec<u8>,
    memory: EncodedMemory,
    disk_document: Vec<u8>,
    disk: Vec<u8>,
    grants: Vec<Grant>,
}

impl Published {
    fn grant(&self, name: &ObjectName) -> CopyId {
        let blob = name.to_string();
        self.grants
            .iter()
            .find(|grant| grant.blob == blob)
            .unwrap()
            .copy
    }
}

fn place(origin: &Path, grants: &mut Vec<Grant>, name: ObjectName, bytes: &[u8]) {
    let copy = CopyId::from_uuid(Uuid::now_v7());
    let objects = origin.join("objects");
    std::fs::create_dir_all(&objects).unwrap();
    std::fs::write(objects.join(format!("{name}.{copy}")), bytes).unwrap();
    grants.push(Grant {
        blob: name.to_string(),
        copy,
    });
}

fn publish(root: &Path) -> Published {
    let origin = root.join("origin");
    let scratch = root.join("encode");
    std::fs::create_dir_all(&scratch).unwrap();
    let image = image();
    let image_path = scratch.join("memory.bin");
    let state_path = scratch.join("vmstate.bin");
    std::fs::write(&image_path, &image).unwrap();
    std::fs::write(&state_path, b"the VMM's state").unwrap();
    let store = PublicationStore::open(&scratch.join("store")).unwrap();
    let artifact = ArtifactId::new_v7(false, tenant());
    let memory = encode_seed(
        &store,
        &SeedInput {
            image: &image_path,
            state: &state_path,
            regions: &[Region {
                guest_base: 0,
                len: PAGES * 4096,
            }],
            vmm: VmmIdentity {
                backend: "firecracker".to_owned(),
                snapshot_format: "firecracker-14".to_owned(),
                cpu_template: "T2".to_owned(),
            },
            compression: agentrun_publication::Compression::Zstd(1),
            subject: artifact,
            producer: "agentrun-test 1",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    let mut grants = Vec::new();
    for object in memory
        .objects
        .iter()
        .chain(std::iter::once(&memory.document_object))
    {
        let bytes = std::fs::read(store.object_path(&object.name)).unwrap();
        place(&origin, &mut grants, object.name, &bytes);
    }

    // The disk: a lower layer and an upper one over it.
    let mut disk = vec![0u8; DISK as usize];
    let mut lower = LayerEncoder::new(Vec::new(), DISK).unwrap();
    let ones = vec![0x11u8; 64 << 10];
    lower.data(0, &ones).unwrap();
    disk[..ones.len()].copy_from_slice(&ones);
    let twos = vec![0x22u8; 3_584];
    lower.data((1 << 20) + 512, &twos).unwrap();
    disk[(1 << 20) + 512..(1 << 20) + 512 + twos.len()].copy_from_slice(&twos);
    let lower = lower.finish().unwrap().0;
    let mut upper = LayerEncoder::new(Vec::new(), DISK).unwrap();
    let threes = vec![0x33u8; 4_096];
    upper.data(8_192, &threes).unwrap();
    disk[8_192..8_192 + 4_096].copy_from_slice(&threes);
    upper.zero(32 << 10, 4_096).unwrap();
    disk[32 << 10..(32 << 10) + 4_096].fill(0);
    let upper = upper.finish().unwrap().0;
    let mut lowers = Vec::new();
    for bytes in [&lower, &upper] {
        let name = ObjectName::Content(ObjectDigest::of_bytes(bytes));
        place(&origin, &mut grants, name, bytes);
        let open = OpenLayer::open(bytes.clone()).unwrap();
        lowers.push(DiskLayer {
            media_type: "application/vnd.oci.image.layer.v1.tar".to_owned(),
            name,
            encoded_size: bytes.len() as u64,
            payload: Extent {
                offset: 0,
                length: bytes.len() as u64,
            },
            layer_size: bytes.len() as u64,
            index: open.lsmt().index(),
            index_entries: open.lsmt().index_entries(),
        });
    }
    let document = DiskChainDocument {
        minimum_reader_major: 2,
        subject: ObjectDigest::of_bytes(b"image"),
        logical_block_size: 4_096,
        virtual_size: DISK,
        filesystem: FilesystemProfile::Ext4 {
            block_size: 4_096,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        },
        root: RootRole::Disk,
        bootstrap: vec![BootstrapExtent {
            object: lowers[0].name,
            extent: Extent {
                offset: 0,
                length: 4,
            },
            bytes: None,
        }],
        lowers,
        writable_upper_alignment: 4_096,
        max_layer_depth: 16,
        producer: "agentrun test".to_owned(),
        prefetch: Vec::new(),
    }
    .freeze()
    .unwrap()
    .bytes()
    .to_vec();
    Published {
        image,
        memory,
        disk_document: document,
        disk,
        grants,
    }
}

/// A remote process composed as the daemon composes it, over `plane`, serving in a runtime of
/// its own.
struct Running {
    runtime: tokio::runtime::Runtime,
    process: Option<RemoteProcess>,
    channel: RemoteChannel,
    configuration: NodeConfiguration,
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(process) = self.process.take() {
            self.runtime.block_on(process.stop());
        }
    }
}

fn start<P: agentrun_remote::driver::DevicePlane + 'static>(
    root: &Path,
    plane: Option<P>,
) -> Running {
    start_as(root, plane, &node_file(root))
}

fn start_as<P: agentrun_remote::driver::DevicePlane + 'static>(
    root: &Path,
    plane: Option<P>,
    file: &str,
) -> Running {
    for dir in ["system", "run", "artifacts", "origin"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let configuration = NodeConfiguration::parse(file).unwrap();
    let settings = agentrun_daemon::remote::settings(&configuration);
    let uid = rustix::process::getuid().as_raw();
    let pid = i32::try_from(std::process::id()).unwrap();
    let composition = agentrun_daemon::remote::composition(
        &configuration,
        &settings,
        pid,
        1,
        PeerCheck::only(uid),
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let process = runtime.block_on(async {
        let composed = compose(&settings, composition, plane).await.unwrap();
        let listener = bind_socket(&settings.unit.socket()).unwrap();
        RemoteProcess::start(composed.parts, listener, |_| {})
            .await
            .unwrap()
    });
    Running {
        runtime,
        process: Some(process),
        channel: RemoteChannel::new(settings.unit.socket()),
        configuration,
    }
}

fn short_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("rr")
        .tempdir_in("/tmp")
        .unwrap()
}

fn deadline() -> u64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    u64::try_from(now).unwrap() + 60_000
}

#[test]
fn the_node_stores_fills_and_flattens_through_the_remote_process() {
    let dir = short_dir();
    let root = dir.path();
    let published = publish(root);
    let running = start::<NoPlane>(root, None);
    let channel = &running.channel;
    let status = channel.hello().unwrap();
    assert!(status.devices.is_none(), "no plane presents no device");

    // Store: the control process's bytes land in the origin and read back whole.
    let note = b"a document the control process holds".to_vec();
    let digest = ObjectDigest::of_bytes(&note).to_string();
    let key = format!("objects/{digest}.{}", CopyId::from_uuid(Uuid::now_v7()));
    let stored = channel
        .store_bytes(
            &key,
            note.clone(),
            &digest,
            std::time::Duration::from_secs(30),
        )
        .unwrap();
    assert_eq!(stored.objects, 1);
    assert_eq!(channel.fetch_document(&key, deadline()).unwrap(), note);

    // Fill: every object of the memory chain into the hydration store.
    let objects: Vec<JobObject> = published
        .memory
        .objects
        .iter()
        .map(|object| JobObject {
            source: published.memory.identity().to_string(),
            name: object.name,
            copy: published.grant(&object.name),
            size: object.size,
            extents: Vec::new(),
        })
        .collect();
    assert!(!objects.is_empty());
    let filled = channel
        .fill(
            &HydrationJob {
                version: Default::default(),
                key: "memory-fill".to_owned(),
                kind: JobKind::Memory,
                tenant_id: tenant(),
                artifact: None,
                objects: objects.clone(),
                hot: None,
            },
            FillTarget::Hydration,
        )
        .unwrap();
    assert_eq!(filled.objects.len(), objects.len());
    for fate in &filled.objects {
        assert!(
            matches!(fate.fate, Fate::Filled | Fate::Held),
            "{:?}",
            fate.fate
        );
    }

    // Flatten: the chain, read from the hydration store alone, decodes to the image.
    let hydrated = agentrun_daemon::remote::hydration_dirs(
        &running.configuration,
        &agentrun_daemon::remote::settings(&running.configuration),
    );
    let output = root.join("flat").join("memory.img");
    std::fs::create_dir_all(output.parent().unwrap()).unwrap();
    let flattened = channel
        .flatten(&FlattenJob {
            version: Default::default(),
            key: "memory-flatten".to_owned(),
            manifest: String::from_utf8(published.memory.document.bytes().to_vec()).unwrap(),
            source: published.memory.identity().to_string(),
            tenant_id: tenant(),
            grants: published.grants.clone(),
            roots: hydrated,
            chunks: false,
            output: output.clone(),
            onto: None,
            keep_writable: false,
            into: None,
        })
        .unwrap();
    assert!(
        matches!(flattened.end, FlattenEnd::Flattened { .. }),
        "{:?}",
        flattened.end
    );
    assert!(std::fs::read(&output).unwrap() == published.image);

    // Nothing is served, and no stock is kept.
    assert!(channel.list().unwrap().is_empty());
    assert_eq!(channel.release_stock().unwrap(), 0);
}

/// The ublk plane of this host, where the driver opens and offers user copy; none otherwise.
#[cfg(target_os = "linux")]
fn ublk_plane(
    root: &Path,
) -> Option<agentrun_remote::driver::stocked::StockedPlane<agentrun_remote::driver::ublk::UblkPlane>>
{
    use agentrun_remote::driver::stock::{PASS_YIELD, PlaneStock, STOCK_DIR, StockSettings};
    use agentrun_remote::driver::stocked::StockedPlane;
    use agentrun_ublk::ControlCommands;
    if std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/ublk-control")
        .is_err()
    {
        eprintln!("skipped: /dev/ublk-control does not open (the ublk driver and root are needed)");
        return None;
    }
    let features = agentrun_ublk::ControlThread::spawn(None)
        .unwrap()
        .features()
        .unwrap();
    let user_copy = features & agentrun_ublk_sys::abi::UBLK_F_USER_COPY != 0;
    if !user_copy {
        eprintln!("skipped: the ublk driver offers no user copy");
        return None;
    }
    let caps = agentrun_ublk::DeviceCapabilities {
        features,
        worker_recovery: false,
        user_copy,
        update_size: false,
        cachestat: false,
    };
    std::fs::create_dir_all(root.join("marks")).unwrap();
    let marks = root.join("marks");
    let plane = agentrun_remote::driver::ublk::UblkPlane::start(2, 4, None, caps, &marks).unwrap();
    let plane = std::sync::Arc::new(plane);
    // Nothing is kept ready: each start adds its own device.
    let shape = agentrun_ublk::DeviceShape::DEFAULT;
    let settings = StockSettings {
        policy: agentrun_ublk::StockPolicy {
            high_watermark: 0,
            ..agentrun_ublk::StockPolicy::default()
        },
        memory: shape,
        memory_floor: 0,
        disk: shape,
        disk_floor: 0,
        max_shapes: 4,
        pass_yield: PASS_YIELD,
        records: root.join("system").join(STOCK_DIR),
    };
    let stock = PlaneStock::open(plane.stock_parts(&root.join("run")), settings);
    Some(StockedPlane::new(plane, stock, None))
}

/// A cold restore's backings over real ublk devices: the root reads as the published disk,
/// directly and through a writer over its descriptor; the memory device reads as the image.
/// Linux: ublk and the block ioctls; root: the ublk control device.
#[cfg(target_os = "linux")]
#[test]
fn a_cold_restore_stands_on_the_remote_process_devices() {
    use std::io::Read;
    use std::path::PathBuf;

    use agentrun_node::subsystems::{RemoteBackings, ServedBackings};
    use agentrun_node_channel::records::RecordVersion;
    use agentrun_node_channel::records::backing::{
        MemoryBackingSpec, MemoryDeviceSpec, Playback, RootfsBackingSpec,
    };

    let dir = short_dir();
    let root = dir.path();
    let Some(plane) = ublk_plane(root) else {
        return;
    };
    let published = publish(root);
    let running = start(root, Some(plane));
    let status = running.channel.hello().unwrap();
    assert!(status.devices.is_some(), "the plane presents devices");
    let system = root.join("system");
    let backings = RemoteBackings::new(running.channel.clone(), &system, "control-1");
    assert!(backings.serves());
    let source = published.memory.identity().to_string();

    // The root: its device reads as the disk.
    let served = backings
        .open_root(RootfsBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox: sandbox(),
            execution: 1,
            incarnation: String::new(),
            manifest: String::from_utf8(published.disk_document.clone()).unwrap(),
            source: source.clone(),
            tenant_id: tenant(),
            artifact: None,
            grants: published.grants.clone(),
            owner_path: PathBuf::new(),
            lowers: Vec::new(),
            image_reads: None,
            held_base: None,
            device_root: None,
        })
        .unwrap();
    assert_eq!(served.device.size, DISK);
    let mut read = Vec::new();
    std::fs::File::open(&served.node)
        .unwrap()
        .read_to_end(&mut read)
        .unwrap();
    assert!(read == published.disk, "the served disk reads as the chain");

    // A writer over the device's descriptor reads the same, and takes writes of its own.
    let vm_dir = root.join("vm");
    std::fs::create_dir_all(&vm_dir).unwrap();
    let vm = agentrun_chains::VmDir::at(&vm_dir);
    let base = agentrun_chains::bind_device(
        &vm,
        1,
        &served.node,
        agentrun_chains::ExpectedDevice {
            device_number: served.device.device_number,
            size: served.device.size,
            disk_sequence: served.device.disk_sequence,
        },
        *ObjectDigest::of_bytes(&published.disk_document).as_bytes(),
    )
    .unwrap();
    let writer = agentrun_chains::cut::Drive::new(vm.clone(), 1, &vm.file("d1"))
        .create(
            agentrun_chains::BaseSource::Device(&base),
            DISK,
            agentrun_chains::WriterOptions::default(),
        )
        .unwrap();
    let mut engine = agentrun_cow::engine::CowEngine::open(
        &writer.path,
        agentrun_cow::engine::EngineOptions::default(),
    )
    .unwrap();
    let mut through = vec![0u8; DISK as usize];
    engine.read(0, &mut through).unwrap();
    assert!(
        through == published.disk,
        "the writer reads the device below it"
    );
    engine.write(0, &[0x77u8; 4096]).unwrap();
    let mut first = vec![0u8; 4096];
    engine.read(0, &mut first).unwrap();
    assert_eq!(first, vec![0x77u8; 4096]);
    drop(engine);

    // The memory: the device reads as the guest's image.
    let memory_spec = MemoryBackingSpec {
        version: RecordVersion::CURRENT,
        read_admission: None,
        sandbox: sandbox(),
        execution: 1,
        incarnation: String::new(),
        manifest: String::from_utf8(published.memory.document.bytes().to_vec()).unwrap(),
        source,
        tenant_id: tenant(),
        artifact: None,
        grants: published.grants.clone(),
        listener_path: PathBuf::new(),
        state_dir: PathBuf::new(),
        prefetch_pages: 0,
        fault_deadline_ms: 30_000,
        take_over: None,
        device: Some(MemoryDeviceSpec {
            queues: 2,
            queue_depth: 64,
            max_io_bytes: 256 << 10,
            part: None,
            base: None,
        }),
        playback: Playback::Off,
        playback_install: None,
        playback_budget_pages: 0,
        first_reads: Vec::new(),
    };
    let memory = backings.open_memory(memory_spec.clone()).unwrap();
    let mut pages = Vec::new();
    std::fs::File::open(&memory.node)
        .unwrap()
        .read_to_end(&mut pages)
        .unwrap();
    assert!(
        pages == published.image,
        "the memory device reads as the image"
    );
    // A second restore of the same generations joins the device: one device, two members.
    let second = backings
        .open_memory(MemoryBackingSpec {
            sandbox: SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-a1b2c3d4").unwrap(),
            ..memory_spec.clone()
        })
        .unwrap();
    assert_eq!(
        second.node, memory.node,
        "the second start joins the first's device"
    );
    backings
        .close(
            agentrun_node::subsystems::BackingKind::Memory,
            SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-a1b2c3d4").unwrap(),
            1,
            Some(second.backing),
        )
        .unwrap();
    let mut again = Vec::new();
    std::fs::File::open(&memory.node)
        .unwrap()
        .read_to_end(&mut again)
        .unwrap();
    assert!(
        again == published.image,
        "the founder's device serves on after a member leaves"
    );
    let listed = running.channel.list().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|backing| !backing.ended));
    assert!(!served.hold.ended() && !memory.hold.ended());

    // Each close takes its backing away; the keeper's list then holds nothing.
    backings
        .close(
            agentrun_node::subsystems::BackingKind::Memory,
            sandbox(),
            1,
            Some(memory.backing),
        )
        .unwrap();
    backings
        .close(
            agentrun_node::subsystems::BackingKind::Rootfs,
            sandbox(),
            1,
            Some(served.backing),
        )
        .unwrap();
    assert!(running.channel.list().unwrap().is_empty());
    assert!(served.hold.ended() && memory.hold.ended());
}

/// Two starts on a node that holds none of the template: the layout opens the root's device and
/// puts the guest's writer on it. What the VMM would open reads as the published disk and takes
/// writes, a second start reads none of them, and the device goes with the run's VMM, or with a
/// start that ends before it has one. No guest runs here.
/// Linux: ublk and the block ioctls; root: the ublk control device.
#[cfg(target_os = "linux")]
#[test]
fn a_start_stands_on_a_served_root_and_gives_it_back() {
    use std::path::PathBuf;
    use std::sync::Arc;

    use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration};
    use agentrun_node::subsystems::{
        LocalAssembly, LocalSettings, RemoteBackings, ServedChain, ServedClosure, ServedDisk,
        StartAssembly,
    };
    use agentrun_vmm_ir::{Root, RootBacking, VmSpec};

    let dir = short_dir();
    let root = dir.path();
    let Some(plane) = ublk_plane(root) else {
        return;
    };
    let published = publish(root);
    let running = start(root, Some(plane));
    let backings = RemoteBackings::new(running.channel.clone(), &root.join("system"), "control-1");
    let assembly = LocalAssembly::open(LocalSettings::new(
        root.join("data"),
        root.join("templates"),
        "memory.bin",
    ))
    .unwrap()
    .with_backings(Arc::new(backings));
    let closure = ServedClosure {
        source: ObjectDigest::of_bytes(&published.disk_document).to_string(),
        artifact: None,
        grants: published.grants.clone(),
        memory: None,
        disks: vec![ServedDisk {
            drive: 0,
            chain: ServedChain {
                manifest: String::from_utf8(published.disk_document.clone()).unwrap(),
                document: ObjectDigest::of_bytes(&published.disk_document),
            },
        }],
        images: Vec::new(),
        image_reads: None,
    };
    let mut spec = agentrun_vmm_ir::test_support::linux_spec("/template").unwrap();
    let Root::Block {
        backing: RootBacking::LocalChain { size_bytes, .. },
        ..
    } = &mut spec.root
    else {
        panic!("the template's root is no chain");
    };
    *size_bytes = DISK;
    let writer_of = |spec: &VmSpec| -> PathBuf {
        match &spec.root {
            Root::Block {
                backing: RootBacking::LocalChain { writer, .. },
                ..
            } => writer.as_path().to_path_buf(),
            other => panic!("the run's root is no chain: {other:?}"),
        }
    };

    for generation in [1, 2] {
        let execution = ExecutionGeneration(generation);
        let laid = assembly
            .lay_out_served_boot(sandbox(), execution, &closure, spec.clone(), None)
            .unwrap();
        assert_eq!(running.channel.list().unwrap().len(), 1, "one root backing");
        let writer = writer_of(&laid);
        let mut engine = agentrun_cow::engine::CowEngine::open(
            &writer,
            agentrun_cow::engine::EngineOptions::default(),
        )
        .unwrap();
        let mut read = vec![0u8; DISK as usize];
        engine.read(0, &mut read).unwrap();
        assert!(read == published.disk, "start {generation} reads the disk");
        engine.write(4_096, &[0x77u8; 4_096]).unwrap();
        let mut written = vec![0u8; 4_096];
        engine.read(4_096, &mut written).unwrap();
        assert_eq!(written, vec![0x77u8; 4_096]);
        drop(engine);
        if generation == 1 {
            let vmm = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
            assembly.launched(sandbox(), execution, vmm);
            assembly.release(sandbox(), vmm).unwrap();
        } else {
            assembly.unwind(sandbox(), execution).unwrap();
        }
        assert!(!assembly.owes_closes(), "the close of start {generation}");
        assert!(
            running.channel.list().unwrap().is_empty(),
            "the device of start {generation} is given back"
        );
        assert!(!writer.exists(), "start {generation} leaves no disk");
    }
}

/// The lines the process logs, kept for the tests that read them.
#[cfg(target_os = "linux")]
#[derive(Clone, Default)]
struct Logged(std::sync::Arc<parking_lot::Mutex<Vec<u8>>>);

#[cfg(target_os = "linux")]
impl std::io::Write for Logged {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(target_os = "linux")]
impl Logged {
    /// Keeps every line logged at `info` or above from now; none where another test already
    /// keeps them.
    fn keep() -> Option<Self> {
        let logged = Logged::default();
        let kept = logged.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_writer(move || kept.clone())
            .finish();
        tracing::subscriber::set_global_default(subscriber)
            .ok()
            .map(|()| logged)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock()).into_owned()
    }
}

/// A restore on a node that holds none of the memory and knows no peer: every byte its memory
/// device serves, the playback's warms and the guest's reads that wait alike, is read from the
/// durable origin under the copy its grant names, and the prefault ends.
/// Linux: ublk; root: the ublk control device.
#[cfg(target_os = "linux")]
#[test]
fn a_memory_device_reads_from_the_origin_alone() {
    use std::io::Read;
    use std::path::PathBuf;

    use agentrun_node::subsystems::{RemoteBackings, ServedBackings};
    use agentrun_node_channel::records::RecordVersion;
    use agentrun_node_channel::records::backing::{MemoryBackingSpec, MemoryDeviceSpec, Playback};

    let dir = short_dir();
    let root = dir.path();
    let Some(plane) = ublk_plane(root) else {
        return;
    };
    let logged = Logged::keep();
    let published = publish(root);
    let running = start(root, Some(plane));
    let backings = RemoteBackings::new(running.channel.clone(), &root.join("system"), "control-1");
    let memory = backings
        .open_memory(MemoryBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox: sandbox(),
            execution: 1,
            incarnation: String::new(),
            manifest: String::from_utf8(published.memory.document.bytes().to_vec()).unwrap(),
            source: published.memory.identity().to_string(),
            tenant_id: tenant(),
            artifact: None,
            grants: published.grants.clone(),
            listener_path: PathBuf::new(),
            state_dir: PathBuf::new(),
            prefetch_pages: 0,
            fault_deadline_ms: 30_000,
            take_over: None,
            device: Some(MemoryDeviceSpec {
                queues: 1,
                queue_depth: 64,
                max_io_bytes: 256 << 10,
                part: None,
                base: None,
            }),
            playback: Playback::NewestGeneration,
            playback_install: None,
            playback_budget_pages: PAGES,
            first_reads: Vec::new(),
        })
        .unwrap();
    let mut pages = Vec::new();
    std::fs::File::open(&memory.node)
        .unwrap()
        .read_to_end(&mut pages)
        .unwrap();
    assert!(
        pages == published.image,
        "the memory device reads as the image from the origin alone"
    );
    if let Some(logged) = logged {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let text = logged.text();
            assert!(
                !text.contains("prefault stopped"),
                "the prefault stopped: {text}"
            );
            assert!(
                !text.contains("has no known copy on the origin"),
                "a read named no copy: {text}"
            );
            if text.contains("a memory device's prefault ended") {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the prefault never ended: {text}"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    backings
        .close(
            agentrun_node::subsystems::BackingKind::Memory,
            sandbox(),
            1,
            Some(memory.backing),
        )
        .unwrap();
}

/// A third node restores memory it does not hold, naming the node that holds it: it reads every
/// page from that holder from its first read, with no origin at all.
/// Linux: ublk; root: the ublk control device.
#[cfg(target_os = "linux")]
#[test]
fn a_restore_reads_its_memory_from_the_holder_it_was_told() {
    use std::io::Read;
    use std::path::PathBuf;

    use agentrun_node::subsystems::{PeerSeed, RemoteBackings, SeedPeer, ServedBackings};
    use agentrun_node_channel::records::RecordVersion;
    use agentrun_node_channel::records::backing::{MemoryBackingSpec, MemoryDeviceSpec, Playback};
    use agentrun_node_channel::records::peer::{PEER_ENDPOINT_RECORD, PeerEndpointRecord};

    let dir = short_dir();
    let (a_root, b_root) = (dir.path().join("a"), dir.path().join("b"));
    let Some(plane) = ublk_plane(&b_root) else {
        return;
    };
    // Node A holds the chain's objects whole in its hydration store.
    let published = publish(&a_root);
    let hydrated = a_root.join("system").join("hydrated");
    std::fs::create_dir_all(&hydrated).unwrap();
    for object in published
        .memory
        .objects
        .iter()
        .chain(std::iter::once(&published.memory.document_object))
    {
        let copy = published.grant(&object.name);
        std::fs::copy(
            a_root
                .join("origin")
                .join("objects")
                .join(format!("{}.{copy}", object.name)),
            hydrated.join(object.name.to_string()),
        )
        .unwrap();
    }
    let a = start_as::<NoPlane>(&a_root, None, &node_file_of(&a_root, "node-a", false));
    let b = start_as(
        &b_root,
        Some(plane),
        &node_file_of(&b_root, "node-b", false),
    );
    let record = |root: &Path| -> PeerEndpointRecord {
        serde_json::from_slice(&std::fs::read(root.join("run").join(PEER_ENDPOINT_RECORD)).unwrap())
            .unwrap()
    };
    let instance = |root: &Path, node: &str| {
        let kept = agentrun_daemon::control::host_boot(&root.join("run"), None).unwrap();
        format!("{node}/{}", kept.instance)
    };
    let (a_peer, b_peer) = (record(&a_root), record(&b_root));
    // A admits B as a member of the cluster, as the cell's members say.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    std::fs::write(
        a_root.join("run").join("remote.range-members.json"),
        serde_json::to_vec(&serde_json::json!({
            "members": [{
                "endpoint": b_peer.endpoint,
                "node_instance": instance(&b_root, "node-b"),
                "expires_at": now + 120,
            }]
        }))
        .unwrap(),
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(3));

    // B is told A holds the checkpoint, then opens its memory: no origin, no grant.
    let manifest = agentrun_identity::ContentDigest::of_bytes(b"the checkpoint's manifest");
    b.channel
        .seed_peers(&PeerSeed {
            digests: vec![ObjectDigest::from_bytes(*manifest.as_bytes())],
            peers: vec![SeedPeer {
                endpoint: a_peer.endpoint.clone(),
                node_instance: instance(&a_root, "node-a"),
                direct_addresses: vec![a_peer.bound],
            }],
            expires_at: now + 100,
        })
        .unwrap();
    let backings = RemoteBackings::new(b.channel.clone(), &b_root.join("system"), "control-b");
    let memory = backings
        .open_memory(MemoryBackingSpec {
            version: RecordVersion::CURRENT,
            read_admission: None,
            sandbox: sandbox(),
            execution: 1,
            incarnation: String::new(),
            manifest: String::from_utf8(published.memory.document.bytes().to_vec()).unwrap(),
            source: manifest.to_string(),
            tenant_id: tenant(),
            artifact: None,
            grants: Vec::new(),
            listener_path: PathBuf::new(),
            state_dir: PathBuf::new(),
            prefetch_pages: 0,
            fault_deadline_ms: 30_000,
            take_over: None,
            device: Some(MemoryDeviceSpec {
                queues: 1,
                queue_depth: 64,
                max_io_bytes: 256 << 10,
                part: None,
                base: None,
            }),
            playback: Playback::Off,
            playback_install: None,
            playback_budget_pages: 0,
            first_reads: Vec::new(),
        })
        .unwrap();
    let mut pages = Vec::new();
    std::fs::File::open(&memory.node)
        .unwrap()
        .read_to_end(&mut pages)
        .unwrap();
    assert!(
        pages == published.image,
        "the memory reads as the holder's image"
    );
    backings
        .close(
            agentrun_node::subsystems::BackingKind::Memory,
            sandbox(),
            1,
            Some(memory.backing),
        )
        .unwrap();
    drop(a);
}

#[test]
fn remote_ask_reads_whether_the_process_serves_and_closes_its_backings() {
    let dir = short_dir();
    let root = dir.path();
    let mut running = start::<NoPlane>(root, None);
    let socket = running.channel.socket().to_path_buf();
    assert_eq!(agentrun_daemon::remote::ask_serving(&socket), Ok(true));
    // Nothing is served and no stock is kept: nothing to close, nothing released.
    assert_eq!(
        agentrun_daemon::remote::close_backings(&socket),
        Ok(agentrun_daemon::remote::ClosedBackings::default())
    );
    // A stopped process does not serve: the ask fails rather than waits.
    if let Some(process) = running.process.take() {
        running.runtime.block_on(process.stop());
    }
    assert!(agentrun_daemon::remote::ask_serving(&socket).is_err());
    assert!(agentrun_daemon::remote::close_backings(&socket).is_err());
}
