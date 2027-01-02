#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use agentrun_artifact_format::{
    DiskChainDocument, FilesystemProfile, Manifest, ObjectName, RootRole, VersionImages,
};
use agentrun_error::{BoxError, Disposition};
use agentrun_identity::{ArtifactId, ObjectDigest, SandboxId};
use agentrun_image_builder::erofs::write_image;
use agentrun_image_builder::{
    ContentStore, EncodeOptions, FileData, ImageRole, Metadata, Node, NodeKind, Recipe,
    RemoteImage, StagingTree, StoredObject,
};
use agentrun_internal_api::models as internal;
use agentrun_vmm_ir::HostPath;
use parking_lot::Mutex;
use tar::{EntryType, Header};

use super::{GUEST_PENDING, LayerPlan, LayerReport, Objects, PublishTools, TemplateOrder, Uploads};
use crate::entry::publish_work::{Copies, Work};
use crate::entry::registered::{
    RegisteredRoot, RegisteredTemplate, decoded_path, localize_overlay,
};
use crate::entry::{SnapshotRequest, decoded};
use crate::error::EngineError;
use crate::kp::{Crash, Point, hook};
use crate::testing::{FakeNode, TEMPLATE, mutation};

/// The tools a test runs: the change and direct streams it is given, a disk that reads as a
/// template's ext4, and an origin in a directory.
struct Tools {
    origin: PathBuf,
    change: Vec<u8>,
    stored: Mutex<Vec<String>>,
    plans: Mutex<Vec<LayerPlan>>,
    /// The inode of the base that each encode read.
    bases: Mutex<Vec<u64>>,
}

impl Tools {
    fn new(origin: &Path, change: Vec<u8>) -> Self {
        fs::create_dir_all(origin.join("objects")).unwrap();
        Tools {
            origin: origin.to_path_buf(),
            change,
            stored: Mutex::new(Vec::new()),
            plans: Mutex::new(Vec::new()),
            bases: Mutex::new(Vec::new()),
        }
    }
}

impl PublishTools for Tools {
    fn encode_layer(
        &self,
        plan: &LayerPlan,
        out: &Path,
        direct_out: &Path,
        _: std::time::Instant,
    ) -> Result<LayerReport, BoxError> {
        // The pinned chain and its base stay readable whatever the sandbox does next.
        assert!(
            plan.disk
                .dir
                .join(plan.disk.head.as_ref().unwrap())
                .is_file()
        );
        let base = fs::metadata(&plan.disk.base).unwrap();
        self.bases.lock().push(base.ino());
        self.plans.lock().push(plan.clone());
        fs::write(out, &self.change).unwrap();
        fs::write(
            direct_out,
            stream(&[
                ("upper/", EntryType::Directory, b"", 7),
                ("work/", EntryType::Directory, b"", 0),
                ("direct/", EntryType::Directory, b"", 0),
            ]),
        )
        .unwrap();
        Ok(LayerReport::default())
    }

    fn build_disk(
        &self,
        stream: &Path,
        out: &Path,
        size: u64,
        _uuid: &[u8; 16],
        time: i64,
    ) -> Result<(), BoxError> {
        assert!(stream.is_file());
        assert_eq!(time, 7, "the disk's root takes the guest's `/` time");
        fake_ext4(out, size);
        Ok(())
    }

    fn store(&self, key: &str, path: &Path, _size: u64, _bound: Duration) -> Result<(), BoxError> {
        fs::copy(path, self.origin.join(key)).unwrap();
        self.stored.lock().push(key.to_owned());
        Ok(())
    }
}

/// A tar stream of `(path, kind, data, mtime)`.
fn stream(entries: &[(&str, EntryType, &[u8], u64)]) -> Vec<u8> {
    let mut out = tar::Builder::new(Vec::new());
    for (path, kind, data, mtime) in entries {
        let mut header = Header::new_ustar();
        header.set_entry_type(*kind);
        header.set_mode(if *kind == EntryType::Directory {
            0o755
        } else {
            0o644
        });
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(*mtime);
        header.set_size(data.len() as u64);
        if *kind == EntryType::Char {
            header.set_device_major(0).unwrap();
            header.set_device_minor(0).unwrap();
        }
        out.append_data(&mut header, path, *data).unwrap();
    }
    out.into_inner().unwrap()
}

/// A sparse file of `size` bytes whose superblock reads as a template's writable ext4 disk.
fn fake_ext4(path: &Path, size: u64) {
    let file = fs::File::create(path).unwrap();
    file.set_len(size).unwrap();
    let mut superblock = vec![0u8; 1024];
    superblock[0x18..0x1c].copy_from_slice(&2u32.to_le_bytes());
    superblock[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    superblock[0x60..0x64].copy_from_slice(&0x42u32.to_le_bytes());
    std::os::unix::fs::FileExt::write_all_at(&file, &superblock, 1024).unwrap();
}

/// The version the test template stands for, encoded and its layer decoded on the node: one
/// layer holding `/etc/conf`, under an upper with no direct subtree.
fn source(node: &FakeNode) -> RegisteredRoot {
    let work = node
        .dir
        .path()
        .join(format!("source-{}", agentrun_identity::Uuid::now_v7()));
    fs::create_dir_all(&work).unwrap();
    let out = work.join("objects");
    fs::create_dir_all(&out).unwrap();
    let mut store = ContentStore::create(&work.join("spill")).unwrap();
    let mut tree = StagingTree::new(Metadata::with_mode(0o755));
    let etc = tree
        .add(Node::new(
            Metadata::with_mode(0o755),
            NodeKind::Directory(BTreeMap::new()),
        ))
        .unwrap();
    tree.attach(tree.root(), b"etc", etc).unwrap();
    let conf = store.store_bytes(b"conf").unwrap();
    let file = tree
        .add(Node::new(
            Metadata::with_mode(0o644),
            NodeKind::File(FileData::Stored(conf)),
        ))
        .unwrap();
    tree.attach(etc, b"conf", file).unwrap();
    let layer = work.join("lower.erofs");
    let options = Recipe::new("sha256:v1", ImageRole::Layer(1), &[]).erofs_options(0, Vec::new());
    let mut sink = Vec::new();
    write_image(&tree, &store, &options, &mut sink, &layer).unwrap();
    fs::write(&layer, sink).unwrap();
    let artifact = ArtifactId::new_v7(false, crate::testing::tenant());
    let encoded = RemoteImage::encode(
        &layer,
        RootRole::OverlayLower,
        RemoteImage::profile(&layer).unwrap(),
        Some(RemoteImage::erofs_metadata(&layer).unwrap()),
        artifact,
        &out,
        &EncodeOptions::default(),
    )
    .unwrap();
    let upper_file = work.join("upper.ext4");
    fake_ext4(&upper_file, 1 << 30);
    let upper = RemoteImage::encode(
        &upper_file,
        RootRole::OverlayUpper {
            layers: vec![encoded.manifest.digest()],
            metadata: None,
            direct: Vec::new(),
            runtime: None,
        },
        FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0x42,
            ro_compat_features: 0,
        },
        None,
        artifact,
        &out,
        &EncodeOptions::default(),
    )
    .unwrap();
    // The node holds the layer decoded, as the sandbox's start left it.
    let decoded = decoded_path(&node.settings.data_dir, encoded.document.document());
    fs::create_dir_all(decoded.parent().unwrap()).unwrap();
    fs::copy(&layer, &decoded).unwrap();
    let mut copies = BTreeMap::new();
    for image in [&encoded, &upper] {
        for blob in &image.manifest.document().blobs {
            copies.insert(blob.digest.to_string(), "0".repeat(32));
        }
    }
    RegisteredRoot {
        template: RegisteredTemplate {
            artifact: TEMPLATE.to_owned(),
            manifest: upper.manifest.digest(),
            origin: "o".to_owned(),
            root_key: format!("objects/{}.{}", upper.chain.name, "0".repeat(32)),
            copies,
            lower_manifests: vec![serde_json::from_slice(encoded.manifest.bytes()).unwrap()],
            tools: None,
            kernels: Vec::new(),
            start_vm: None,
        },
        root: upper.document.bytes().to_vec(),
        images: vec![encoded.document.bytes().to_vec()],
    }
}

fn order(node: &FakeNode, sandbox: SandboxId) -> TemplateOrder {
    TemplateOrder {
        sandbox,
        mutation: mutation(),
        origin: "o".to_owned(),
        compression: internal::ObjectCompression::Lz4,
        version: ArtifactId::new_v7(false, crate::testing::tenant()),
        source: source(node),
        source_memory: false,
        deadline: Instant::now() + Duration::from_secs(60),
    }
}

fn change() -> Vec<u8> {
    stream(&[
        ("new", EntryType::Regular, b"fresh", 1),
        ("etc/", EntryType::Directory, b"", 1),
        ("etc/conf", EntryType::Char, b"", 1),
    ])
}

fn cut_rows(node: &FakeNode) -> usize {
    node.engine()
        .store()
        .node()
        .read(|view| view.rootfs_cuts_in(GUEST_PENDING))
        .unwrap()
        .len()
}

/// How many publications have their work on the disk.
fn works(node: &FakeNode) -> usize {
    fs::read_dir(node.settings.data_dir.join("publications"))
        .map(|dir| dir.count())
        .unwrap_or(0)
}

/// How often the host was asked for `call`.
fn asked(node: &FakeNode, call: &str) -> usize {
    (node.host.calls().iter()).filter(|c| **c == call).count()
}

fn pins(node: &FakeNode) -> usize {
    fs::read_dir(node.settings.data_dir.join("deltas").join("pins"))
        .map(|dir| dir.count())
        .unwrap_or(0)
}

#[test]
fn a_publication_cuts_frozen_and_uploads_the_next_version() {
    let node = FakeNode::new();
    let id = node.create();
    let order = order(&node, id);
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let published = node.engine().publish_template(&order, &tools).unwrap();

    // The guest froze, its vCPUs paused for the cut alone, then it ran and thawed.
    assert_eq!(
        node.guest.script.lock().freezes,
        vec![(id, true), (id, false)]
    );
    let calls = node.host.calls();
    let at = |name| calls.iter().position(|c| *c == name).unwrap();
    assert!(at("suspend") < at("cut_root") && at("cut_root") < at("unsuspend"));
    assert_eq!(cut_rows(&node), 0, "the row is discharged");
    assert_eq!(pins(&node), 0, "the pin goes with the publication");
    let plans = tools.plans.lock();
    assert!(plans[0].devices.is_empty(), "the only layer is mounted");

    // The version: the image of metadata, the kept layer, the new layer, the upper.
    let roles: Vec<_> = published.images.iter().map(|i| i.role).collect();
    assert_eq!(
        roles,
        [
            internal::PublishedImageRole::Metadata,
            internal::PublishedImageRole::Lower,
            internal::PublishedImageRole::Lower,
            internal::PublishedImageRole::Upper,
        ]
    );
    // The node states the compression of the images it wrote; the layer it kept, whose objects
    // it did not write, states none.
    let written: Vec<_> = published
        .images
        .iter()
        .map(|i| i.object_compression.is_some())
        .collect();
    assert_eq!(written, [true, false, true, true]);
    assert_eq!(published.lower_manifests.len(), 3);
    assert_eq!(published.virtual_size, 1 << 30);
    assert!(published.startup.is_none());
    // The kept layer keeps its copies; every other object is a new copy, uploaded before what
    // names it, the root's chain document last.
    let kept: Vec<_> = published
        .copies
        .iter()
        .filter(|c| c.new == Some(false))
        .collect();
    assert_eq!(kept.len(), 2, "the kept layer's object and chain document");
    let stored = tools.stored.lock();
    assert_eq!(
        stored.len(),
        published
            .copies
            .iter()
            .filter(|c| c.new == Some(true))
            .count()
    );
    let root = published
        .durable_location
        .strip_prefix("origin://o/")
        .unwrap();
    assert_eq!(stored.last().map(String::as_str), Some(root));
    assert!(node.dir.path().join("origin").join(root).is_file());
    let upper: serde_json::Value = serde_json::to_value(&published.manifest).unwrap();
    assert_eq!(upper["artifact_id"], order.version.to_string());

    // The node holds each image that it built as its document decodes, so the version's first
    // start here reads none from the origin.
    let documents = published.lower_manifests.iter().skip(2).map(|lower| {
        let lower = serde_json::to_value(lower).unwrap();
        Manifest::from_json(&lower).unwrap()
    });
    let documents = documents.chain([Manifest::from_json(&upper).unwrap()]);
    for manifest in documents {
        let mut blobs = manifest.document().blobs.iter();
        let named = blobs.find(|blob| blob.name == "chain").unwrap().digest;
        let object = |name: String| {
            let copy = published.copies.iter().find(|c| c.name == name).unwrap();
            let file = format!("objects/{name}.{}", copy.copy);
            node.dir.path().join("origin").join(file)
        };
        let chain = fs::read(object(named.to_string())).unwrap();
        let chain = DiskChainDocument::decode(&chain).unwrap().into_parts().0;
        let held = decoded_path(&node.settings.data_dir, &chain);
        let layers = chain.lowers.iter();
        let layers: Vec<_> = layers.map(|l| object(l.name.to_string())).collect();
        let again = node.dir.path().join("again");
        decoded::decode_chain(&chain, &layers, &again).unwrap();
        // The disk is sparse, with all that it holds at its start.
        let start = |path: &Path| {
            let file = fs::File::open(path).unwrap();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(&file, 1 << 20), &mut bytes)
                .unwrap();
            (file.metadata().unwrap().len(), bytes)
        };
        assert!(start(&held) == start(&again));
        fs::remove_file(&again).unwrap();
    }
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    // Nothing but the record stands until the outcome is journaled.
    let work = node.settings.data_dir.join("publications");
    let work = work.join(order.mutation.operation_id.to_string());
    let left = fs::read_dir(work).unwrap().flatten();
    let mut left: Vec<_> = left.map(|entry| entry.file_name()).collect();
    left.sort();
    assert_eq!(left, [".lock", "done.json"]);

    // What it answers is one version as a registration states one: its images name each other, and
    // its copies are of the objects they read and of no other.
    let lowers = published.lower_manifests.iter().map(|lower| {
        let lower = serde_json::to_value(lower).unwrap();
        Manifest::from_json(&lower).unwrap()
    });
    let images = VersionImages::check(
        Manifest::from_json(&upper).unwrap(),
        &fs::read(node.dir.path().join("origin").join(root)).unwrap(),
        lowers.collect(),
    )
    .unwrap();
    assert_eq!(images.digest().to_string(), published.manifest_digest);
    assert_eq!(images.virtual_size(), published.virtual_size);
    let objects = images.objects().into_iter().map(|name| name.to_string());
    let copies = published.copies.iter().map(|copy| copy.name.clone());
    assert_eq!(objects.collect::<Vec<_>>(), copies.collect::<Vec<_>>());

    // The outcome is journaled and answered from the journal.
    node.engine()
        .record_publication(id, order.mutation, Ok(&published))
        .unwrap();
    let entry = node
        .engine()
        .store()
        .shard_for(&id)
        .journal()
        .get(&order.mutation.operation_id)
        .unwrap()
        .unwrap();
    assert_eq!(node.engine().publication_outcome(&entry), Some(published));
    assert_eq!(works(&node), 0);
}

#[test]
fn a_publication_decodes_the_source_s_images_that_its_node_does_not_hold() {
    let node = FakeNode::new();
    let id = node.create();
    let order = order(&node, id);
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let layer = DiskChainDocument::decode(&order.source.images[0]).unwrap();
    let held = decoded_path(&node.settings.data_dir, layer.document());
    let image = fs::read(&held).unwrap();
    fs::remove_file(&held).unwrap();

    // The origin does not serve it: the guest is never asked to freeze.
    let refused = node.engine().publish_template(&order, &tools).unwrap_err();
    assert_eq!(
        refused.disposition(),
        Disposition::NotApplied,
        "{refused:?}"
    );
    assert!(node.guest.script.lock().freezes.is_empty());
    assert_eq!(cut_rows(&node), 0);

    let name = layer.document().lowers[0].name.to_string();
    let copy = &order.source.template.copies[&name];
    let object = find_object(node.dir.path(), &name);
    let key = format!("objects/{name}.{copy}");
    node.remote.objects.lock().insert(key, object);
    node.engine().publish_template(&order, &tools).unwrap();
    assert!(fs::read(&held).unwrap() == image);
}

/// The file of the object `name` that [`source`] encoded under `dir`.
fn find_object(dir: &Path, name: &str) -> PathBuf {
    let sources = fs::read_dir(dir).unwrap();
    let mut files = sources.map(|source| source.unwrap().path().join("objects").join(name));
    files.find(|file| file.is_file()).unwrap()
}

#[test]
fn a_guest_that_does_not_freeze_refuses_the_publication_untouched() {
    let node = FakeNode::new();
    let id = node.create();
    node.guest.script.lock().no_freeze.push(id);
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let error = node
        .engine()
        .publish_template(&order(&node, id), &tools)
        .unwrap_err();
    assert!(
        matches!(error, EngineError::Unsupported { .. }),
        "{error:?}"
    );
    assert!(!node.host.calls().contains(&"suspend"));
    assert!(!node.host.calls().contains(&"cut_root"));
    assert_eq!(cut_rows(&node), 0);
    assert!(tools.stored.lock().is_empty());
}

#[test]
fn a_publication_of_another_version_or_origin_is_refused() {
    let node = FakeNode::new();
    let id = node.create();
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let mut other = order(&node, id);
    other.source.template.artifact = "another".to_owned();
    assert!(matches!(
        node.engine().publish_template(&other, &tools),
        Err(EngineError::InvalidRequest { .. })
    ));
    let mut elsewhere = order(&node, id);
    elsewhere.origin = "elsewhere".to_owned();
    assert!(matches!(
        node.engine().publish_template(&elsewhere, &tools),
        Err(EngineError::InvalidRequest { .. })
    ));
    assert!(!node.host.calls().contains(&"cut_root"));
}

/// A sandbox of a template the node names `name`, whose frozen identity carries `root`.
fn create_configured(node: &FakeNode, name: &str, root: &str) -> SandboxId {
    use crate::subsystems::StartAssembly as _;

    let mut template = node.assembly.resolve_template(TEMPLATE).unwrap();
    template.reference = name.to_owned();
    template.identity = Some(serde_json::json!({ "backend": "simulated", "root": root }));
    node.assembly.pulled.lock().push((template, None));
    let id = crate::testing::sandbox();
    node.engine()
        .create(node.template_request(id, name))
        .unwrap();
    id
}

#[test]
fn a_sandbox_of_a_node_configured_template_publishes_the_version_its_root_names() {
    let node = FakeNode::new();
    // The version as its registration names it: an artifact the node's own template, held
    // under a name, never carries.
    let mut version = source(&node);
    version.template.artifact = ArtifactId::new_v7(false, crate::testing::tenant()).to_string();
    let id = create_configured(&node, "overlay", &version.template.manifest.to_string());
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let booted = TemplateOrder {
        source: version.clone(),
        ..order(&node, id)
    };
    let published = node.engine().publish_template(&booted, &tools).unwrap();
    let upper: serde_json::Value = serde_json::to_value(&published.manifest).unwrap();
    assert_eq!(upper["artifact_id"], booted.version.to_string());

    // Another version, of another root, is not what the sandbox booted.
    let mut other = source(&node);
    other.template.artifact = version.template.artifact.clone();
    let stored = tools.stored.lock().len();
    let refused = TemplateOrder {
        source: other,
        ..order(&node, id)
    };
    assert!(matches!(
        node.engine().publish_template(&refused, &tools),
        Err(EngineError::InvalidRequest { .. })
    ));
    assert_eq!(tools.stored.lock().len(), stored);
}

#[test]
fn a_publication_with_its_source_s_memory_refuses_a_scratch_disk_untouched() {
    use agentrun_mounts::declaration::{ScratchFs, ScratchSpec, SnapshotPolicy};
    let dir = tempfile::tempdir().unwrap();
    let adapter = crate::testing::live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let node = FakeNode::with_mounts(
        crate::subsystems::TemplateHooks::default(),
        adapter.clone() as _,
    );
    let id = crate::testing::sandbox();
    let scratch = agentrun_mounts::Declaration::new(agentrun_mounts::DeclarationFields {
        name: agentrun_mounts::MountName::parse("cache").unwrap(),
        guest_path: agentrun_domain::GuestPath::parse("/cache").unwrap(),
        source: agentrun_mounts::Source::Ephemeral(ScratchSpec {
            keeps_versions: false,
            from_version: None,
            size_bytes: 1 << 30,
            fs: ScratchFs::Ext4,
            owner: None,
            mode: None,
        }),
        snapshot_policy: SnapshotPolicy::Excluded,
        device_profile: None,
        cache: None,
        cache_secs: None,
        cache_lookups: None,
    })
    .unwrap();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            crate::testing::mounted(vec![scratch]),
        )
        .unwrap();
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let order = TemplateOrder {
        source_memory: true,
        ..order(&node, id)
    };
    assert!(matches!(
        node.engine().publish_template(&order, &tools),
        Err(EngineError::Unsupported { .. })
    ));
    assert!(!node.host.calls().contains(&"cut_root"));
    assert!(node.guest.script.lock().freezes.is_empty());
}

/// A template that the node was configured with is decoded in its home, which may be the data
/// directory of any disk.
#[test]
fn the_source_s_images_are_found_in_the_data_directory_of_any_disk() {
    let node = FakeNode::with(crate::subsystems::TemplateHooks::default(), |settings| {
        settings.data_dirs = vec![settings.data_dir.clone(), settings.data_dir.join("data-2")];
    });
    let id = node.create();
    let order = order(&node, id);
    let second = &node.settings.data_dirs[1];
    for bytes in &order.source.images {
        let image = DiskChainDocument::decode(bytes).unwrap();
        let home = decoded_path(second, image.document());
        fs::create_dir_all(home.parent().unwrap()).unwrap();
        fs::rename(
            decoded_path(&node.settings.data_dir, image.document()),
            home,
        )
        .unwrap();
    }
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    node.engine().publish_template(&order, &tools).unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
}

/// A running sandbox of `version`, whose guest has the version's images mounted.
fn create_over(node: &FakeNode, version: &RegisteredRoot) -> SandboxId {
    use crate::subsystems::StartAssembly as _;

    let mut template = node.assembly.resolve_template(TEMPLATE).unwrap();
    let artifact = version.template.artifact.clone();
    template.reference.clone_from(&artifact);
    template.spec.overlay.as_mut().unwrap().images = (version.images.iter())
        .map(|bytes| {
            let image = DiskChainDocument::decode(bytes).unwrap();
            let image = image.document();
            agentrun_vmm_ir::ImageFile {
                path: HostPath::from_path(&decoded_path(&node.settings.data_dir, image)).unwrap(),
                digest: image.subject,
                size_bytes: image.virtual_size,
            }
        })
        .collect();
    node.assembly.pulled.lock().push((template, None));
    let id = crate::testing::sandbox();
    let request = node.template_request(id, &artifact);
    node.engine().create(request).unwrap();
    id
}

#[test]
fn a_version_with_its_source_s_memory_is_of_the_images_that_its_guest_has_mounted() {
    let node = FakeNode::new();
    let mut version = source(&node);
    version.template.artifact = ArtifactId::new_v7(false, crate::testing::tenant()).to_string();
    let id = create_over(&node, &version);
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let order = TemplateOrder {
        source: version.clone(),
        source_memory: true,
        ..order(&node, id)
    };
    let before = node.host.calls().len();
    let published = node.engine().publish_template(&order, &tools).unwrap();

    // The guest ran on: no cut, no freeze, and nothing was encoded or uploaded.
    assert_eq!(node.host.calls()[before..], [] as [&str; 0]);
    assert!(node.guest.script.lock().freezes.is_empty());
    assert!(tools.plans.lock().is_empty() && tools.stored.lock().is_empty());

    // The version is its own, over its source's images and writable disk under the copies that
    // the source has.
    let root = serde_json::to_value(&published.manifest).unwrap();
    assert_eq!(root["artifact_id"], order.version.to_string());
    assert_ne!(
        published.manifest_digest,
        version.template.manifest.to_string()
    );
    let lowers: Vec<_> = (published.lower_manifests.iter())
        .map(|lower| serde_json::to_value(lower).unwrap())
        .collect();
    assert_eq!(lowers, version.template.lower_manifests);
    let copies: BTreeMap<_, _> = (published.copies.iter())
        .inspect(|copy| assert_eq!(copy.new, Some(false)))
        .map(|copy| (copy.name.clone(), copy.copy.clone()))
        .collect();
    assert_eq!(copies, version.template.copies);
    assert_eq!(
        published.durable_location,
        format!("origin://o/{}", version.template.root_key)
    );
    let images = VersionImages::check(
        Manifest::from_json(&root).unwrap(),
        &version.root,
        (lowers.iter())
            .map(|lower| Manifest::from_json(lower).unwrap())
            .collect(),
    )
    .unwrap();
    assert_eq!(images.digest().to_string(), published.manifest_digest);
    assert_eq!(images.virtual_size(), published.virtual_size);

    // The one capture is its checkpoint. A node that has never held the template finds each
    // image that the checkpoint's VM names among the version's: from the device that serves it,
    // and from its file once it is decoded there.
    let checkpoint = ArtifactId::new_v7(false, crate::testing::tenant());
    let request = SnapshotRequest {
        mutation: mutation(),
        hook_timeout_ms: None,
    };
    node.engine()
        .snapshot_source(
            id,
            request,
            checkpoint,
            ArtifactId::new_v7(false, crate::testing::tenant()),
            std::time::Instant::now() + std::time::Duration::from_secs(60),
        )
        .unwrap();
    let core = &node.engine().core;
    let captured = crate::entry::create::load_checkpoint(core, &checkpoint).unwrap();
    let described = crate::restore::describe(core, Path::new(&captured.directory)).unwrap();
    let mut overlay = described.spec().overlay.clone().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let text = |bytes: &Vec<u8>| String::from_utf8(bytes.clone()).unwrap();
    let closure = crate::subsystems::ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: (version.images.iter())
            .map(|bytes| crate::subsystems::ServedImage {
                manifest: text(bytes),
                grants: Vec::new(),
            })
            .collect(),
        image_reads: None,
    };
    let served = crate::subsystems::served::images_to_serve(
        &closure,
        Some(&overlay),
        &[elsewhere.path().to_path_buf()],
        true,
    );
    assert_eq!(served.unwrap().unwrap().places, [0]);
    let layer = DiskChainDocument::decode(&version.images[0]).unwrap();
    let decoded = decoded_path(elsewhere.path(), layer.document());
    fs::create_dir_all(decoded.parent().unwrap()).unwrap();
    fs::write(&decoded, b"decoded").unwrap();
    let left = localize_overlay(Some(&mut overlay), &[elsewhere.path().to_path_buf()]);
    assert!(left.is_empty());
    assert_eq!(overlay.images[0].path.as_path(), decoded);
}

#[test]
fn a_sandbox_over_other_images_than_the_version_s_publishes_none_with_its_memory() {
    let node = FakeNode::new();
    let id = node.create();
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    let order = TemplateOrder {
        source_memory: true,
        ..order(&node, id)
    };
    let refused = node.engine().publish_template(&order, &tools).unwrap_err();
    assert!(
        matches!(refused, EngineError::InvalidRequest { .. }),
        "{refused:?}"
    );
    assert!(refused.to_string().contains("runs over the images"));
    assert!(!node.host.calls().contains(&"snapshot"));
}

#[test]
fn a_crash_at_each_point_of_the_frozen_cut_leaves_the_guest_running_and_thawed() {
    for label in ["TP1", "TP2", "TP3", "TP4"] {
        let mut node = FakeNode::new();
        let id = node.create();
        let order = order(&node, id);
        let tools = Tools::new(&node.dir.path().join("origin"), change());
        let operation = order.mutation.operation_id;
        hook::arm(move |point, at| point == Point::Named(label) && *at == operation);
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            node.engine().publish_template(&order, &tools)
        }));
        hook::disarm();
        let payload = outcome.expect_err(label);
        assert!(payload.downcast_ref::<Crash>().is_some(), "{label}");
        let owed = label != "TP4";
        assert_eq!(cut_rows(&node), usize::from(owed), "{label}");
        node.guest.script.lock().freezes.clear();
        let before = node.host.calls().len();
        node.restart();
        // The start resumed and thawed the guest before it served, and dropped the row.
        assert_eq!(cut_rows(&node), 0, "{label}");
        let calls = node.host.calls();
        assert_eq!(
            calls[before..].contains(&"unsuspend"),
            owed,
            "{label}: {calls:?}"
        );
        assert_eq!(
            node.guest.script.lock().freezes,
            if owed { vec![(id, false)] } else { Vec::new() },
            "{label}"
        );
        assert_eq!(
            node.engine().get(id).unwrap().state(),
            agentrun_node_store::NodeState::Running,
            "{label}"
        );
        // Asked again it goes on: with a cut of its own only where none was whole.
        node.engine().publish_template(&order, &tools).unwrap();
        let cuts = if label == "TP3" { 2 } else { 1 };
        assert_eq!(asked(&node, "cut_root"), cuts, "{label}");
        assert_eq!(pins(&node), 0, "{label}");
    }
}

/// Publishes `order` and ends the process at `label`.
fn crash_at(node: &FakeNode, order: &TemplateOrder, tools: &Tools, label: &'static str) {
    let operation = order.mutation.operation_id;
    hook::arm(move |point, at| point == Point::Named(label) && *at == operation);
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        node.engine().publish_template(order, tools)
    }));
    hook::disarm();
    assert!(outcome.expect_err(label).is::<Crash>(), "{label}");
}

/// The process ends once the cut is pinned, or once every image is uploaded. The next one goes on
/// though the sandbox ended meanwhile: one cut, one encode, and one copy of each object.
#[test]
fn a_publication_goes_on_after_a_restart_with_one_cut_and_one_copy_of_each_object() {
    for label in ["TP4", "TP5"] {
        let mut node = FakeNode::new();
        let id = node.create();
        let order = order(&node, id);
        let operation = order.mutation.operation_id;
        let size = node.engine().get(id).unwrap().entry().record.size;
        let tools = Tools::new(&node.dir.path().join("origin"), change());
        crash_at(&node, &order, &tools, label);
        node.restart();
        // A start and a sweep leave the work and its pin to whoever asks again.
        node.engine().sweep_publications();
        assert_eq!(works(&node), 1, "{label}");
        assert_eq!(pins(&node), usize::from(label == "TP4"), "{label}");
        node.engine().kill(id, mutation()).unwrap();
        let engine = node.engine();
        assert_eq!(engine.publication_size(id, operation).unwrap(), size);

        let published = engine.publish_template(&order, &tools).unwrap();
        assert_eq!(asked(&node, "cut_root"), 1, "{label}");
        assert_eq!(tools.plans.lock().len(), 1, "{label}");
        let new = published.copies.iter().filter(|c| c.new == Some(true));
        let mut new: Vec<_> = new
            .map(|c| format!("objects/{}.{}", c.name, c.copy))
            .collect();
        new.sort();
        let mut stored = tools.stored.lock().clone();
        stored.sort();
        assert_eq!(stored, new, "{label}");
        // Asked once more before its outcome is journaled, it answers the same.
        assert_eq!(engine.publish_template(&order, &tools).unwrap(), published);
        assert_eq!(pins(&node), 0, "{label}");
        engine
            .record_publication(id, order.mutation, Ok(&published))
            .unwrap();
        assert_eq!(works(&node), 0, "{label}");
    }
}

/// The cut of a root that stands on a device is read from the device by the next process too.
#[test]
fn a_cut_over_a_served_device_is_read_after_a_restart() {
    let mut node = FakeNode::served();
    let (id, drive, _) = node.restore_served_root();
    let order = order(&node, id);
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    crash_at(&node, &order, &tools, "TP4");
    node.restart();
    node.engine().publish_template(&order, &tools).unwrap();
    assert_eq!(asked(&node, "cut_root"), 1);
    let plans = tools.plans.lock();
    assert_eq!(
        plans[0].disk.base.file_name().unwrap().to_string_lossy(),
        agentrun_chains::device_alias(drive)
    );
    assert_eq!(pins(&node), 0);
}

/// The work of a publication is one process's at a time, goes when nobody asked for it for hours,
/// and is of no use to another request under its operation.
#[test]
fn the_work_of_a_publication_is_held_swept_and_of_one_request() {
    let mut node = FakeNode::new();
    let id = node.create();
    let order = order(&node, id);
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    crash_at(&node, &order, &tools, "TP4");
    node.restart();
    let engine = node.engine();
    let core = &engine.core;
    let size = || Ok(engine.get(id)?.entry().record.size);
    let record = node.settings.data_dir.join("publications");
    let record = record
        .join(order.mutation.operation_id.to_string())
        .join("done.json");
    let long_ago = std::time::SystemTime::now() - Duration::from_secs(3 * 3_600);
    let age = || {
        let file = fs::File::options().append(true).open(&record).unwrap();
        file.set_modified(long_ago).unwrap();
    };

    let held = Work::take(core, &order, size).unwrap();
    assert!(held.done.cut.is_some());
    let refused = Work::take(core, &order, size).unwrap_err();
    assert!(refused.to_string().contains("runs already"), "{refused:?}");
    age();
    engine.sweep_publications();
    assert_eq!((works(&node), pins(&node)), (1, 1), "a process works in it");
    drop(held);

    let other = TemplateOrder {
        mutation: crate::entry::Mutation {
            digest: agentrun_identity::SemanticDigest::of_bytes(b"another"),
            ..order.mutation
        },
        ..order.clone()
    };
    let fresh = Work::take(core, &other, size).unwrap();
    assert!(fresh.done.cut.is_none());
    drop(fresh);

    age();
    engine.sweep_publications();
    assert_eq!((works(&node), pins(&node)), (0, 0));
}

/// The encoder the confined child runs, here in the test's own process, over the pinned chain.
#[cfg(target_os = "linux")]
struct RealTools {
    inner: Tools,
}

#[cfg(target_os = "linux")]
struct CutBytes(agentrun_chains::ChainReader);

#[cfg(target_os = "linux")]
impl agentrun_layer_codec::ByteSource for CutBytes {
    type Error = agentrun_chains::ChainError;

    fn len(&self) -> u64 {
        self.0.size()
    }

    /// Reads whole blocks of the chain, as the child's reader does.
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Self::Error> {
        const BLOCK: u64 = 4096;
        let end = offset + buf.len() as u64;
        let mut block = vec![0u8; BLOCK as usize];
        for index in offset / BLOCK..end.div_ceil(BLOCK) {
            self.0.read_block(index, &mut block)?;
            let from = (index * BLOCK).max(offset);
            let to = ((index + 1) * BLOCK).min(end);
            let at = (from - index * BLOCK) as usize;
            buf[(from - offset) as usize..(to - offset) as usize]
                .copy_from_slice(&block[at..at + (to - from) as usize]);
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
impl PublishTools for RealTools {
    fn encode_layer(
        &self,
        plan: &LayerPlan,
        out: &Path,
        direct_out: &Path,
        _: std::time::Instant,
    ) -> Result<LayerReport, BoxError> {
        use agentrun_image_builder::erofs::FileSource;
        let head = plan.disk.head.as_deref().unwrap();
        let chain = agentrun_chains::DiskChain::from_head(&plan.disk.dir, head).unwrap();
        let reader = agentrun_chains::ChainReader::open(&chain, &plan.disk.base).unwrap();
        let disk = agentrun_image_builder::Ext4Reader::open(CutBytes(reader)).unwrap();
        let open = |path: &PathBuf| FileSource::open(path).unwrap();
        let version = agentrun_image_builder::MountedVersion::open(
            open(&plan.lower),
            plan.devices.iter().map(open).collect(),
        )
        .unwrap();
        let mut layer = Vec::new();
        let mut direct = Vec::new();
        let stats = agentrun_image_builder::SandboxLayer::default()
            .encode(&disk, &version, &mut layer, &mut direct)
            .unwrap();
        fs::write(out, layer).unwrap();
        fs::write(direct_out, direct).unwrap();
        Ok(LayerReport {
            layer_entries: stats.layer_entries,
            whiteouts: stats.whiteouts,
            ..LayerReport::default()
        })
    }

    fn build_disk(
        &self,
        stream: &Path,
        out: &Path,
        size: u64,
        uuid: &[u8; 16],
        time: i64,
    ) -> Result<(), BoxError> {
        agentrun_image_builder::build_disk_from_stream(stream, out, size, uuid, time)
            .map(drop)
            .map_err(BoxError::new)
    }

    fn store(&self, key: &str, path: &Path, size: u64, bound: Duration) -> Result<(), BoxError> {
        self.inner.store(key, path, size, bound)
    }
}

/// The whole disk path on a real disk (Linux: `mkfs.ext4` builds the guest's disk and the next
/// writable disk from tar streams): the guest's ext4 cut through a real chain and pinned, its
/// change encoded in user space as the child encodes it, the images built and uploaded.
#[cfg(target_os = "linux")]
#[test]
fn a_real_ext4_disk_publishes_through_the_encoder() {
    let node = FakeNode::new();
    let id = node.create();
    let backend = node.host.live_of(id)[0].0;
    let dir = node
        .dir
        .path()
        .join("fake-deltas")
        .join(backend.to_string());
    fs::create_dir_all(&dir).unwrap();
    let tree = node.dir.path().join("guest.tar");
    fs::write(
        &tree,
        stream(&[
            ("upper/", EntryType::Directory, b"", 3),
            ("upper/new", EntryType::Regular, b"fresh", 3),
            ("upper/etc/", EntryType::Directory, b"", 3),
            ("upper/etc/conf", EntryType::Char, b"", 3),
            ("work/", EntryType::Directory, b"", 3),
            ("direct/", EntryType::Directory, b"", 3),
        ]),
    )
    .unwrap();
    if let Err(error) = agentrun_image_builder::build_disk_from_stream(
        &tree,
        &dir.join("base.img"),
        1 << 30,
        &[1; 16],
        3,
    ) {
        eprintln!("skipped: mkfs.ext4 does not build from a tar stream here: {error}");
        return;
    }
    let tools = RealTools {
        inner: Tools::new(&node.dir.path().join("origin"), Vec::new()),
    };
    let order = order(&node, id);
    let published = node.engine().publish_template(&order, &tools).unwrap();
    assert_eq!(published.images.len(), 4);
    assert_eq!(published.virtual_size, 1 << 30);
    let stored = tools.inner.stored.lock();
    assert_eq!(
        stored.len(),
        published
            .copies
            .iter()
            .filter(|c| c.new == Some(true))
            .count()
    );
    assert_eq!(cut_rows(&node), 0);
    assert_eq!(pins(&node), 0);
}

/// Publishes the next version from a sandbox whose root the remote process serves from a
/// device; answers the base the encode read the cut over, and its inode.
fn publish_served(node: &FakeNode, id: SandboxId) -> (PathBuf, u64) {
    let order = order(node, id);
    let tools = Tools::new(&node.dir.path().join("origin"), change());
    node.engine().publish_template(&order, &tools).unwrap();
    assert!(node.host.calls().contains(&"cut_root"));
    assert_eq!(cut_rows(node), 0, "the row is discharged");
    assert_eq!(pins(node), 0, "the pin goes with the publication");
    let plans = tools.plans.lock();
    (plans[0].disk.base.clone(), tools.bases.lock()[0])
}

#[test]
fn a_publication_of_a_root_served_from_a_device_reads_the_device_through_its_pin() {
    let node = FakeNode::served();
    let (id, drive, _) = node.restore_served_root();
    let (base, _) = publish_served(&node, id);
    // No realization of the device's chain is on the node: the encode read the device, kept
    // under its alias in the pin.
    assert_eq!(
        base.file_name().unwrap().to_string_lossy(),
        agentrun_chains::device_alias(drive)
    );
}

#[test]
fn a_publication_of_a_root_served_from_a_device_reads_its_decoded_realization() {
    let node = FakeNode::served();
    let (id, drive, document) = node.restore_served_root();
    let decoded = decoded_path(
        &node.settings.data_dir,
        agentrun_artifact_format::DiskChainDocument::decode(&document)
            .unwrap()
            .document(),
    );
    let descriptor = agentrun_chains::device_descriptor_name(drive);
    let size = agentrun_cow::DeviceDescriptor::decode(
        &fs::read(node.run_dir_of(id).join(&descriptor)).unwrap(),
    )
    .unwrap()
    .size;
    fs::create_dir_all(decoded.parent().unwrap()).unwrap();
    fs::File::create(&decoded).unwrap().set_len(size).unwrap();
    let (base, read) = publish_served(&node, id);
    // The decoded store holds the chain the device serves: the encode read that file, which the
    // pin retained as the cut's base.
    assert_eq!(base.file_name().unwrap().to_string_lossy(), descriptor);
    let decoded = fs::metadata(&decoded).unwrap();
    assert_eq!(read, decoded.ino());
    assert_eq!(decoded.nlink(), 1, "the retained base goes with the pin");
    let retained = fs::read_dir(node.settings.data_dir.join("retained-bases")).unwrap();
    assert_eq!(retained.count(), 0);
}

/// Tools of a host whose disk builder is not proven.
struct NoDiskBuilder(Tools);

impl PublishTools for NoDiskBuilder {
    fn check_disk_builder(&self, dir: &Path) -> Result<(), BoxError> {
        assert!(
            dir.is_dir(),
            "the proof is given the publication's directory"
        );
        Err(BoxError::new(EngineError::invalid(
            "mkfs.ext4 reads no stream",
        )))
    }

    fn encode_layer(
        &self,
        plan: &LayerPlan,
        out: &Path,
        direct_out: &Path,
        deadline: std::time::Instant,
    ) -> Result<LayerReport, BoxError> {
        self.0.encode_layer(plan, out, direct_out, deadline)
    }

    fn build_disk(
        &self,
        stream: &Path,
        out: &Path,
        size: u64,
        uuid: &[u8; 16],
        time: i64,
    ) -> Result<(), BoxError> {
        self.0.build_disk(stream, out, size, uuid, time)
    }

    fn store(&self, key: &str, path: &Path, size: u64, bound: Duration) -> Result<(), BoxError> {
        self.0.store(key, path, size, bound)
    }
}

#[test]
fn a_host_that_cannot_build_the_disk_refuses_the_publication_before_the_guest_is_frozen() {
    let node = FakeNode::new();
    let id = node.create();
    let tools = NoDiskBuilder(Tools::new(&node.dir.path().join("origin"), change()));
    let refused = node.engine().publish_template(&order(&node, id), &tools);
    assert!(
        matches!(refused, Err(EngineError::Unsupported { .. })),
        "{refused:?}"
    );
    // The guest was never frozen, and nothing was cut, encoded or stored.
    assert!(!node.host.calls().contains(&"suspend"));
    assert!(!node.host.calls().contains(&"cut_root"));
    assert_eq!(cut_rows(&node), 0);
    assert_eq!(pins(&node), 0);
    assert!(tools.0.plans.lock().is_empty());
    assert!(tools.0.stored.lock().is_empty());
}

/// Every compression of the contract is one that the images and the captures are written in, under
/// the same text, and there is no other.
#[test]
fn a_compression_has_one_spelling_wherever_it_is_named() {
    let levels = (1..=22).map(|level| format!("zstd:{level}"));
    let texts: Vec<String> = ["none".to_owned(), "lz4".to_owned()]
        .into_iter()
        .chain(levels)
        .collect();
    let last = internal::ObjectCompression::ZstdColon22 as usize;
    assert_eq!(
        last + 1,
        texts.len(),
        "a value of the contract is not looked at"
    );
    let image = |text: &str| agentrun_image_builder::ObjectCompression::parse(text, 16);
    let capture = |text: &str| agentrun_publication::Compression::parse(text);
    let mut images = Vec::new();
    for text in &texts {
        let value = serde_json::Value::from(text.as_str());
        let object: internal::ObjectCompression = serde_json::from_value(value.clone()).unwrap();
        let memory: internal::MemoryCompression = serde_json::from_value(value).unwrap();
        assert_eq!((&object.to_string(), &memory.to_string()), (text, text));
        assert_eq!(&capture(text).unwrap().to_string(), text);
        let image = image(text).unwrap();
        assert!(!images.contains(&image), "{text}");
        images.push(image);
    }
    for text in [
        "", "LZ4", "zstd", "zstd:", "zstd:0", "zstd:23", "zstd:03", "gzip",
    ] {
        let value = serde_json::Value::from(text);
        serde_json::from_value::<internal::ObjectCompression>(value.clone()).unwrap_err();
        serde_json::from_value::<internal::MemoryCompression>(value).unwrap_err();
        assert!(capture(text).is_err() && image(text).is_err(), "{text}");
    }
}

/// Tools whose origin takes no more than so many objects.
struct FullOrigin {
    inner: Tools,
    left: AtomicUsize,
    asked: AtomicUsize,
}

impl PublishTools for FullOrigin {
    fn encode_layer(
        &self,
        plan: &LayerPlan,
        out: &Path,
        direct_out: &Path,
        deadline: std::time::Instant,
    ) -> Result<LayerReport, BoxError> {
        self.inner.encode_layer(plan, out, direct_out, deadline)
    }

    fn build_disk(
        &self,
        stream: &Path,
        out: &Path,
        size: u64,
        uuid: &[u8; 16],
        time: i64,
    ) -> Result<(), BoxError> {
        self.inner.build_disk(stream, out, size, uuid, time)
    }

    fn store(&self, key: &str, path: &Path, size: u64, bound: Duration) -> Result<(), BoxError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let taken = self
            .left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            });
        if taken.is_err() {
            return Err(BoxError::new(EngineError::invalid("the origin is full")));
        }
        self.inner.store(key, path, size, bound)
    }
}

#[test]
fn an_upload_that_fails_ends_the_publication_before_its_root() {
    // The new layer, the image of metadata and the writable disk, each of two objects.
    for taken in 0..6 {
        let node = FakeNode::new();
        let id = node.create();
        let tools = FullOrigin {
            inner: Tools::new(&node.dir.path().join("origin"), change()),
            left: AtomicUsize::new(taken),
            asked: AtomicUsize::new(0),
        };
        let failed = node.engine().publish_template(&order(&node, id), &tools);
        // The reason is the upload's own, whoever noticed it first.
        let error = failed.unwrap_err();
        assert!(
            format!("{error:?}").contains("the origin is full"),
            "{error:?}"
        );
        // Nothing is asked of the origin after it; so the root, which names the other images and is
        // the last two objects, is stored only where all the others are.
        assert_eq!(tools.asked.load(Ordering::SeqCst), taken + 1);
        assert_eq!(tools.inner.stored.lock().len(), taken);
        assert_eq!(works(&node), 0, "{taken}");
        assert_eq!(cut_rows(&node), 0);
        assert_eq!(pins(&node), 0);
    }
}

/// An object of `bytes` at `path`, as an encode leaves one.
fn object(path: &Path, bytes: &[u8]) -> StoredObject {
    fs::write(path, bytes).unwrap();
    StoredObject {
        name: ObjectName::Content(ObjectDigest::of_bytes(bytes)),
        size: bytes.len() as u64,
        media_type: "test".to_owned(),
        path: path.to_path_buf(),
    }
}

/// Tools whose uploads begin and end when the test says so.
struct HeldUploads {
    inner: Tools,
    begun: Mutex<mpsc::Sender<()>>,
    go: Mutex<mpsc::Receiver<()>>,
}

impl PublishTools for HeldUploads {
    fn encode_layer(
        &self,
        _: &LayerPlan,
        _: &Path,
        _: &Path,
        _: std::time::Instant,
    ) -> Result<LayerReport, BoxError> {
        unreachable!("the test encodes")
    }

    fn build_disk(&self, _: &Path, _: &Path, _: u64, _: &[u8; 16], _: i64) -> Result<(), BoxError> {
        unreachable!("the test encodes")
    }

    fn store(&self, key: &str, path: &Path, size: u64, bound: Duration) -> Result<(), BoxError> {
        self.begun.lock().send(()).unwrap();
        self.go
            .lock()
            .recv_timeout(Duration::from_secs(20))
            .unwrap();
        self.inner.store(key, path, size, bound)
    }
}

#[test]
fn the_next_image_is_encoded_while_one_is_uploaded() {
    let node = FakeNode::new();
    let id = node.create();
    let order = order(&node, id);
    let dir = node.dir.path().join("images");
    fs::create_dir(&dir).unwrap();
    let image = |n: u8| -> Objects {
        [
            object(&dir.join(format!("layer-{n}")), &[n; 16]),
            object(&dir.join(format!("chain-{n}")), &[n; 8]),
        ]
    };
    let (begun, begins) = mpsc::channel();
    let (go, wait) = mpsc::channel();
    let tools = HeldUploads {
        inner: Tools::new(&node.dir.path().join("origin"), Vec::new()),
        begun: Mutex::new(begun),
        go: Mutex::new(wait),
    };
    let begin = || begins.recv_timeout(Duration::from_secs(20)).unwrap();
    let copies = Copies::at(node.dir.path().join("copies.json"));
    let uploads = Uploads::new(&order, &tools, copies);
    let (uploads, ()) = uploads
        .beside(|upload| {
            upload(image(1))?;
            // The first upload runs, and ends only after the second image is made.
            begin();
            let second = image(2);
            assert!(dir.join("layer-1").exists());
            go.send(()).unwrap();
            begin();
            go.send(()).unwrap();
            // The first image is stored when the second is taken, and has left the disk.
            upload(second)?;
            assert!(!dir.join("layer-1").exists() && !dir.join("chain-1").exists());
            begin();
            go.send(()).unwrap();
            go.send(()).unwrap();
            Ok(())
        })
        .unwrap();
    assert_eq!(tools.inner.stored.lock().len(), 4);
    assert_eq!(uploads.copies().len(), 4);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
}
