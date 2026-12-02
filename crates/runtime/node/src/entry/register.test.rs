#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{AgentVersion, FilesystemProfile, RootRole};
use agentrun_domain::Size;
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};
use agentrun_image_builder::{EncodeOptions, EncodedImage, RemoteImage};
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver as _;
use agentrun_vmm_ir::{DiskAtime, GuestArch, GuestRuntime, HostPath, ImageFile, ToolsDrive};

use super::{GuestKit, RegisterOutcome, TemplateRegistration, check_template_name};
use crate::subsystems::{StartAssembly, TemplateHooks};
use crate::testing::{FakeNode, sandbox, tenant};

const MIB: u64 = 1 << 20;

/// Writes an image of `size` bytes holding `fill` in its first block.
fn image(path: &Path, size: u64, fill: u8) {
    let file = fs::File::create(path).unwrap();
    file.set_len(size).unwrap();
    use std::os::unix::fs::FileExt;
    file.write_all_at(&[fill; 4096], 0).unwrap();
}

fn encode(out: &Path, image: &Path, role: RootRole, filesystem: FilesystemProfile) -> EncodedImage {
    let encoded = RemoteImage::encode(
        image,
        role,
        filesystem,
        None,
        ArtifactId::new_v7(false, tenant()),
        out,
        &EncodeOptions::default(),
    )
    .unwrap();
    fs::write(
        out.join(encoded.manifest.digest().to_string()),
        encoded.manifest.bytes(),
    )
    .unwrap();
    encoded
}

fn erofs(extra_devices: u16) -> FilesystemProfile {
    FilesystemProfile::Erofs {
        block_size: 4096,
        inline_data: false,
        incompat_features: 0,
        extra_devices,
    }
}

/// An overlay root of `layers` layers (an image of metadata over two or more), encoded into
/// `out` as `encode-overlay` writes it: the upper's manifest path.
pub(crate) fn overlay_root(work: &Path, out: &Path, layers: usize, upper_fill: u8) -> PathBuf {
    fs::create_dir_all(out).unwrap();
    let mut digests: Vec<ContentDigest> = Vec::new();
    for index in 0..layers {
        let path = work.join(format!("layer-{index}.erofs"));
        image(&path, 2 * MIB, 0x10 + u8::try_from(index).unwrap());
        let encoded = encode(out, &path, RootRole::OverlayLower, erofs(0));
        digests.push(encoded.manifest.digest());
    }
    let metadata = (layers >= 2).then(|| {
        let path = work.join("metadata.erofs");
        image(&path, 2 * MIB, 0x30);
        let encoded = encode(
            out,
            &path,
            RootRole::OverlayMetadata {
                layers: digests.clone(),
            },
            erofs(u16::try_from(layers).unwrap()),
        );
        encoded.manifest.digest()
    });
    let upper = work.join(format!("upper-{upper_fill}.ext4"));
    image(&upper, 8 * MIB, upper_fill);
    let encoded = encode(
        out,
        &upper,
        RootRole::OverlayUpper {
            layers: digests,
            metadata,
            direct: vec!["/srv".to_owned()],
            runtime: None,
        },
        FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0x2c2,
            ro_compat_features: 0,
        },
    );
    out.join(encoded.manifest.digest().to_string())
}

/// The kit of a test node: an x86_64 Linux guest, a tools drive of 2 MiB.
pub(crate) fn kit(dir: &Path) -> GuestKit {
    GuestKit {
        runtime: GuestRuntime::linux(GuestArch::X86_64),
        tools: ToolsDrive {
            image: ImageFile {
                path: HostPath::new(format!("{}/tools.erofs", dir.display())).unwrap(),
                digest: ObjectDigest::from_bytes([9; 32]),
                size_bytes: 2 * MIB,
            },
            agent_wire: AgentVersion { major: 1, minor: 3 },
        },
        kernel: None,
        boot_args: "console=off".to_owned(),
        default_size: Size::new(1, 512).unwrap(),
        disk_atime: DiskAtime::Noatime,
        free_page_hinting: true,
        network_adapter_profile_version: 1,
    }
}

fn node() -> FakeNode {
    let mut kit_dir = None;
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        kit_dir = Some(settings.system_dir.clone());
        settings.guest = Some(kit(&settings.system_dir));
    });
    assert!(kit_dir.is_some());
    node
}

fn registration(node: &FakeNode, name: &str, manifest: PathBuf) -> TemplateRegistration {
    TemplateRegistration {
        name: name.to_owned(),
        backend: node
            .engine()
            .driver()
            .capabilities()
            .backend
            .as_str()
            .to_owned(),
        manifest,
        mounts: Vec::new(),
        start: Some(serde_json::json!({"argv": ["python3", "-m", "http.server"]})),
    }
}

#[test]
fn a_registered_template_boots_and_a_second_registration_is_idempotent() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 2, 0x41);
    let engine = node.engine();
    let first = engine
        .register_template(&registration(&node, "py", manifest.clone()))
        .unwrap();
    assert!(matches!(first, RegisterOutcome::Registered(_)));
    let template = node.assembly.resolve_template("py").unwrap();
    let overlay = template.spec.overlay.as_ref().unwrap();
    assert_eq!(
        overlay.images.len(),
        3,
        "the metadata image, then each layer"
    );
    assert_eq!(overlay.direct, vec!["/srv".to_owned()]);
    assert_eq!(template.disk_mib, 8);
    assert_eq!(template.spec.size, Size::new(1, 512).unwrap());
    let row = engine
        .store()
        .node()
        .read(|view| view.template("py"))
        .unwrap();
    assert!(row.is_some(), "the row is saved");
    let again = engine
        .register_template(&registration(&node, "py", manifest))
        .unwrap();
    assert!(matches!(again, RegisterOutcome::Held(_)));
    let id = sandbox();
    let created = engine.create(node.template_request(id, "py")).unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
}

#[test]
fn other_content_under_a_held_name_is_a_conflict() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let first = overlay_root(&work, &work.join("a"), 1, 0x41);
    let other = overlay_root(&work, &work.join("b"), 1, 0x42);
    let engine = node.engine();
    engine
        .register_template(&registration(&node, "py", first))
        .unwrap();
    let outcome = engine
        .register_template(&registration(&node, "py", other))
        .unwrap();
    assert!(matches!(outcome, RegisterOutcome::Conflict { .. }));
}

#[test]
fn a_registration_checks_its_name_backend_start_mounts_and_manifest() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    let engine = node.engine();
    assert!(check_template_name("a.b-c_9").is_ok());
    assert!(check_template_name("").is_err());
    assert!(check_template_name("a/b").is_err());
    assert!(check_template_name(&"x".repeat(129)).is_err());
    let refused = |edit: &dyn Fn(&mut TemplateRegistration)| {
        let mut asked = registration(&node, "py", manifest.clone());
        edit(&mut asked);
        assert!(engine.register_template(&asked).is_err());
    };
    refused(&|r| r.name = "bad name".to_owned());
    refused(&|r| r.backend = "elsewhere".to_owned());
    refused(&|r| r.start = Some(serde_json::json!({"argv": []})));
    refused(&|r| r.start = Some(serde_json::json!({"argv": ["sh", ""]})));
    refused(&|r| r.mounts = vec![serde_json::json!({"name": "data"})]);
    refused(&|r| r.manifest = PathBuf::from("relative/manifest"));
    refused(&|r| r.manifest = work.join("missing"));
    // A lower's manifest the upper names is gone.
    let broken = overlay_root(&work, &work.join("broken"), 1, 0x43);
    for entry in fs::read_dir(work.join("broken")).unwrap().flatten() {
        if entry.path() != broken && entry.metadata().unwrap().len() < 4096 {
            fs::remove_file(entry.path()).unwrap();
        }
    }
    refused(&|r| r.manifest = broken.clone());
}

#[test]
fn a_node_with_no_guest_kit_registers_nothing() {
    let node = FakeNode::new();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    assert!(
        node.engine()
            .register_template(&registration(&node, "py", manifest))
            .is_err()
    );
}

#[test]
fn a_held_template_whose_images_are_gone_is_decoded_again() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    let engine = node.engine();
    engine
        .register_template(&registration(&node, "py", manifest.clone()))
        .unwrap();
    fs::remove_dir_all(node.dir.path().join("decoded")).unwrap();
    let again = engine
        .register_template(&registration(&node, "py", manifest))
        .unwrap();
    assert!(matches!(again, RegisterOutcome::Held(_)));
    let template = node.assembly.resolve_template("py").unwrap();
    for image in &template.spec.overlay.as_ref().unwrap().images {
        assert!(image.path.as_path().exists(), "{}", image.path);
    }
}

#[test]
fn the_node_file_s_templates_register_and_a_broken_one_is_skipped() {
    use agentrun_node_config::{Backend, ConfiguredTemplate, RemoteRootfs, TemplateSettings};
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    let mut settings = TemplateSettings::default();
    let configured = |manifest_path: PathBuf| ConfiguredTemplate {
        backend: Backend::Simulated,
        remote_rootfs: Some(RemoteRootfs { manifest_path }),
        mounts: Vec::new(),
        start: None,
    };
    settings
        .artifacts
        .insert("py".to_owned(), configured(manifest));
    settings
        .artifacts
        .insert("gone".to_owned(), configured(work.join("missing")));
    settings.artifacts.insert(
        "rootless".to_owned(),
        ConfiguredTemplate {
            remote_rootfs: None,
            ..configured(work.join("missing"))
        },
    );
    let registrations = super::configured_registrations(&settings);
    assert_eq!(registrations.len(), 3);
    assert_eq!(registrations.iter().filter(|r| r.is_err()).count(), 1);
    assert_eq!(node.engine().register_configured(&settings), 1);
    assert!(node.assembly.resolve_template("py").is_ok());
}
