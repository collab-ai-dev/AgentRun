#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::{AgentVersion, DiskChainDocument, Manifest, RootRole};
use agentrun_domain::Size;
use agentrun_error::{BoxError, ErrorExt as _, InternalCode, StatusCode};
use agentrun_internal_api::models as internal;
use agentrun_node_store::NodeState;
use agentrun_vmm_ir::{DiskAtime, GuestArch, GuestBoot, GuestOs, GuestRuntime, Root, RootBacking};
use sha2::Digest as _;

use super::{RegisteredTemplate, decoded_path, localize_overlay, localize_tools, read_registered};
use crate::entry::GuestBase;
use crate::entry::register::tests::overlay_root;
use crate::subsystems::PublicationReads;
use crate::testing::{FakeNode, sandbox};

const MIB: u64 = 1 << 20;

/// The origin's documents, read from the fake remote's objects.
struct Reads(Arc<crate::testing::FakeRemote>);

impl PublicationReads for Reads {
    fn read_root(&self, _read: crate::subsystems::RootRead<'_>) -> Result<Vec<u8>, BoxError> {
        unreachable!("a template has no publication root")
    }

    fn fetch_document(&self, key: &str, _deadline_unix_ms: u64) -> Result<Vec<u8>, BoxError> {
        let path = self.0.objects.lock().get(key).cloned().ok_or_else(|| {
            BoxError::new(crate::EngineError::RemoteRefused {
                what: "a document".to_owned(),
                reason: format!("the origin holds no {key}"),
                retryable: false,
                location: snafu::location!(),
            })
        })?;
        Ok(fs::read(path).unwrap())
    }
}

fn base() -> GuestBase {
    GuestBase {
        runtime: GuestRuntime::linux(GuestArch::X86_64),
        root_runtime: None,
        kernel: None,
        boot_args: "console=off".to_owned(),
        kernel_features: agentrun_vmm_driver::KernelFeatures::default(),
        default_size: Size::new(1, 512).unwrap(),
        disk_atime: DiskAtime::Noatime,
        free_page_hinting: true,
        network_adapter_profile_version: 1,
    }
}

fn node() -> FakeNode {
    FakeNode::local_with(|settings| settings.guest_base = Some(base()))
}

/// The copy every object of a test origin is stored under.
fn copy_of(index: usize) -> String {
    format!(
        "{:032x}",
        0x0190_0000_0000_7000_8000_0000_0000_0000u128 + index as u128
    )
}

/// A file of `size` bytes and its digest.
fn pinned_file(path: &Path, size: u64, fill: u8) -> String {
    let bytes = vec![fill; usize::try_from(size).unwrap()];
    fs::write(path, &bytes).unwrap();
    let hex: String = sha2::Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("sha256:{hex}")
}

/// A registered template of `layers` layers published to the fake origin: every object under a
/// copy of its own, and a tools image (and a kernel) beside them.
struct Published {
    reference: internal::RegisteredTemplateRef,
    out: PathBuf,
}

fn publish(node: &FakeNode, layers: usize) -> Published {
    let work = node.dir.path().join("work");
    let out = node.dir.path().join("out");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &out, layers, 0x41);
    let upper: Manifest = Manifest::decode(&fs::read(&manifest).unwrap())
        .unwrap()
        .document()
        .clone();
    let chain = upper.blobs.iter().find(|b| b.name == "chain").unwrap();
    let document =
        DiskChainDocument::decode(&fs::read(out.join(chain.digest.to_string())).unwrap())
            .unwrap()
            .into_parts()
            .0;
    let RootRole::OverlayUpper {
        layers: lowers,
        metadata,
        ..
    } = &document.root
    else {
        panic!("not an upper")
    };
    let lower_manifests: Vec<_> = metadata
        .iter()
        .chain(lowers.iter())
        .map(|digest| {
            let value: serde_json::Value =
                serde_json::from_slice(&fs::read(out.join(digest.to_string())).unwrap()).unwrap();
            value.as_object().unwrap().clone().into_iter().collect()
        })
        .collect();
    let mut copies = Vec::new();
    for (index, entry) in fs::read_dir(&out).unwrap().flatten().enumerate() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let copy = copy_of(index);
        node.remote
            .objects
            .lock()
            .insert(format!("objects/{name}.{copy}"), entry.path());
        copies.push(internal::ObjectCopyRef {
            name,
            copy,
            new: None,
        });
    }
    let root_copy = copies
        .iter()
        .find(|c| c.name == chain.digest.to_string())
        .unwrap()
        .copy
        .clone();
    let tools_path = node.dir.path().join("tools.erofs");
    let tools_digest = pinned_file(&tools_path, 2 * MIB, 0x7e);
    let tools_copy = copy_of(900);
    node.remote
        .objects
        .lock()
        .insert(format!("objects/{tools_digest}.{tools_copy}"), tools_path);
    let mut tools = internal::ToolsImage::new(
        internal::tools_image::System::Linux,
        internal::tools_image::Architecture::X8664,
        internal::tools_image::Flavor::Envd,
        tools_digest,
        2 * MIB,
        internal::tools_image::Format::ToolsErofs,
        "1.3".to_owned(),
    );
    tools.copy = Some(tools_copy);
    let (version, commit) = crate::QUALIFIED_DAEMONS[0];
    tools.envd_version = Some(version.to_owned());
    tools.envd_commit = Some(commit.to_owned());
    let kernel_path = node.dir.path().join("vmlinux");
    let kernel_digest = pinned_file(&kernel_path, 4096, 0x6b);
    let kernel_copy = copy_of(901);
    node.remote.objects.lock().insert(
        format!("objects/{kernel_digest}.{kernel_copy}"),
        kernel_path,
    );
    let mut kernel = internal::ToolsKernel::new(
        internal::tools_kernel::Architecture::X8664,
        internal::tools_kernel::Backend::Firecracker,
        internal::Virt::Hardware,
        kernel_digest,
        4096,
        "6.18".to_owned(),
    );
    kernel.copy = Some(kernel_copy);
    let reference = internal::RegisteredTemplateRef {
        runtime: None,
        mount_slots: None,
        scratch_disks: None,
        start_vm: None,
        artifact_id: format!("art1-t0a1b2c3-{}", "0123456789abcdef".repeat(2)),
        manifest_digest: upper_digest(&manifest),
        origin: "origin-1".to_owned(),
        durable_location: Some(format!(
            "origin://origin-1/objects/{}.{root_copy}",
            chain.digest
        )),
        copies: Some(copies),
        lower_manifests: Some(lower_manifests),
        backend: internal::NodeBackend::default(),
        startups: Vec::new(),
        level: internal::DistributionLevel::Head,
        flat_disk: false,
        flat_memory: false,
        tools: Some(tools),
        kernels: Some(vec![kernel]),
    };
    Published { reference, out }
}

fn upper_digest(manifest: &Path) -> String {
    Manifest::decode(&fs::read(manifest).unwrap())
        .unwrap()
        .digest()
        .to_string()
}

fn reads(node: &FakeNode) -> Reads {
    Reads(Arc::clone(&node.remote))
}

#[test]
fn a_reference_names_its_root_copies_and_pins() {
    let node = node();
    let published = publish(&node, 2);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    assert!(template.root_key.starts_with("objects/sha256:"));
    assert_eq!(template.lower_manifests.len(), 3);
    let tools = template.tools.as_ref().unwrap();
    assert_eq!(tools.agent_wire, AgentVersion { major: 1, minor: 3 });
    assert!(!tools.agent_disk);
    assert!(tools.file.key().starts_with("objects/sha256:"));
    let [(internal::Virt::Hardware, kernel)] = &template.kernels[..] else {
        panic!("one kernel: {:?}", template.kernels)
    };
    assert_eq!(kernel.size, 4096);

    let mut nowhere = published.reference.clone();
    nowhere.durable_location = None;
    assert!(RegisteredTemplate::from_reference(&nowhere).is_err());
    let mut elsewhere = published.reference.clone();
    elsewhere.durable_location = Some("origin://origin-2/objects/x.y".to_owned());
    assert!(RegisteredTemplate::from_reference(&elsewhere).is_err());
}

#[test]
fn the_root_and_each_image_are_read_at_their_copies_in_attach_order() {
    let node = node();
    let published = publish(&node, 2);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&node), template, u64::MAX).unwrap();
    let roles: Vec<&'static str> = root
        .images
        .iter()
        .map(|bytes| {
            DiskChainDocument::decode(bytes)
                .unwrap()
                .document()
                .root
                .kind()
        })
        .collect();
    assert_eq!(
        roles,
        ["overlay_metadata", "overlay_lower", "overlay_lower"]
    );
    assert_eq!(
        DiskChainDocument::decode(&root.root)
            .unwrap()
            .document()
            .root
            .kind(),
        "overlay_upper"
    );
    assert!(published.out.is_dir());
}

/// Reads that answer no image's document before every image was asked for.
struct Together {
    reads: Reads,
    root: String,
    asked: std::sync::Barrier,
}

impl PublicationReads for Together {
    fn read_root(&self, read: crate::subsystems::RootRead<'_>) -> Result<Vec<u8>, BoxError> {
        self.reads.read_root(read)
    }

    fn fetch_document(&self, key: &str, deadline_unix_ms: u64) -> Result<Vec<u8>, BoxError> {
        if key != self.root {
            self.asked.wait();
        }
        self.reads.fetch_document(key, deadline_unix_ms)
    }
}

#[test]
fn the_images_of_a_root_are_asked_for_at_once() {
    let node = node();
    let published = publish(&node, 2);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let together = Together {
        reads: reads(&node),
        root: template.root_key.clone(),
        asked: std::sync::Barrier::new(3),
    };
    let root = read_registered(&together, template.clone(), u64::MAX).unwrap();
    let alone = read_registered(&together.reads, template, u64::MAX).unwrap();
    assert_eq!(root.images.len(), 3);
    assert_eq!(root, alone);
}

#[test]
fn a_root_whose_image_the_reference_holds_no_manifest_of_is_refused() {
    let node = node();
    let mut published = publish(&node, 2);
    published
        .reference
        .lower_manifests
        .as_mut()
        .unwrap()
        .remove(1);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let error = read_registered(&reads(&node), template, u64::MAX).unwrap_err();
    assert!(error.to_string().contains("do not hold"), "{error}");
}

#[test]
fn a_root_document_that_is_not_its_name_is_refused() {
    let node = node();
    let published = publish(&node, 1);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    // The root's key now serves another object's bytes.
    let other = node
        .remote
        .objects
        .lock()
        .iter()
        .find(|(key, _)| **key != template.root_key && key.starts_with("objects/"))
        .map(|(_, path)| path.clone())
        .unwrap();
    node.remote
        .objects
        .lock()
        .insert(template.root_key.clone(), other);
    let error = read_registered(&reads(&node), template, u64::MAX).unwrap_err();
    assert!(error.to_string().contains("is not"), "{error}");
}

#[test]
fn a_registered_template_is_pulled_its_vm_built_from_the_pinned_tools_and_booted() {
    let node = node();
    let published = publish(&node, 2);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&node), template.clone(), u64::MAX).unwrap();
    let engine = node.engine();
    assert!(!engine.holds_template(&template.artifact));
    let pull = engine.registered_pull(root).unwrap();
    let data = node.dir.path();
    let spec = pull.template.spec.clone();
    let tools = template.tools.as_ref().unwrap();
    assert_eq!(spec.tools.image.path.as_path(), tools.file.path(data));
    assert_eq!(spec.tools.agent_wire.major, 1);
    assert_eq!(spec.tools.envd, tools.envd);
    assert!(tools.envd.is_some());
    assert_eq!(pull.template.agent_wire, 1);
    assert_eq!(
        pull.template.kernel.as_ref().unwrap().as_path(),
        template.kernels[0].1.path(data)
    );
    let overlay = spec.overlay.as_ref().unwrap();
    assert_eq!(overlay.images.len(), 3);
    assert_eq!(overlay.direct, ["/srv"]);
    let Root::Block {
        backing: RootBacking::LocalChain { writer, .. },
        ..
    } = spec.root.clone()
    else {
        panic!("a block root: {:?}", spec.root)
    };
    assert_eq!(pull.pool.len(), 2);

    let id = sandbox();
    let created = engine
        .create_pulling(node.template_request(id, &template.artifact), pull)
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert!(engine.holds_template(&template.artifact));
    // The root and every image decoded, the pinned files held read-only in the pool.
    assert!(writer.as_path().exists());
    for image in &overlay.images {
        assert!(
            image.path.as_path().exists(),
            "{}",
            image.path.as_path().display()
        );
    }
    let pooled = tools.file.path(data);
    let mode = fs::metadata(&pooled).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o444);
    assert!(template.kernels[0].1.path(data).exists());
}

#[test]
fn a_node_boots_the_kernel_pinned_for_its_kind_and_no_other() {
    use internal::Virt;

    let node = node();
    let published = publish(&node, 1);
    let mut reference = published.reference.clone();
    let hardware = reference.kernels.as_ref().unwrap()[0].clone();
    let pvm = internal::ToolsKernel {
        virt: Virt::Pvm,
        digest: format!("sha256:{}", "9".repeat(64)),
        ..hardware.clone()
    };
    let booted = |reference: &internal::RegisteredTemplateRef, own| {
        let template = RegisteredTemplate::from_reference(reference).unwrap();
        let kernel = template.kernel_of(own).map(|pin| pin.cloned());
        let opened = super::pinned_files(reference, own).unwrap();
        // What a boot takes and what the pool holds for it are one file.
        assert_eq!(opened.get(1), kernel.as_ref().ok().and_then(Option::as_ref));
        kernel.map(|pin| pin.map(|pin| pin.digest.to_string()))
    };
    reference.kernels = Some(vec![hardware.clone(), pvm.clone()]);
    for (own, kernel) in [
        (Some(Virt::Hardware), &hardware),
        (Some(Virt::Pvm), &pvm),
        (None, &hardware),
    ] {
        assert_eq!(
            booted(&reference, own).unwrap().as_deref(),
            Some(kernel.digest.as_str()),
            "{own:?}"
        );
    }
    reference.kernels = Some(vec![hardware]);
    let error = booted(&reference, Some(Virt::Pvm)).unwrap_err();
    let refusal = error.refusal().unwrap();
    assert_eq!(refusal.code(), agentrun_launch::RefusalCode::NodeInfeasible);
    // A version that pins none boots each node's own.
    reference.kernels = None;
    assert_eq!(booted(&reference, Some(Virt::Pvm)).unwrap(), None);
}

#[test]
fn a_node_s_kind_is_that_of_its_restore_format() {
    use agentrun_vmm_ir::{IoEngine, KvmAbiClass, RestoreFormatKey};

    for (abi, kind) in [
        ("none", None),
        ("linux-6.8", Some(internal::Virt::Hardware)),
        ("linux-6.12-pvm", Some(internal::Virt::Pvm)),
    ] {
        let abi = KvmAbiClass::parse(abi).unwrap();
        let key = RestoreFormatKey::firecracker(IoEngine::Async, abi, 8, 0).unwrap();
        assert_eq!(super::virt_of(&key), kind);
    }
}

#[test]
fn an_image_whose_daemon_the_node_was_not_tested_with_is_refused_before_any_byte() {
    let node = node();
    let published = publish(&node, 1);
    let (version, commit) = crate::QUALIFIED_DAEMONS[0];
    let other = "0".repeat(40);
    for (found, of) in [("0.5.99", commit), (version, other.as_str())] {
        let mut reference = published.reference.clone();
        let tools = reference.tools.as_mut().unwrap();
        tools.envd_version = Some(found.to_owned());
        tools.envd_commit = Some(of.to_owned());
        let template = RegisteredTemplate::from_reference(&reference).unwrap();
        let root = read_registered(&reads(&node), template.clone(), u64::MAX).unwrap();
        let error = node.engine().registered_pull(root).unwrap_err();
        assert_eq!(
            error.status_code(),
            StatusCode::Internal(InternalCode::Unsupported)
        );
        let text = error.to_string();
        for named in [found, of, version, commit] {
            assert!(text.contains(named), "{text}");
        }
        let pooled = template.tools.as_ref().unwrap().file.path(node.dir.path());
        assert!(!pooled.exists());
    }
}

#[test]
fn a_pool_file_that_does_not_hash_to_its_pin_is_refused() {
    let node = node();
    let mut published = publish(&node, 1);
    let tools = published.reference.tools.as_mut().unwrap();
    // The origin's copy holds other bytes than the release's digest names.
    let liar = node.dir.path().join("liar.erofs");
    pinned_file(&liar, 2 * MIB, 0x00);
    let key = format!("objects/{}.{}", tools.digest, tools.copy.as_ref().unwrap());
    node.remote.objects.lock().insert(key, liar);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&node), template.clone(), u64::MAX).unwrap();
    let engine = node.engine();
    let pull = engine.registered_pull(root).unwrap();
    let error = engine
        .create_pulling(node.template_request(sandbox(), &template.artifact), pull)
        .unwrap_err();
    assert!(error.to_string().contains("hashes to"), "{error}");
    assert!(!engine.holds_template(&template.artifact));
    assert!(
        !template
            .tools
            .as_ref()
            .unwrap()
            .file
            .path(node.dir.path())
            .exists()
    );
}

#[test]
fn an_overlay_root_on_an_agent_disk_and_a_node_with_no_guest_base_are_refused() {
    let node = node();
    let mut published = publish(&node, 1);
    published.reference.tools.as_mut().unwrap().format =
        internal::tools_image::Format::AgentDiskFat32;
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&node), template, u64::MAX).unwrap();
    assert!(node.engine().registered_pull(root).is_err());

    let bare = FakeNode::local();
    let published = publish(&bare, 1);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&bare), template, u64::MAX).unwrap();
    let error = bare.engine().registered_pull(root).unwrap_err();
    assert!(error.to_string().contains("guest base"), "{error}");
}

#[test]
fn the_decoded_path_is_named_by_the_assembly() {
    let node = node();
    let published = publish(&node, 1);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&node), template, u64::MAX).unwrap();
    let document = DiskChainDocument::decode(&root.root)
        .unwrap()
        .into_parts()
        .0;
    let path = decoded_path(Path::new("/data"), &document);
    assert!(path.starts_with("/data/decoded"));
    assert!(!path.to_string_lossy().contains(':'));
}

#[test]
fn a_restore_reads_each_overlay_image_from_this_node_s_decoded_store() {
    let own = tempfile::tempdir().unwrap();
    let decoded = own.path().join("decoded");
    fs::create_dir_all(&decoded).unwrap();
    let name = "sha256-fa1b0cc67d4e5fc1cb854bf993330458053e29003800832a878ddd36991ec65a.img";
    fs::write(decoded.join(name), b"").unwrap();
    let image = |path: &str| agentrun_vmm_ir::ImageFile {
        path: agentrun_vmm_ir::HostPath::new(path).unwrap(),
        digest: agentrun_identity::ObjectDigest::from_bytes([7; 32]),
        size_bytes: 10 * MIB,
    };
    let mut overlay = Some(agentrun_vmm_ir::OverlayStack {
        images: vec![
            // The node the checkpoint was captured on decoded it under its own data directory.
            image(&format!("/var/lib/source/system/decoded/{name}")),
            // An image this node does not hold is left as it is: the restore refuses it later.
            image("/var/lib/source/system/decoded/sha256-00.img"),
        ],
        direct: Vec::new(),
        transport: agentrun_vmm_ir::OverlayTransport::Block,
        served: std::collections::BTreeMap::new(),
    });
    let left = localize_overlay(overlay.as_mut(), &[own.path().to_path_buf()]);
    assert_eq!(left, [1]);
    let images = overlay.unwrap().images;
    assert_eq!(images[0].path.as_path(), decoded.join(name));
    assert_eq!(
        images[1].path.as_str(),
        "/var/lib/source/system/decoded/sha256-00.img"
    );
}

#[test]
fn localize_overlay_reports_an_image_it_cannot_find_here() {
    let own = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let decoded = second.path().join("decoded");
    fs::create_dir_all(&decoded).unwrap();
    fs::write(decoded.join("sha256-11.img"), b"").unwrap();
    let image = |path: &str| agentrun_vmm_ir::ImageFile {
        path: agentrun_vmm_ir::HostPath::new(path).unwrap(),
        digest: agentrun_identity::ObjectDigest::from_bytes([7; 32]),
        size_bytes: 10 * MIB,
    };
    let alias = own.path().join("vms/ch-1/image-2.device");
    let mut overlay = Some(agentrun_vmm_ir::OverlayStack {
        images: vec![
            // Decoded in the second data directory, the template's home here.
            image("/var/lib/source/system/decoded/sha256-11.img"),
            // In no data directory's decoded store: another node's file.
            image("/var/lib/source/system/decoded/sha256-22.img"),
            // Another node's file as well, which this run opens through the device that serves
            // it.
            image("/var/lib/source/system/decoded/sha256-44.img"),
            // An image a template names outside any decoded store stays as it was.
            image("/srv/templates/lower-0.erofs"),
            image("/var/lib/source/system/decoded/sha256-33.img"),
        ],
        direct: Vec::new(),
        transport: agentrun_vmm_ir::OverlayTransport::Pmem,
        served: [(2, agentrun_vmm_ir::HostPath::from_path(&alias).unwrap())].into(),
    });
    let dirs = [own.path().to_path_buf(), second.path().to_path_buf()];
    assert_eq!(localize_overlay(overlay.as_mut(), &dirs), [1, 4]);
    let overlay = overlay.unwrap();
    assert_eq!(overlay.opened(2).unwrap().as_path(), alias);
    let images = overlay.images;
    assert_eq!(images[0].path.as_path(), decoded.join("sha256-11.img"));
    assert_eq!(
        images[2].path.as_str(),
        "/var/lib/source/system/decoded/sha256-44.img"
    );
    assert_eq!(images[3].path.as_str(), "/srv/templates/lower-0.erofs");
    assert!(localize_overlay(None, &dirs).is_empty());
}

#[test]
fn a_restore_boots_the_tools_image_this_node_pools() {
    let own = tempfile::tempdir().unwrap();
    let pool = own.path().join("tools");
    fs::create_dir_all(&pool).unwrap();
    let digest = agentrun_identity::ObjectDigest::from_bytes([7; 32]);
    let text = digest.to_string();
    let hex = text.strip_prefix("sha256:").unwrap_or(&text);
    fs::write(pool.join(format!("{hex}.img")), vec![0u8; 4096]).unwrap();
    let drive = |path: &str, size_bytes: u64| agentrun_vmm_ir::ToolsDrive {
        image: agentrun_vmm_ir::ImageFile {
            path: agentrun_vmm_ir::HostPath::new(path).unwrap(),
            digest,
            size_bytes,
        },
        agent_wire: agentrun_artifact_format::AgentVersion { major: 1, minor: 0 },
        envd: None,
    };
    // The node the checkpoint was captured on pooled it under its own data directory.
    let mut tools = drive(&format!("/var/lib/source/system/tools/{hex}.img"), 4096);
    localize_tools(&mut tools, own.path());
    assert_eq!(tools.image.path.as_path(), pool.join(format!("{hex}.img")));
    // A pooled file of another size is not the image: the drive is left as named.
    let mut other = drive("/var/lib/source/system/tools/x.img", 8192);
    localize_tools(&mut other, own.path());
    assert_eq!(
        other.image.path.as_str(),
        "/var/lib/source/system/tools/x.img"
    );
}

#[test]
fn a_version_s_reference_shapes_its_vm() {
    let node = node();
    let published = publish(&node, 1);
    let pull_of = |asked: internal::TemplateStartVm| {
        let mut reference = published.reference.clone();
        reference.start_vm = Some(asked);
        let template = RegisteredTemplate::from_reference(&reference).unwrap();
        let root = read_registered(&reads(&node), template, u64::MAX).unwrap();
        node.engine().registered_pull(root)
    };
    let mut asked = internal::TemplateStartVm::new(false, true);
    asked.disk_atime = Some(internal::DiskAtime::Relatime);
    asked.dev_shm_mib = Some(200);
    let pull = pull_of(asked.clone()).unwrap();
    assert!(pull.template.hooks.after_restore);
    assert!(!pull.template.hooks.before_checkpoint);
    assert_eq!(pull.template.spec.disk_atime, DiskAtime::Relatime);
    assert_eq!(pull.template.spec.dev_shm_mib, Some(200));
    assert!(!pull.template.spec.sentry);
    assert_eq!(pull.template.boot_args, "console=off");
    // The other mode may be named too.
    asked.disk_atime = Some(internal::DiskAtime::Noatime);
    let pull = pull_of(asked).unwrap();
    assert_eq!(pull.template.spec.disk_atime, DiskAtime::Noatime);

    // A sentry start boots the sentry's line.
    let mut sentry = internal::TemplateStartVm::new(false, false);
    sentry.sentry = Some(internal::TemplateSentryOptions::default());
    match pull_of(sentry) {
        Ok(pull) => {
            assert!(pull.template.spec.sentry);
            assert_ne!(pull.template.boot_args, "console=off");
        }
        Err(error) => assert!(error.to_string().contains("sentry"), "{error}"),
    }
}

/// A version that a push brought, with no start at hand, is held as its start wants it: a boot of
/// it, which pulls nothing more, runs its hooks.
#[test]
fn a_version_held_by_a_push_boots_with_its_start_s_shape() {
    let node = node();
    let mut published = publish(&node, 1);
    let mut asked = internal::TemplateStartVm::new(true, true);
    asked.disk_atime = Some(internal::DiskAtime::Relatime);
    asked.dev_shm_mib = Some(200);
    published.reference.start_vm = Some(asked);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&node), template.clone(), u64::MAX).unwrap();
    let engine = node.engine();
    let pull = engine.registered_pull(root).unwrap();
    engine
        .pull_for_restore(&pull, std::time::Duration::from_secs(30))
        .unwrap();
    assert!(engine.holds_template(&template.artifact));

    let id = sandbox();
    let created = engine
        .create(node.template_request(id, &template.artifact))
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let row = engine.store().row(&id).unwrap();
    assert!(row.record.before_checkpoint && row.record.after_restore);
}

#[test]
fn a_registered_template_s_images_take_the_transport_the_node_decided() {
    for lower_dax in [false, true] {
        let node = FakeNode::local_with(|settings| {
            settings.guest_base = Some(base());
            settings.lower_dax = lower_dax;
        });
        let published = publish(&node, 2);
        let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
        let root = read_registered(&reads(&node), template, u64::MAX).unwrap();
        let pulled = node.engine().registered_pull(root);
        if lower_dax {
            // The images are pmem, which the simulated VMM does not attach: refused before
            // anything is pulled.
            let refused = pulled.unwrap_err();
            assert!(
                matches!(refused, crate::error::EngineError::Unsupported { .. })
                    && refused.to_string().contains("pmem"),
                "{refused}"
            );
        } else {
            let pull = pulled.unwrap();
            let overlay = pull.template.spec.overlay.as_ref().unwrap();
            assert_eq!(overlay.transport, agentrun_vmm_ir::OverlayTransport::Block);
        }
        // A startup build maps the images as pmem only where the VMM attaches pmem.
        assert!(!node.engine().startup_image_facts().pmem);
    }
}

// ---------------------------------------------------------------- UEFI nodes

/// The overlay root `reference` names, whose document names the Android runtime.
fn android_root(
    node: &FakeNode,
    reference: &internal::RegisteredTemplateRef,
) -> super::RegisteredRoot {
    use agentrun_artifact_format::{Architecture, Boot, Os, Platform, Runtime};

    let template = RegisteredTemplate::from_reference(reference).unwrap();
    let mut root = read_registered(&reads(node), template, u64::MAX).unwrap();
    let mut document = DiskChainDocument::decode(&root.root)
        .unwrap()
        .into_parts()
        .0;
    let RootRole::OverlayUpper { runtime, .. } = &mut document.root else {
        panic!("not an upper")
    };
    *runtime = Some(Runtime {
        platform: Platform {
            os: Os::Android,
            architecture: Architecture::X86_64,
        },
        boot: Boot::LinuxKernel,
    });
    root.root = document.freeze().unwrap().bytes().to_vec();
    root
}

#[test]
fn an_android_version_boots_its_node_s_kernel_and_one_that_pins_a_kernel_is_refused() {
    let own = agentrun_vmm_ir::HostPath::new("/usr/lib/agentrun/android-vmlinux").unwrap();
    let base = GuestBase {
        runtime: GuestRuntime {
            os: GuestOs::Android,
            ..GuestRuntime::linux(GuestArch::X86_64)
        },
        kernel: Some(own.clone()),
        ..base()
    };
    let node = FakeNode::local_with(move |settings| settings.guest_base = Some(base));
    let mut reference = publish(&node, 1).reference;
    let tools = reference.tools.as_mut().unwrap();
    tools.flavor = internal::tools_image::Flavor::Plain;
    (tools.envd_version, tools.envd_commit) = (None, None);

    let error = node
        .engine()
        .registered_pull(android_root(&node, &reference))
        .unwrap_err();
    assert!(
        error.to_string().contains("its version pins one"),
        "{error}"
    );

    reference.kernels = None;
    let pull = node
        .engine()
        .registered_pull(android_root(&node, &reference))
        .unwrap();
    assert_eq!(pull.template.kernel, Some(own));
    assert_eq!(pull.template.spec.runtime.os, GuestOs::Android);
}

fn uefi_runtime(
    os: agentrun_artifact_format::Os,
    firmware: u8,
) -> agentrun_artifact_format::Runtime {
    use agentrun_artifact_format::{
        Architecture, Boot, Firmware, Os, Platform, Runtime, SectorGeometry, VmShape,
    };
    Runtime {
        platform: Platform {
            os,
            architecture: Architecture::X86_64,
        },
        boot: Boot::Uefi {
            firmware: Firmware {
                sha256: agentrun_identity::ObjectDigest::from_bytes([firmware; 32]),
                size_bytes: 4 * MIB,
            },
            disk: SectorGeometry {
                logical_sector_bytes: 512,
                physical_sector_bytes: 512,
            },
            vm_shape: (os == Os::Macos).then_some(VmShape {
                vcpus: 1,
                memory_mib: 512,
            }),
        },
    }
}

/// A node whose guests boot UEFI under `runtime`.
fn uefi_node(runtime: agentrun_artifact_format::Runtime) -> FakeNode {
    let base = GuestBase {
        runtime: GuestRuntime {
            os: runtime.platform.os.into(),
            architecture: GuestArch::X86_64,
            boot: GuestBoot::Uefi,
        },
        root_runtime: Some(runtime),
        kernel: None,
        boot_args: String::new(),
        ..base()
    };
    FakeNode::local_with(move |settings| settings.guest_base = Some(base))
}

/// A registered whole disk of `runtime` on an agent disk, published to `node`'s origin.
fn whole_disk(
    node: &FakeNode,
    runtime: agentrun_artifact_format::Runtime,
) -> super::RegisteredRoot {
    let mut published = publish(node, 1);
    published.reference.tools.as_mut().unwrap().format =
        internal::tools_image::Format::AgentDiskFat32;
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let mut root = read_registered(&reads(node), template, u64::MAX).unwrap();
    let mut document = DiskChainDocument::decode(&root.root)
        .unwrap()
        .into_parts()
        .0;
    document.root = RootRole::WholeDisk { runtime };
    let agentrun_artifact_format::Boot::Uefi { disk, .. } = runtime.boot else {
        panic!("a whole disk boots UEFI")
    };
    document.filesystem = agentrun_artifact_format::FilesystemProfile::WholeDisk {
        logical_sector_bytes: disk.logical_sector_bytes,
        physical_sector_bytes: disk.physical_sector_bytes,
    };
    root.root = document.freeze().unwrap().bytes().to_vec();
    root.images.clear();
    root
}

const OWN_RUNTIME: &str = "own runtime";

#[test]
fn a_whole_disk_boots_only_under_the_node_s_exact_runtime() {
    use agentrun_artifact_format::Os;
    let windows = uefi_runtime(Os::Windows, 1);
    // A kernel node boots no whole disk.
    let kernel = node();
    let error = kernel
        .engine()
        .registered_pull(whole_disk(&kernel, windows))
        .unwrap_err();
    assert!(error.to_string().contains(OWN_RUNTIME), "{error}");
    // Nor a UEFI node of another system, or of the same system on other firmware.
    let node = uefi_node(windows);
    for other in [uefi_runtime(Os::Macos, 1), uefi_runtime(Os::Windows, 2)] {
        let error = node
            .engine()
            .registered_pull(whole_disk(&node, other))
            .unwrap_err();
        assert!(error.to_string().contains(OWN_RUNTIME), "{error}");
    }
    // Under its own runtime the VM is built: a UEFI guest on its agent disk, with no kernel.
    let pull = node.engine().registered_pull(whole_disk(&node, windows));
    let template = pull.unwrap().template;
    assert_eq!(template.spec.runtime.os, GuestOs::Windows);
    assert_eq!(template.spec.runtime.boot, GuestBoot::Uefi);
    assert!(template.kernel.is_none());
}

/// A partition table is found at the second sector: at another sector size than its own the
/// firmware finds none, and no guest boots.
#[test]
fn a_whole_disk_shows_the_sectors_its_partition_table_was_written_in() {
    use agentrun_artifact_format::{Boot, Os};
    use agentrun_vmm_ir::{BlockSize, DriveRole, VmDescription};

    for (bytes, root) in [(512, BlockSize::B512), (4_096, BlockSize::B4096)] {
        let mut runtime = uefi_runtime(Os::Windows, 1);
        let Boot::Uefi { disk, .. } = &mut runtime.boot else {
            unreachable!()
        };
        disk.logical_sector_bytes = bytes;
        disk.physical_sector_bytes = bytes;
        let node = uefi_node(runtime);
        let pull = node.engine().registered_pull(whole_disk(&node, runtime));
        let layout = VmDescription::new(pull.unwrap().template.spec)
            .unwrap()
            .layout();
        let sectors = |role| layout.drive(role).map(|drive| drive.block_size);
        assert_eq!(sectors(DriveRole::TemplateDisk), Some(root));
        // The agent disk has its own, whatever the root's are.
        assert_eq!(sectors(DriveRole::Tools), Some(BlockSize::B512));
    }
}

#[test]
fn an_overlay_root_is_refused_on_a_node_whose_guests_boot_uefi() {
    let node = uefi_node(uefi_runtime(agentrun_artifact_format::Os::Windows, 1));
    let published = publish(&node, 1);
    let template = RegisteredTemplate::from_reference(&published.reference).unwrap();
    let root = read_registered(&reads(&node), template, u64::MAX).unwrap();
    let error = node.engine().registered_pull(root).unwrap_err();
    assert!(error.to_string().contains("boot UEFI"), "{error}");
}
