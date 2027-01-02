#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{AgentVersion, DiskChainDocument, FilesystemProfile, RootRole};
use agentrun_domain::Size;
use agentrun_error::{ErrorExt as _, InternalCode, StatusCode};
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
        root_runtime: None,
        tools: ToolsDrive {
            image: ImageFile {
                path: HostPath::new(format!("{}/tools.erofs", dir.display())).unwrap(),
                digest: ObjectDigest::from_bytes([9; 32]),
                size_bytes: 2 * MIB,
            },
            agent_wire: AgentVersion { major: 1, minor: 3 },
            envd: None,
        },
        sdk: None,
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
        scratch_disks: Vec::new(),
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

/// A node that serves what it holds boots a template of its own file on the device of the disk's
/// chain. The remote process reads the objects where they lie, so the boot names no copy of them.
/// A template whose objects lie elsewhere boots from its files, and so does a start that allows no
/// device or that keeps versions of its disk.
#[test]
fn a_template_of_the_node_s_file_is_served_from_where_its_objects_lie() {
    let (work, elsewhere) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let origin = work.path().join("origin");
    let manifest = overlay_root(work.path(), &origin, 2, 0x41);
    let other = overlay_root(elsewhere.path(), &elsewhere.path().join("origin"), 1, 0x42);
    let node = FakeNode::served_with(|settings| {
        settings.guest = Some(kit(&settings.system_dir));
        settings.serve_held_images = true;
        settings.template_dirs = vec![origin.clone()];
    });
    let engine = node.engine();
    let options = crate::StartOptions::default();
    let served =
        |name: &str, options: &crate::StartOptions| engine.core.served_held_template(name, options);
    let declared = registration(&node, "py", manifest);
    engine.register_template(&declared).unwrap();
    (engine.register_template(&registration(&node, "other", other))).unwrap();

    let closure = served("py", &options).unwrap();
    assert_eq!(closure.disks.len(), 1);
    assert!(closure.grants.is_empty());
    assert_eq!(
        closure.images.len(),
        3,
        "the metadata image, then each layer"
    );
    for (text, objects) in (closure.disks.iter().map(|disk| &disk.chain.manifest))
        .chain(closure.images.iter().map(|image| &image.manifest))
        .map(|text| (text, DiskChainDocument::decode(text.as_bytes()).unwrap()))
    {
        for layer in &objects.into_parts().0.lowers {
            assert!(origin.join(layer.name.to_string()).is_file(), "{text}");
        }
    }
    assert!(served("other", &options).is_none());
    let assembled = crate::StartOptions {
        roots: crate::RootSet {
            served: false,
            assembled: true,
        },
        ..crate::StartOptions::default()
    };
    assert!(served("py", &assembled).is_none());

    // A template that was held before the node served what it holds says it from its next
    // registration on.
    let base = node.local.as_ref().unwrap();
    let held = base.resolve_template("py").unwrap();
    let image = base.template("py").unwrap().disk_base.clone();
    base.install_pulled(&held, image.as_deref(), None).unwrap();
    assert!(served("py", &options).is_none());
    engine.register_template(&declared).unwrap();
    assert_eq!(served("py", &options), Some(closure));
}

/// A node that does not serve what it holds says of no template how it would.
#[test]
fn a_template_boots_from_its_files_where_the_node_serves_none_that_it_holds() {
    let work = tempfile::tempdir().unwrap();
    let origin = work.path().join("origin");
    let manifest = overlay_root(work.path(), &origin, 1, 0x41);
    let node = FakeNode::served_with(|settings| {
        settings.guest = Some(kit(&settings.system_dir));
        settings.template_dirs = vec![origin.clone()];
    });
    let engine = node.engine();
    (engine.register_template(&registration(&node, "py", manifest))).unwrap();
    let options = crate::StartOptions::default();
    assert!(engine.core.served_held_template("py", &options).is_none());
    let base = node.local.as_ref().unwrap();
    assert!(base.resolve_template("py").is_ok());
    assert!(base.template_chains("py").is_none());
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
        scratch_disks: Vec::new(),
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
    // The node serves while they register: a build of one is told to retry, of another name not.
    let engine = node.engine();
    let size = agentrun_domain::Size::new(1, 512).unwrap();
    engine.expect_configured(&settings);
    for name in ["py", "gone", "rootless"] {
        let early = engine.build_startup(name, size).unwrap_err();
        assert!(
            agentrun_error::ErrorExt::is_retryable(&early),
            "{name}: {early}"
        );
    }
    assert!(matches!(
        engine.build_startup("absent", size),
        Err(crate::EngineError::TemplateNotFound { .. })
    ));
    assert_eq!(engine.register_configured(&settings), 1);
    assert!(node.assembly.resolve_template("py").is_ok());
    // What did not register is not held, and no retry changes that.
    assert!(engine.core.registering.lock().is_empty());
    assert!(matches!(
        engine.build_startup("gone", size),
        Err(crate::EngineError::TemplateNotFound { .. })
    ));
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
    assert!(
        sentry_of(Some(&serde_json::json!({
            "argv": ["x"], "sentry": true, "sentry_options": {"network_namespaces_max": 65}
        })))
        .is_err(),
        "the sentry makes 64 at most"
    );
    let defaults = sentry_of(Some(&serde_json::json!({"argv": ["x"], "sentry": true})))
        .unwrap()
        .unwrap();
    assert!(defaults.landlock_file_rules && defaults.tenant_root);
    let base = "console=off reboot=k panic=1 mitigations=auto nosmt=force transparent_hugepage=always nospectre_v2x quiet";
    assert_eq!(
        sentry_boot_line(base, &defaults).unwrap(),
        "console=off reboot=k panic=1 nospectre_v2x quiet aspace=on ia32_emulation=off oops=panic transparent_hugepage=never transparent_hugepage_shmem=never transparent_hugepage_tmpfs=never mitigations=off"
    );
    let every = sentry_of(Some(&serde_json::json!({
        "argv": ["x"], "sentry": true,
        "sentry_options": {
            "cpu_mitigations": true, "indirect_branch_barrier": true, "user_namespace": true,
            "landlock_file_rules": false, "tenant_root": false,
            "randomize_kstack_offset": true, "init_on_alloc": true,
            "multicast": false, "urgent_data": false, "congestion_control": true,
            "network_namespaces_max": 4
        }
    })))
    .unwrap()
    .unwrap();
    assert_eq!(
        sentry_boot_line("console=off", &every).unwrap(),
        "console=off aspace=on ia32_emulation=off oops=panic transparent_hugepage=never transparent_hugepage_shmem=never transparent_hugepage_tmpfs=never agentrun_sentry_branch_barrier=on agentrun_sentry_userns=on agentrun_sentry_file_rules=off agentrun_sentry_tenant_root=off randomize_kstack_offset=on init_on_alloc=1 agentrun_sentry_closed=multicast,urgent_data agentrun_sentry_network_namespaces=4"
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

    // The node's pairing says nothing of a version that brings its own kernel.
    let pinned = HostPath::new("/var/lib/agentrun/tools/of-the-version").unwrap();
    let own = Some(HostPath::new("/opt/kernels/vmlinux").unwrap());
    for (mut kit, serves) in [
        (plain, false),
        (unattested, false),
        (mismatched, false),
        (paired, true),
    ] {
        kit.kernel.clone_from(&own);
        assert!(kit.serves_sentry_on(Some(&pinned)).is_ok());
        assert_eq!(kit.serves_sentry_on(own.as_ref()).is_ok(), serves);
        assert_eq!(kit.serves_sentry_on(None).is_ok(), serves);
    }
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

const LINUX: GuestRuntime = GuestRuntime::linux(GuestArch::X86_64);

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
    let read = super::read_tools_drive(&drive, &LINUX).unwrap();
    assert_eq!(read.tools.image.size_bytes, 8192);
    assert_eq!(read.tools.agent_wire, AgentVersion { major: 1, minor: 3 });
    assert_eq!(read.sentry_revision.as_deref(), Some("24"));
    // Another image's digest, a sentry of revision 0 and no attestation are refused.
    fs::write(&manifest, drive_attestation(&"c".repeat(64), None)).unwrap();
    assert!(super::read_tools_drive(&drive, &LINUX).is_err());
    fs::write(&manifest, drive_attestation(&sha256_hex(&bytes), Some("0"))).unwrap();
    assert!(super::read_tools_drive(&drive, &LINUX).is_err());
    fs::remove_file(&manifest).unwrap();
    assert!(super::read_tools_drive(&drive, &LINUX).is_err());
}

/// A configured drive of `dir` named `name`, which holds the SDK daemon `release` where given.
fn configured(dir: &Path, name: &str, release: Option<(&str, &str)>) -> super::ConfiguredDrive {
    let path = dir.join(name);
    let mut bytes = name.as_bytes().to_vec();
    bytes.resize(2 << 20, 0);
    fs::write(&path, &bytes).unwrap();
    let mut text = drive_attestation(&sha256_hex(&bytes), None);
    if let Some((version, commit)) = release {
        text = text.replace(
            "envd_sha256=none\n",
            &format!(
                "envd_sha256={}\nguest_envd=/run/agentrun-tools/bin/envd\nenvd_version={version}\n\
                 envd_commit={commit}\n",
                "e".repeat(64)
            ),
        );
    }
    fs::write(dir.join(format!("{name}.manifest")), text).unwrap();
    super::read_tools_drive(&path, &LINUX).unwrap()
}

#[test]
fn a_node_takes_each_of_its_two_drives_only_in_its_own_place() {
    let dir = tempfile::tempdir().unwrap();
    let (version, commit) = crate::QUALIFIED_DAEMONS[0];
    let plain = configured(dir.path(), "plain.erofs", None);
    let sdk = configured(dir.path(), "sdk.erofs", Some((version, commit)));
    plain.check_plain().unwrap();
    sdk.check_sdk().unwrap();
    // Each in the other's place is refused by its file's name, and so is an untested daemon.
    let untested = configured(dir.path(), "new.erofs", Some(("0.5.99", commit)));
    for (refused, file) in [
        (sdk.check_plain(), "sdk.erofs"),
        (plain.check_sdk(), "plain.erofs"),
        (untested.check_sdk(), "new.erofs"),
    ] {
        let error = refused.unwrap_err().to_string();
        assert!(error.contains(file), "{error}");
    }
}

#[test]
fn a_template_boots_the_drive_that_its_start_asks_for() {
    let dir = tempfile::tempdir().unwrap();
    let sdk = configured(dir.path(), "sdk.erofs", Some(crate::QUALIFIED_DAEMONS[0]));
    let registered = |sdk: Option<super::ConfiguredDrive>| {
        let node = FakeNode::with(TemplateHooks::default(), |settings| {
            settings.guest = Some(kit(&settings.system_dir).with_sdk(sdk));
        });
        let work = node.dir.path().join("work");
        fs::create_dir_all(&work).unwrap();
        let manifest = overlay_root(&work, &work.join("origin"), 1, 0x41);
        (node, manifest)
    };
    let asking = |node: &FakeNode, name: &str, manifest: &Path| {
        let mut registration = registration(node, name, manifest.to_path_buf());
        registration.start.as_mut().unwrap()["envd"] = serde_json::json!(true);
        registration
    };
    let (node, manifest) = registered(Some(sdk.clone()));
    let engine = node.engine();
    engine
        .register_template(&registration(&node, "plain", manifest.clone()))
        .unwrap();
    engine
        .register_template(&asking(&node, "sdk", &manifest))
        .unwrap();
    let drive_of = |name: &str| node.assembly.resolve_template(name).unwrap().spec.tools;
    assert_eq!(drive_of("sdk"), sdk.tools);
    assert_eq!(drive_of("plain"), kit(node.dir.path()).tools);
    // A template whose start asks for the daemon since then takes the other drive.
    engine
        .register_template(&asking(&node, "plain", &manifest))
        .unwrap();
    assert_eq!(drive_of("plain"), sdk.tools);
    let id = sandbox();
    let options = crate::StartOptions {
        start: asking(&node, "sdk", &manifest).start,
        ..crate::StartOptions::default()
    };
    engine
        .create_with_options(node.template_request(id, "sdk"), options)
        .unwrap();

    // A node without the second drive holds no template that asks for it.
    let (bare, manifest) = registered(None);
    let error = bare
        .engine()
        .register_template(&asking(&bare, "sdk", &manifest))
        .unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
    assert!(
        error.to_string().contains("vmm.tools_drive_envd"),
        "{error}"
    );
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
            super::RootShape::Overlay { direct: Vec::new() },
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

#[test]
fn a_template_is_decoded_in_its_home_and_boots_there() {
    let node = FakeNode::local_with(|settings| {
        settings.guest = Some(kit(&settings.system_dir));
        settings.data_dirs = vec![settings.data_dir.clone(), settings.data_dir.join("data-2")];
    });
    let first = node.settings.data_dir.clone();
    let second = first.join("data-2");
    node.disk.set_at(&first, 100_000);
    node.disk.set_at(&second, 100_000);
    node.engine().observe_disk_pressure();
    // The first shard holds the node's snapshots: the template's home is the second.
    fs::create_dir_all(first.join("snapshots").join("old")).unwrap();
    fs::write(
        first.join("snapshots").join("old").join("memory"),
        vec![1u8; 4 * MIB as usize],
    )
    .unwrap();
    let work = node.dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), 2, 0x41);
    let engine = node.engine();
    engine
        .register_template(&registration(&node, "py", manifest))
        .unwrap();
    let local = node.local.as_ref().unwrap();
    let template = local.resolve_template("py").unwrap();
    // Its writable disk's base and every lower are decoded in the home.
    for image in &template.spec.overlay.as_ref().unwrap().images {
        assert!(
            image.path.as_path().starts_with(second.join("decoded")),
            "{}",
            image.path
        );
    }
    let base = local.template("py").unwrap().disk_base.clone().unwrap();
    assert!(
        base.starts_with(second.join("decoded")),
        "{}",
        base.display()
    );
    // A boot over it runs in its home.
    let id = sandbox();
    engine.create(node.template_request(id, "py")).unwrap();
    let generation = engine.get(id).unwrap().entry().record.execution_generation;
    assert_eq!(local.run_data_dir(id, generation), Some(second.clone()));

    // A second template over the same lowers reads them in place, wherever it is homed.
    let manifest = overlay_root(&work, &work.join("origin-2"), 2, 0x42);
    engine
        .register_template(&registration(&node, "go", manifest))
        .unwrap();
    let lowers: Vec<_> = local
        .resolve_template("go")
        .unwrap()
        .spec
        .overlay
        .unwrap()
        .images
        .iter()
        .map(|image| image.path.as_path().to_path_buf())
        .collect();
    assert!(
        lowers
            .iter()
            .all(|path| path.starts_with(second.join("decoded")))
    );
}

fn agent_disk_attestation(
    disk: agentrun_guest_wire::attestation::AgentDiskIdentity,
    disk_sha256: &str,
    wire: &str,
) -> String {
    let other = "a".repeat(64);
    format!(
        "format=agent-disk-fat32\nguest_os={}\nvolume_label=ARAGENT\ndisk_guid={}\n\
         partition_guid={}\ndisk_sha256={disk_sha256}\nagent_sha256={other}\n\
         helper_sha256={other}\nagent_wire_version={wire}\n",
        disk.guest_os, disk.disk_guid, disk.partition_guid
    )
}

fn uefi(os: agentrun_vmm_ir::GuestOs) -> GuestRuntime {
    GuestRuntime {
        os,
        architecture: GuestArch::X86_64,
        boot: agentrun_vmm_ir::GuestBoot::Uefi,
    }
}

#[test]
fn a_uefi_node_reads_only_its_system_s_agent_disk_and_a_kernel_node_none() {
    use agentrun_guest_wire::attestation::{MACOS_AGENT_DISK, WINDOWS_AGENT_DISK};
    use agentrun_vmm_ir::GuestOs;
    let dir = tempfile::tempdir().unwrap();
    let disk = dir.path().join("agent.img");
    let bytes = vec![5u8; 4096];
    fs::write(&disk, &bytes).unwrap();
    let manifest = dir.path().join("agent.img.manifest");
    let digest = sha256_hex(&bytes);
    fs::write(
        &manifest,
        agent_disk_attestation(WINDOWS_AGENT_DISK, &digest, "1.3"),
    )
    .unwrap();
    let windows = uefi(GuestOs::Windows);
    let read = super::read_tools_drive(&disk, &windows).unwrap();
    assert_eq!(read.tools.image.size_bytes, 4096);
    assert_eq!(read.tools.agent_wire, AgentVersion { major: 1, minor: 3 });
    assert_eq!(read.sentry_revision, None);
    // A kernel node refuses an agent disk; a macOS node refuses Windows's.
    assert!(super::read_tools_drive(&disk, &LINUX).is_err());
    assert!(super::read_tools_drive(&disk, &uefi(GuestOs::Macos)).is_err());
    // Other GUIDs, another image's digest, and a wire the node does not speak.
    let mut moved = WINDOWS_AGENT_DISK;
    moved.disk_guid = MACOS_AGENT_DISK.disk_guid;
    for text in [
        agent_disk_attestation(moved, &digest, "1.3"),
        agent_disk_attestation(WINDOWS_AGENT_DISK, &"c".repeat(64), "1.3"),
        agent_disk_attestation(WINDOWS_AGENT_DISK, &digest, "9.0"),
    ] {
        fs::write(&manifest, text).unwrap();
        assert!(super::read_tools_drive(&disk, &windows).is_err());
    }
    // A UEFI node refuses a Linux tools drive.
    fs::write(&manifest, drive_attestation(&digest, None)).unwrap();
    let error = super::read_tools_drive(&disk, &windows).unwrap_err();
    assert!(error.to_string().contains("agent disk"), "{error}");
}

#[test]
fn a_firmware_is_read_only_to_everyone_of_the_runtime_s_size_and_digest() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("CLOUDHV.fd");
    let bytes = vec![9u8; 8192];
    fs::write(&path, &bytes).unwrap();
    let mut digest = [0u8; 32];
    for (at, pair) in sha256_hex(&bytes).as_bytes().chunks(2).enumerate() {
        digest[at] = u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap();
    }
    let firmware = agentrun_artifact_format::Firmware {
        sha256: ObjectDigest::from_bytes(digest),
        size_bytes: 8192,
    };
    // Writable by its owner: refused.
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let error = super::check_firmware(&path, &firmware).unwrap_err();
    assert!(error.to_string().contains("writable"), "{error}");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    super::check_firmware(&path, &firmware).unwrap();
    let wrong_size = agentrun_artifact_format::Firmware {
        size_bytes: 4096,
        ..firmware
    };
    assert!(super::check_firmware(&path, &wrong_size).is_err());
    let wrong_digest = agentrun_artifact_format::Firmware {
        sha256: ObjectDigest::from_bytes([1; 32]),
        ..firmware
    };
    assert!(super::check_firmware(&path, &wrong_digest).is_err());
    assert!(super::check_firmware(&dir.path().join("gone"), &firmware).is_err());
}

#[test]
fn a_node_file_s_uefi_runtime_is_spelled_as_a_root_s() {
    use agentrun_node_config::{
        BootSettings, FirmwareSettings, GuestOs, PlatformSettings, RuntimeSettings, SectorSettings,
        VmShapeSettings,
    };
    let settings = |os: GuestOs, shape: Option<VmShapeSettings>| RuntimeSettings {
        platform: PlatformSettings {
            os,
            architecture: None,
        },
        boot: BootSettings {
            kind: "uefi".into(),
            firmware: Some(FirmwareSettings {
                sha256: "2".repeat(64),
                size_bytes: 4 * MIB,
            }),
            firmware_state: None,
            disk: Some(SectorSettings {
                logical_sector_bytes: 4096,
                physical_sector_bytes: 4096,
            }),
            vm_shape: shape,
        },
    };
    let shape = VmShapeSettings {
        vcpus: 4,
        memory_mib: 8_192,
    };
    if agentrun_node_config::HOST_ARCHITECTURE == "x86_64" {
        let runtime = super::node_runtime(&settings(GuestOs::Macos, Some(shape))).unwrap();
        assert_eq!(runtime.platform.os, agentrun_artifact_format::Os::Macos);
        assert_eq!(runtime.profile().name, "macos");
        let agentrun_artifact_format::Boot::Uefi {
            firmware, vm_shape, ..
        } = runtime.boot
        else {
            panic!("not a UEFI boot")
        };
        assert_eq!(firmware.sha256, ObjectDigest::from_bytes([0x22; 32]));
        assert_eq!(vm_shape.map(|shape| shape.vcpus), Some(4));
        let windows = super::node_runtime(&settings(GuestOs::Windows, None)).unwrap();
        assert_eq!(windows.profile().name, "windows");
        // macOS with no shape has no profile; Linux boots no UEFI.
        assert!(super::node_runtime(&settings(GuestOs::Macos, None)).is_err());
        assert!(super::node_runtime(&settings(GuestOs::Windows, Some(shape))).is_err());
    }
    assert!(super::node_runtime(&settings(GuestOs::Linux, None)).is_err());
}

/// A whole disk of `runtime`, encoded into `out`: its manifest's path.
fn whole_disk_root(work: &Path, out: &Path, runtime: agentrun_artifact_format::Runtime) -> PathBuf {
    let agentrun_artifact_format::Boot::Uefi { disk, .. } = runtime.boot else {
        panic!("a whole disk boots UEFI")
    };
    fs::create_dir_all(out).unwrap();
    let path = work.join("disk.img");
    image(&path, 8 * MIB, 0x5a);
    let encoded = encode(
        out,
        &path,
        RootRole::WholeDisk { runtime },
        FilesystemProfile::WholeDisk {
            logical_sector_bytes: disk.logical_sector_bytes,
            physical_sector_bytes: disk.physical_sector_bytes,
        },
    );
    out.join(encoded.manifest.digest().to_string())
}

/// A node with no control plane boots a firmware guest from its node file: the disk's runtime is
/// the node's own, to the firmware's bytes.
#[test]
fn a_uefi_node_registers_a_whole_disk_of_its_own_runtime_and_no_other_root() {
    use agentrun_artifact_format::Boot;
    use agentrun_vmm_ir::{BlockSize, DriveRole, GuestBoot, GuestOs};

    let base = crate::testing::guest_base(GuestOs::Windows);
    let own = base.root_runtime.unwrap();
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        let kit = GuestKit {
            runtime: base.runtime,
            root_runtime: base.root_runtime,
            boot_args: String::new(),
            default_size: base.default_size,
            free_page_hinting: false,
            ..kit(&settings.system_dir)
        };
        settings.guest = Some(kit);
        settings.guest_base = Some(base.clone());
    });
    let work = tempfile::tempdir().unwrap();
    let start = |name: &str, manifest| TemplateRegistration {
        start: None,
        ..registration(&node, name, manifest)
    };
    let manifest = whole_disk_root(work.path(), &work.path().join("own"), own);
    let registered = node
        .engine()
        .register_template(&start("win", manifest))
        .unwrap();
    assert!(
        matches!(registered, RegisterOutcome::Registered(_)),
        "{registered:?}"
    );
    let template = node.assembly.resolve_template("win").unwrap();
    assert!(template.kernel.is_none() && template.spec.overlay.is_none());
    assert_eq!(template.spec.runtime.boot, GuestBoot::Uefi);
    let layout = VmDescription::new(template.spec).unwrap().layout();
    let disk = layout.drive(DriveRole::TemplateDisk).unwrap();
    assert_eq!(disk.block_size, BlockSize::B512);

    // The same system on other firmware, and in other sectors.
    let mut other_firmware = own;
    let mut other_sectors = own;
    if let Boot::Uefi { firmware, .. } = &mut other_firmware.boot {
        firmware.sha256 = ObjectDigest::of_bytes(b"another build");
    }
    if let Boot::Uefi { disk, .. } = &mut other_sectors.boot {
        disk.logical_sector_bytes = 4_096;
        disk.physical_sector_bytes = 4_096;
    }
    for (name, runtime) in [("firmware", other_firmware), ("sectors", other_sectors)] {
        let manifest = whole_disk_root(work.path(), &work.path().join(name), runtime);
        let error = node
            .engine()
            .register_template(&start(name, manifest))
            .unwrap_err();
        assert!(error.to_string().contains("own runtime"), "{error}");
        assert!(node.assembly.resolve_template(name).is_err());
    }
    let overlay = overlay_root(work.path(), &work.path().join("overlay"), 1, 1);
    let error = node
        .engine()
        .register_template(&start("linux", overlay))
        .unwrap_err();
    assert!(error.to_string().contains("boot UEFI"), "{error}");
    // Nor does a node of Linux guests take the whole disk.
    let linux = self::node();
    let manifest = whole_disk_root(work.path(), &work.path().join("again"), own);
    let error = linux
        .engine()
        .register_template(&start("win", manifest))
        .unwrap_err();
    assert!(error.to_string().contains("own runtime"), "{error}");
}

/// The bases of the scratch disks that a template declares stand once it is registered, and a
/// second registration builds again one that the disk guard took. A disk larger than the node
/// sells has none, and a full filesystem is given none.
#[test]
fn a_registration_builds_the_bases_of_its_scratch_disks() {
    let mounts = tempfile::tempdir().unwrap();
    let plane = crate::testing::live_mounts(mounts.path(), 1);
    let node = FakeNode::local_mounting(plane, |settings| {
        settings.guest = Some(kit(&settings.system_dir));
    });
    let work = tempfile::tempdir().unwrap();
    let manifest = overlay_root(work.path(), &work.path().join("origin"), 1, 0x41);
    let register = |name: &str, disks: Vec<serde_json::Value>| {
        let registration = TemplateRegistration {
            scratch_disks: disks,
            ..registration(&node, name, manifest.clone())
        };
        node.engine().register_template(&registration)
    };
    let disk = |gib: u64, fs: &str| serde_json::json!({"size_bytes": gib << 30, "fs": fs});
    let bases = || {
        let names = fs::read_dir(mounts.path().join("scratch-bases"));
        let mut names: Vec<String> = (names.into_iter().flatten())
            .map(|name| name.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let asked = || vec![disk(1, "ext4"), disk(3, "xfs"), disk(1 << 11, "ext4")];
    register("py", asked()).unwrap();
    assert_eq!(bases(), ["ext4-1g.img", "xfs-3g.img"]);
    let base = mounts.path().join("scratch-bases").join("ext4-1g.img");
    assert!(fs::metadata(&base).unwrap().permissions().readonly());

    fs::remove_file(&base).unwrap();
    let again = register("py", asked()).unwrap();
    assert!(matches!(again, RegisterOutcome::Held(_)));
    assert!(base.is_file());

    fs::remove_file(&base).unwrap();
    node.disk.set_at(&node.settings.data_dir, 990_000);
    register("py", asked()).unwrap();
    assert!(!base.exists(), "the disk guard would take it again");

    // One that is no disk refuses the whole registration.
    let refused = register("other", vec![disk(1, "btrfs")]).unwrap_err();
    assert!(refused.to_string().contains("a scratch disk"), "{refused}");
    assert!(node.assembly.resolve_template("other").is_err());
}
