#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{AgentVersion, FilesystemProfile, RootRole};
use agentrun_domain::Size;
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};
use agentrun_image_builder::{EncodeOptions, EncodedImage, RemoteImage};
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver as _;
use agentrun_vmm_ir::{
    DiskAtime, GuestArch, GuestRuntime, HostPath, ImageFile, OverlayTransport, ToolsDrive,
    VmDescription,
};

use super::{
    GuestKit, RegisterOutcome, TemplateRegistration, application_of, check_template_name, hooks_of,
    sentry_boot_line, sentry_of,
};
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
        kernel_features: agentrun_vmm_driver::KernelFeatures::default(),
        default_size: Size::new(1, 512).unwrap(),
        disk_atime: DiskAtime::Noatime,
        free_page_hinting: true,
        network_adapter_profile_version: 1,
        sentry_revision: None,
        switcher_revision: None,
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
        start: Some(serde_json::json!({
            "argv": ["python3", "-m", "http.server"],
            "readiness": {"probe": {"kind": "tcp", "port": 8000}, "period_ms": 100, "timeout_secs": 30},
        })),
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
    // The template's root manifest is learned as held.
    let RegisterOutcome::Registered(identity) = &first else {
        unreachable!()
    };
    assert_eq!(
        engine.held_manifests(),
        vec![agentrun_identity::ObjectDigest::from_bytes(
            *identity.root.as_bytes()
        )]
    );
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
    // The boot launched the start's command and waited for its readiness probe.
    let script = node.guest.script.lock();
    assert_eq!(
        script.launched,
        vec![(
            id,
            vec![
                "python3".to_owned(),
                "-m".to_owned(),
                "http.server".to_owned()
            ]
        )]
    );
    assert!(script.probes >= 1);
}

#[test]
fn a_start_s_hooks_convert_to_the_agent_s_hand_over() {
    let hooks = hooks_of(&serde_json::json!({
        "argv": ["srv"],
        "user": "app",
        "cwd": "/srv",
        "env": {"MODE": "prod"},
        "hooks": {
            "before_checkpoint": {
                "action": {"kind": "exec", "argv": ["srv", "--flush"]},
                "mode": "sync",
                "on_failure": "abort",
                "timeout_ms": 30_000,
                "on_expiry_abort": "filesystem_only",
            },
            "after_restore": null,
        },
    }))
    .unwrap()
    .unwrap();
    assert_eq!(hooks.cwd.as_deref(), Some("/srv"));
    assert_eq!(hooks.env.get("MODE").map(String::as_str), Some("prod"));
    assert!(matches!(
        hooks.run_as,
        Some(agentrun_guest_wire::operations::RunAs::User(ref user)) if user.name == "app"
    ));
    assert!(hooks.before_checkpoint.is_some());
    assert!(hooks.after_restore.is_none());
    assert!(
        hooks_of(&serde_json::json!({"argv": ["srv"]}))
            .unwrap()
            .is_none()
    );
    assert!(
        hooks_of(&serde_json::json!({"hooks": {"before_checkpoint": {"mode": "sync"}}})).is_err()
    );
}

#[test]
fn a_boot_hands_its_start_s_hooks_over_before_the_application() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    let engine = node.engine();
    let mut asked = registration(&node, "hooked", manifest);
    asked.start = Some(serde_json::json!({
        "argv": ["server"],
        "readiness": {"probe": {"kind": "tcp", "port": 80}, "period_ms": 100, "timeout_secs": 5},
        "hooks": {"after_restore": {
            "action": {"kind": "http", "port": 80, "path": "/restored"},
            "mode": "async",
            "on_failure": "ignore",
            "timeout_ms": 5000,
        }},
    }));
    engine.register_template(&asked).unwrap();
    engine
        .create(node.template_request(sandbox(), "hooked"))
        .unwrap();
    let script = node.guest.script.lock();
    assert_eq!(script.hooks_set.len(), 1);
    assert!(script.hooks_set[0].1.ends_with(":hooks"));
    assert!(script.hooks_set[0].2.after_restore.is_some());
    assert_eq!(script.launched.len(), 1);
}

#[test]
fn a_boot_whose_application_is_never_ready_fails_within_its_readiness_timeout() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    let engine = node.engine();
    let mut asked = registration(&node, "slow", manifest);
    asked.start = Some(serde_json::json!({
        "argv": ["slow-server"],
        "env": {"MODE": "test"},
        "readiness": {"probe": {"kind": "http", "port": 80, "path": "/"}, "period_ms": 100, "timeout_secs": 1},
    }));
    engine.register_template(&asked).unwrap();
    node.guest
        .script
        .lock()
        .never_ready
        .push("slow-server".to_owned());
    let error = engine
        .create(node.template_request(sandbox(), "slow"))
        .unwrap_err();
    assert!(error.to_string().contains("readiness"), "{error}");
    // The start's environment was delivered as the sandbox's defaults.
    let script = node.guest.script.lock();
    assert!(
        script
            .environments
            .values()
            .any(|(_, _, map)| map.get("MODE").map(String::as_str) == Some("test"))
    );
}

#[test]
fn a_start_converts_to_the_agent_s_application() {
    let application = application_of(&serde_json::json!({
        "argv": ["srv", "--port", "8080"],
        "user": "app",
        "cwd": "/srv",
        "restart": "on_failure",
        "readiness": {"probe": {"kind": "exec", "argv": ["true"]}, "period_ms": 250, "timeout_secs": 7},
        "stop": {"argv": ["srv", "--stop"], "timeout_ms": 5000},
    }))
    .unwrap()
    .unwrap();
    assert_eq!(application.command.argv, vec!["srv", "--port", "8080"]);
    assert_eq!(application.command.cwd.as_deref(), Some("/srv"));
    assert!(matches!(
        application.command.run_as,
        Some(agentrun_guest_wire::operations::RunAs::User(ref user)) if user.name == "app"
    ));
    assert_eq!(application.readiness.timeout_ms, 7_000);
    assert_eq!(application.readiness.period_ms, 250);
    assert!(application.stop.is_some());
    assert!(
        application_of(&serde_json::json!({"envd": true}))
            .unwrap()
            .is_none()
    );
    // A start that runs a command names its readiness.
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    let mut asked = registration(&node, "bare", manifest);
    asked.start = Some(serde_json::json!({"argv": ["srv"]}));
    assert!(node.engine().register_template(&asked).is_err());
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

#[test]
fn a_sentry_start_is_checked_and_rewrites_the_base_line() {
    assert_eq!(sentry_of(None).unwrap(), None);
    assert_eq!(
        sentry_of(Some(&serde_json::json!({"argv": ["x"]}))).unwrap(),
        None
    );
    assert!(
        sentry_of(Some(
            &serde_json::json!({"argv": ["x"], "sentry_options": {"user_namespace": true}})
        ))
        .is_err(),
        "options without the sentry are invalid"
    );
    assert!(
        sentry_of(Some(&serde_json::json!({
            "argv": ["x"], "sentry": true,
            "sentry_options": {"indirect_branch_barrier": true}
        })))
        .is_err(),
        "a barrier needs mitigations"
    );
    let defaults = sentry_of(Some(&serde_json::json!({"argv": ["x"], "sentry": true})))
        .unwrap()
        .unwrap();
    assert!(defaults.landlock_file_rules && defaults.tenant_root);
    let base = "console=off reboot=k panic=1 mitigations=auto nosmt=force nospectre_v2x quiet";
    assert_eq!(
        sentry_boot_line(base, &defaults).unwrap(),
        "console=off reboot=k panic=1 nospectre_v2x quiet aspace=on ia32_emulation=off oops=panic mitigations=off"
    );
    let every = sentry_of(Some(&serde_json::json!({
        "argv": ["x"], "sentry": true,
        "sentry_options": {
            "cpu_mitigations": true, "indirect_branch_barrier": true, "user_namespace": true,
            "landlock_file_rules": false, "tenant_root": false,
            "randomize_kstack_offset": true, "init_on_alloc": true
        }
    })))
    .unwrap()
    .unwrap();
    assert_eq!(
        sentry_boot_line("console=off", &every).unwrap(),
        "console=off aspace=on ia32_emulation=off oops=panic agentrun_sentry_branch_barrier=on agentrun_sentry_userns=on agentrun_sentry_file_rules=off agentrun_sentry_tenant_root=off randomize_kstack_offset=on init_on_alloc=1"
    );
    // A base that names an argument the node renders is refused.
    assert!(sentry_boot_line("aspace=on", &defaults).is_err());
    assert!(sentry_boot_line("init=/sbin/init", &defaults).is_err());
}

#[test]
fn the_tools_pairing_decides_whether_a_kit_serves_the_sentry() {
    let dir = tempfile::tempdir().unwrap();
    let plain = kit(dir.path());
    assert!(plain.serves_sentry().is_err(), "no sentry on the drive");
    let unattested = kit(dir.path()).with_sentry(Some("24".to_owned()), None);
    assert!(unattested.serves_sentry().is_err());
    let mismatched = kit(dir.path()).with_sentry(Some("24".to_owned()), Some("21".to_owned()));
    assert!(mismatched.serves_sentry().unwrap_err().contains("21"));
    let paired = kit(dir.path()).with_sentry(Some("24".to_owned()), Some("24".to_owned()));
    assert!(paired.serves_sentry().is_ok());
    let mut arm = paired.clone();
    arm.runtime = GuestRuntime::linux(GuestArch::Aarch64);
    assert!(arm.serves_sentry().is_err(), "the switcher is x86_64 only");
}

#[test]
fn a_sentry_template_registers_only_on_a_backend_that_runs_the_switcher() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
    let mut asked = registration(&node, "sentry", manifest);
    asked.start = Some(serde_json::json!({
        "argv": ["sh"], "sentry": true,
        "readiness": {"probe": {"kind": "exec", "argv": ["true"]}, "period_ms": 100, "timeout_secs": 5},
    }));
    let refused = node.engine().register_template(&asked).unwrap_err();
    assert!(
        refused.to_string().contains("offers none"),
        "the fake backend runs no switcher: {refused}"
    );
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn drive_attestation(tools_sha256: &str, sentry: Option<&str>) -> String {
    let other = "a".repeat(64);
    let mut text = format!(
        "format=tools-erofs\nschema_version=1\nguest_roots=overlay-layers\nguest_init=/agentrun/init\n\
         guest_tools=/run/agentrun-tools\ntools_version=2.6.0\nagent_wire_version=1.3\n\
         tools_sha256={tools_sha256}\nbusybox_sha256={other}\nagent_sha256={other}\n\
         guest_init_sha256={other}\nenvd_sha256=none\n"
    );
    if let Some(revision) = sentry {
        text.push_str(&format!(
            "sentry_sha256={}\nsentry_revision={revision}\n",
            "b".repeat(64)
        ));
    }
    text
}

#[test]
fn a_tools_drive_is_read_from_its_attestation_and_must_hash_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let drive = dir.path().join("tools.erofs");
    let bytes = vec![7u8; 8192];
    fs::write(&drive, &bytes).unwrap();
    let manifest = dir.path().join("tools.erofs.manifest");
    fs::write(
        &manifest,
        drive_attestation(&sha256_hex(&bytes), Some("24")),
    )
    .unwrap();
    let read = super::read_tools_drive(&drive).unwrap();
    assert_eq!(read.tools.image.size_bytes, 8192);
    assert_eq!(read.tools.agent_wire, AgentVersion { major: 1, minor: 3 });
    assert_eq!(read.sentry_revision.as_deref(), Some("24"));
    // Another image's digest, a sentry of revision 0 and no attestation are refused.
    fs::write(&manifest, drive_attestation(&"c".repeat(64), None)).unwrap();
    assert!(super::read_tools_drive(&drive).is_err());
    fs::write(&manifest, drive_attestation(&sha256_hex(&bytes), Some("0"))).unwrap();
    assert!(super::read_tools_drive(&drive).is_err());
    fs::remove_file(&manifest).unwrap();
    assert!(super::read_tools_drive(&drive).is_err());
}

#[test]
fn a_kernel_s_attestation_names_its_switcher_and_must_hash_to_it() {
    let dir = tempfile::tempdir().unwrap();
    let kernel = dir.path().join("vmlinux");
    fs::write(&kernel, b"kernel bytes").unwrap();
    assert_eq!(
        super::kernel_switcher(&kernel).unwrap(),
        None,
        "no attestation"
    );
    let manifest = dir.path().join("vmlinux.manifest");
    let attest = |sha: &str, revision: &str| {
        fs::write(
            &manifest,
            format!(
                "schema_version=1\nkernel_sha256={sha}\nkernel_release=6.18\nrecipe_sha256=x\nconfig_sha256=y\nswitcher_revision={revision}\n"
            ),
        )
        .unwrap();
    };
    let own = sha256_hex(b"kernel bytes");
    attest(&own, "24");
    assert_eq!(
        super::kernel_switcher(&kernel).unwrap().as_deref(),
        Some("24")
    );
    attest(&own, "none");
    assert_eq!(super::kernel_switcher(&kernel).unwrap(), None);
    attest(&own, "x1");
    assert!(
        super::kernel_switcher(&kernel).is_err(),
        "a malformed revision"
    );
    attest(&"0".repeat(64), "24");
    assert!(
        super::kernel_switcher(&kernel).is_err(),
        "another kernel's digest"
    );
}

#[test]
fn a_registration_keeps_its_mount_slots_and_a_create_binds_them() {
    let node = node();
    let dir = tempfile::tempdir().unwrap();
    let manifest = overlay_root(dir.path(), &dir.path().join("out"), 1, 0x51);
    let mut registration = registration(&node, "slotted", manifest);
    registration.mounts = vec![serde_json::json!({
        "name": "home", "provider": "s3", "access": "shared_write", "guest_path": "/home/user/data"
    })];
    node.engine().register_template(&registration).unwrap();
    let slots = node.engine().template_slots("slotted");
    assert_eq!(slots.as_slice().len(), 1);
    // The required slot is unbound: the create is refused before anything is admitted.
    let mut request = node.boot_request(sandbox());
    request.source = crate::StartSource::Template {
        reference: "slotted".to_owned(),
    };
    let error = node
        .engine()
        .create_with_options(request, crate::StartOptions::default())
        .unwrap_err();
    assert!(error.to_string().contains("required slot"), "{error}");
    // Slots that do not check together are refused at registration.
    registration.name = "badly-slotted".to_owned();
    registration.mounts = vec![
        serde_json::json!({"name": "a", "provider": "s3", "access": "read_only", "guest_path": "/proc"}),
    ];
    assert!(node.engine().register_template(&registration).is_err());
}

#[test]
fn a_node_file_that_names_no_command_line_boots_the_quiet_default() {
    for backend in [
        agentrun_node_config::Backend::Firecracker,
        agentrun_node_config::Backend::CloudHv,
    ] {
        let configuration = agentrun_node_config::NodeConfiguration::default();
        let base =
            super::GuestBase::of_node_file(&configuration.control(), backend, GuestArch::Aarch64)
                .unwrap();
        assert_eq!(base.boot_args, super::DEFAULT_BOOT_ARGS);
        assert!(base.boot_args.split(' ').any(|word| word == "console=off"));
        assert!(base.boot_args.split(' ').any(|word| word == "quiet"));
        // Each driver renders the guest's root itself, so the default names none.
        assert!(
            !base
                .boot_args
                .split(' ')
                .any(|word| word.starts_with("root=") || word == "ro" || word == "rw"),
            "{}",
            base.boot_args
        );
    }
}

#[test]
fn the_node_file_gives_each_backend_its_kernel_features_and_the_start_names_them() {
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    configuration
        .vmm
        .firecracker
        .kernel_features
        .lockup_detector = true;
    configuration.vmm.firecracker.boot_args = Some("console=off debugfs=on".to_owned());
    configuration.vmm.cloud_hv.kernel_features.pv_spinlocks = true;
    let firecracker = super::GuestBase::of_node_file(
        &configuration.control(),
        agentrun_node_config::Backend::Firecracker,
        GuestArch::X86_64,
    )
    .unwrap();
    assert!(firecracker.kernel_features.lockup_detector);
    assert!(!firecracker.kernel_features.pv_spinlocks);
    assert_eq!(
        firecracker.kernel_features_kept(),
        "cpu_mitigations=off, lockup_detector=kept, selinux=off, debugfs=named by the base, \
         pv_spinlocks=off"
    );
    let kit = firecracker.with_tools(kit(Path::new("/k")).tools);
    assert!(kit.kernel_features.lockup_detector);
    let cloud_hv = super::GuestBase::of_node_file(
        &configuration.control(),
        agentrun_node_config::Backend::CloudHv,
        GuestArch::Aarch64,
    )
    .unwrap();
    assert!(cloud_hv.kernel_features.pv_spinlocks);
    assert!(
        cloud_hv
            .kernel_features_kept()
            .ends_with("pv_spinlocks=absent on this architecture"),
        "{}",
        cloud_hv.kernel_features_kept()
    );
    configuration.vmm.firecracker.runtime.platform.os = agentrun_node_config::GuestOs::Android;
    let android = super::GuestBase::of_node_file(
        &configuration.control(),
        agentrun_node_config::Backend::Firecracker,
        GuestArch::X86_64,
    )
    .unwrap();
    assert!(
        android.kernel_features_kept().contains("selinux=kept"),
        "{}",
        android.kernel_features_kept()
    );
}

#[test]
fn a_base_that_names_what_the_node_renders_is_refused_at_start() {
    for base in [
        "console=off init=/sbin/init",
        "maxcpus=2",
        "agentrun_root=x",
        "aspace=on",
    ] {
        let mut configuration = agentrun_node_config::NodeConfiguration::default();
        configuration.vmm.cloud_hv.boot_args = Some(base.to_owned());
        assert!(
            super::GuestBase::of_node_file(
                &configuration.control(),
                agentrun_node_config::Backend::CloudHv,
                GuestArch::X86_64,
            )
            .is_err(),
            "{base}"
        );
    }
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    configuration.vmm.cloud_hv.boot_args =
        Some("console=off damon_reclaim.min_age=1 mitigations=auto nopvspin".to_owned());
    super::GuestBase::of_node_file(
        &configuration.control(),
        agentrun_node_config::Backend::CloudHv,
        GuestArch::X86_64,
    )
    .unwrap();
}

#[test]
fn a_template_s_images_take_the_transport_the_node_decided() {
    let dir = tempfile::tempdir().unwrap();
    let decoded = |name: &str, fill: u8| super::Decoded {
        path: dir.path().join(name),
        digest: ObjectDigest::from_bytes([fill; 32]),
        size: 2 * MIB,
    };
    let upper = decoded("upper.img", 1);
    let lowers = [decoded("lower.erofs", 2), decoded("layer.erofs", 3)];
    for transport in [OverlayTransport::Block, OverlayTransport::Pmem] {
        let spec = super::template_spec(
            &kit(dir.path()),
            &upper,
            &lowers,
            Vec::new(),
            Size::new(1, 512).unwrap(),
            false,
            transport,
        )
        .unwrap();
        assert_eq!(spec.overlay.as_ref().unwrap().transport, transport);
        let layout = VmDescription::new(spec).unwrap().layout();
        let dax = layout
            .lower_args()
            .iter()
            .any(|arg| arg == "agentrun_lower_dax=1");
        assert_eq!(dax, transport == OverlayTransport::Pmem, "{transport:?}");
        assert_eq!(
            layout.pmem().len(),
            if transport == OverlayTransport::Pmem {
                2
            } else {
                0
            }
        );
    }
}

#[test]
fn a_node_that_decided_lower_dax_lays_its_templates_out_as_pmem_and_a_vmm_without_pmem_refuses_them()
 {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.guest = Some(kit(&settings.system_dir));
        settings.lower_dax = true;
    });
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 2, 0x41);
    // The simulated VMM attaches no pmem: the template is refused before it is held.
    let refused = node
        .engine()
        .register_template(&registration(&node, "py", manifest))
        .unwrap_err();
    assert!(
        matches!(refused, crate::error::EngineError::Unsupported { .. }),
        "{refused}"
    );
    assert!(node.assembly.resolve_template("py").is_err());
}

#[test]
fn a_registered_template_holds_the_hooks_its_start_declares() {
    let node = node();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 2, 0x43);
    let engine = node.engine();
    let mut hooked = registration(&node, "hooked", manifest.clone());
    hooked.start.as_mut().unwrap()["hooks"] = serde_json::json!({
        "before_checkpoint": {
            "action": {"kind": "exec", "argv": ["srv", "--flush"]},
            "mode": "sync",
            "on_failure": "abort",
            "timeout_ms": 30_000,
        },
    });
    engine.register_template(&hooked).unwrap();
    assert_eq!(
        node.assembly.resolve_template("hooked").unwrap().hooks,
        TemplateHooks {
            before_checkpoint: true,
            after_restore: false,
        }
    );

    engine
        .register_template(&registration(&node, "plain", manifest))
        .unwrap();
    assert_eq!(
        node.assembly.resolve_template("plain").unwrap().hooks,
        TemplateHooks::default()
    );
    assert_eq!(
        super::declared_hooks(None).unwrap(),
        TemplateHooks::default()
    );
}
