#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_launch::{RefusalCode, RefusalSubject};
use agentrun_node_store::NodeState;

use super::TemplateDisk;
use crate::EngineError;
use crate::subsystems::{RemoteFile, StartAssembly, chain_documents};
use crate::testing::{FakeNode, mutation, sandbox};

const PULLED: &str = "t0a1b2c3/pulled:1";
const ORIGIN: &str = "origin-1";

fn refusal(error: &EngineError) -> (RefusalCode, Option<RefusalSubject>) {
    let refusal = error
        .refusal()
        .unwrap_or_else(|| panic!("not a refusal: {error}"));
    (refusal.code(), refusal.subject().cloned())
}

#[test]
fn a_template_the_node_does_not_hold_is_pulled_then_booted() {
    let node = FakeNode::local();
    let pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Holes);
    let id = sandbox();
    let created = node
        .engine()
        .create_pulling(node.template_request(id, PULLED), pull.clone())
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    // The node holds it now, its record read again after a restart: a second create pulls
    // nothing.
    let local = node.local.as_ref().unwrap();
    assert_eq!(local.resolve_template(PULLED).unwrap(), pull.template);
    let again = sandbox();
    node.engine()
        .create_pulling(node.template_request(again, PULLED), pull)
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
}

#[test]
fn a_chained_template_disk_is_decoded_into_the_decoded_store() {
    let node = FakeNode::local();
    let (disk, shown) = node.publish_chain(1 << 30, 1, false);
    let pull = node.template_pull(
        PULLED,
        ORIGIN,
        TemplateDisk::Chain {
            document: disk.document,
        },
    );
    let id = sandbox();
    node.engine()
        .create_pulling(node.template_request(id, PULLED), pull)
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    let base = node
        .local
        .as_ref()
        .unwrap()
        .template(PULLED)
        .unwrap()
        .disk_base
        .clone()
        .unwrap();
    assert!(base.starts_with(node.dir.path().join("decoded")));
    assert_eq!(std::fs::metadata(&base).unwrap().len(), 1 << 30);
    let bytes = std::fs::read(&base).unwrap();
    assert!(
        bytes[..shown.len()] == shown[..],
        "the image reads as the chain"
    );
    let leftovers: Vec<_> = std::fs::read_dir(node.dir.path().join("decoded"))
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn an_image_disk_is_fetched_once_into_the_decoded_store() {
    let node = FakeNode::local();
    let path = node.dir.path().join("origin-image");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(1 << 30).unwrap();
    node.remote
        .objects
        .lock()
        .insert("sha256:image".to_owned(), path);
    let image = RemoteFile {
        digest: "sha256:image".to_owned(),
        size: 1 << 30,
        name: String::new(),
        source: None,
    };
    let pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Image(image));
    node.engine()
        .create_pulling(node.template_request(sandbox(), PULLED), pull)
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    let base = node
        .local
        .as_ref()
        .unwrap()
        .template(PULLED)
        .unwrap()
        .disk_base
        .clone()
        .unwrap();
    assert_eq!(
        base,
        node.dir.path().join("decoded").join("sha256-image.img")
    );
}

#[test]
fn a_template_of_another_origin_is_infeasible_before_any_place() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.durable_origin = Some(ORIGIN.to_owned());
    });
    let pull = node.template_pull(PULLED, "origin-2", TemplateDisk::Holes);
    let error = node
        .engine()
        .create_pulling(node.template_request(sandbox(), PULLED), pull)
        .unwrap_err();
    assert_eq!(
        refusal(&error),
        (
            RefusalCode::NodeInfeasible,
            Some(RefusalSubject::Origin("origin-2".to_owned()))
        )
    );
}

#[test]
fn a_start_that_allows_no_served_root_pulls_nothing() {
    let node = FakeNode::new();
    let pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Holes);
    let options = crate::StartOptions {
        roots: crate::RootSet {
            served: false,
            assembled: true,
        },
        ..crate::StartOptions::default()
    };
    let error = node
        .engine()
        .create_pulling_with(node.template_request(sandbox(), PULLED), pull, options)
        .unwrap_err();
    assert_eq!(
        refusal(&error),
        (
            RefusalCode::NodeInfeasible,
            Some(RefusalSubject::RootRealization("assembled".to_owned()))
        )
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
}

#[test]
fn an_object_the_origin_lacks_is_a_node_fault_and_writes_nothing() {
    let node = FakeNode::new();
    let image = RemoteFile {
        digest: "sha256:missing".to_owned(),
        size: 1 << 30,
        name: String::new(),
        source: None,
    };
    let pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Image(image));
    let id = sandbox();
    let error = node
        .engine()
        .create_pulling(node.template_request(id, PULLED), pull)
        .unwrap_err();
    assert_eq!(refusal(&error).0, RefusalCode::NodeFault);
    assert!(node.engine().get(id).is_err());
    assert!(node.assembly.pulled.lock().is_empty());
}

#[test]
fn starts_of_one_template_share_its_pull() {
    let node = Arc::new(FakeNode::with(Default::default(), |_| {}));
    let path = node.dir.path().join("origin-image");
    std::fs::write(&path, b"image").unwrap();
    node.remote
        .objects
        .lock()
        .insert("sha256:image".to_owned(), path);
    *node.remote.delay.lock() = Duration::from_millis(200);
    let image = RemoteFile {
        digest: "sha256:image".to_owned(),
        size: 5,
        name: String::new(),
        source: None,
    };
    let pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Image(image));
    let starts: Vec<_> = (0..3)
        .map(|_| {
            let node = Arc::clone(&node);
            let pull = pull.clone();
            std::thread::spawn(move || {
                node.engine()
                    .create_pulling(node.template_request(sandbox(), PULLED), pull)
                    .map(|created| created.sandbox.state())
            })
        })
        .collect();
    for start in starts {
        assert_eq!(start.join().unwrap().unwrap(), NodeState::Running);
    }
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1, "one pull");
    assert_eq!(node.assembly.pulled.lock().len(), 1);
}

#[test]
fn a_pull_that_finds_every_place_of_its_origin_taken_is_busy() {
    let node = Arc::new(FakeNode::with(Default::default(), |settings| {
        settings.template_pulls = 1;
    }));
    *node.remote.delay.lock() = Duration::from_millis(300);
    let first = {
        let node = Arc::clone(&node);
        std::thread::spawn(move || {
            let pull = node.template_pull("t0a1b2c3/first:1", ORIGIN, TemplateDisk::Holes);
            let path = node.dir.path().join("origin-first");
            std::fs::write(&path, b"x").unwrap();
            node.remote
                .objects
                .lock()
                .insert("sha256:first".to_owned(), path);
            let mut pull = pull;
            pull.disk = TemplateDisk::Image(RemoteFile {
                digest: "sha256:first".to_owned(),
                size: 1,
                name: String::new(),
                source: None,
            });
            node.engine()
                .create_pulling(node.template_request(sandbox(), "t0a1b2c3/first:1"), pull)
        })
    };
    std::thread::sleep(Duration::from_millis(100));
    let mut second = node.template_pull("t0a1b2c3/second:1", ORIGIN, TemplateDisk::Holes);
    second.disk = TemplateDisk::Image(RemoteFile {
        digest: "sha256:second".to_owned(),
        size: 1,
        name: String::new(),
        source: None,
    });
    let error = node
        .engine()
        .create_pulling(
            node.template_request(sandbox(), "t0a1b2c3/second:1"),
            second,
        )
        .unwrap_err();
    assert_eq!(
        refusal(&error),
        (
            RefusalCode::NodeBusy,
            Some(RefusalSubject::Origin(ORIGIN.to_owned()))
        )
    );
    assert_eq!(
        agentrun_error::ErrorExt::retry_after(&error),
        Some(Duration::from_secs(1))
    );
    first.join().unwrap().unwrap();
}

#[test]
fn a_held_template_starts_no_pull() {
    let node = FakeNode::new();
    let pull = node.template_pull(crate::testing::TEMPLATE, ORIGIN, TemplateDisk::Holes);
    let id = sandbox();
    node.engine()
        .create_pulling(node.boot_request(id), pull)
        .unwrap();
    assert!(node.assembly.pulled.lock().is_empty());
}

/// A held template's tools file can leave the pool while no push and no sandbox keeps it: the
/// next start that names it holds it again before it boots, and one that finds it held
/// fetches nothing.
#[test]
fn a_start_of_a_held_template_holds_again_the_tools_file_the_pool_let_go() {
    let node = FakeNode::local();
    let image = crate::testing::image_chain(b"image");
    let (served, pin, _layer) = served_pull(&node, &image, b"tools image");
    let mut pull = node.template_pull(crate::testing::TEMPLATE, ORIGIN, TemplateDisk::Holes);
    pull.pool = served.pool;
    let engine = node.engine();
    engine
        .create_pulling(node.boot_request(sandbox()), pull.clone())
        .unwrap();
    assert!(pin.path(node.dir.path()).exists());
    let fetched = node.remote.fetches.load(Ordering::SeqCst);
    engine
        .create_pulling(node.boot_request(sandbox()), pull.clone())
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), fetched);

    std::fs::remove_file(pin.path(node.dir.path())).unwrap();
    engine
        .create_pulling(node.boot_request(sandbox()), pull.clone())
        .unwrap();
    assert!(pin.path(node.dir.path()).exists());
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), fetched + 1);

    // A restore over the template holds it the same way.
    std::fs::remove_file(pin.path(node.dir.path())).unwrap();
    engine
        .pull_for_restore(&pull, Duration::from_secs(5))
        .unwrap();
    assert!(pin.path(node.dir.path()).exists());
}

/// A paused sandbox of a template that pins its kernel may boot its disks again with it: the pool
/// keeps the kernel while the sandbox lives, and lets it go after.
#[test]
fn the_pool_keeps_the_kernel_a_live_sandbox_s_template_pins() {
    let node = FakeNode::local();
    let image = crate::testing::image_chain(b"image");
    let (served, kernel, _layer) = served_pull(&node, &image, b"a retired kernel");
    let mut pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Holes);
    pull.pool = served.pool;
    let path = kernel.path(node.dir.path());
    pull.template.kernel = Some(agentrun_vmm_ir::HostPath::from_path(&path).unwrap());
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_pulling(node.template_request(id, PULLED), pull)
        .unwrap();
    assert!(path.exists());
    engine.evict_tools_pool(&[], Duration::ZERO);
    assert!(path.exists(), "a live sandbox's template pins it");

    engine.kill(id, mutation()).unwrap();
    engine.evict_tools_pool(&[], Duration::ZERO);
    assert!(!path.exists(), "nothing keeps it");
}

/// A boot that starts no pull names its files by the template's reference alone: the pool holds
/// again the tools image and the kernel it let go, at the copies the reference names, once among
/// the boots that ask at once, and files that stand are not fetched.
#[test]
fn a_boot_of_a_held_template_holds_the_files_its_reference_pins() {
    let node = FakeNode::local();
    let served = |bytes: &[u8], copy: &str| {
        let path = node.dir.path().join(format!("origin-{copy}"));
        std::fs::write(&path, bytes).unwrap();
        let pin = crate::entry::registered::PoolPin {
            digest: agentrun_identity::ObjectDigest::of_bytes(bytes),
            size: u64::try_from(bytes.len()).unwrap(),
            copy: Some(copy.to_owned()),
        };
        node.remote.objects.lock().insert(pin.key(), path);
        pin
    };
    let tools = served(b"a retired tools image", &"a".repeat(32));
    let kernel = served(b"a retired kernel", &"b".repeat(32));
    let reference = |format: &str| -> agentrun_internal_api::models::RegisteredTemplateRef {
        serde_json::from_value(serde_json::json!({
            "artifact_id": "art1-t0a1b2c3-fedcba9876543210fedcba9876543210",
            "manifest_digest": format!("sha256:{}", "c".repeat(64)),
            "origin": ORIGIN,
            "backend": "simulated",
            "startups": [],
            "level": "head",
            "flat_disk": false,
            "flat_memory": false,
            "tools": {
                "system": "linux",
                "architecture": "x86_64",
                "flavor": "plain",
                "digest": tools.digest.to_string(),
                "size_bytes": tools.size,
                "format": format,
                "agent_wire": "1.0",
                "copy": tools.copy,
            },
            "kernels": [{
                "architecture": "x86_64",
                "backend": "firecracker",
                "virt": "hardware",
                "digest": kernel.digest.to_string(),
                "size_bytes": kernel.size,
                "release": "6.1.0",
                "copy": kernel.copy,
            }],
        }))
        .unwrap()
    };
    let engine = node.engine();
    let budget = Duration::from_secs(5);
    let linux = reference("tools-erofs");
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| engine.hold_pinned_files(&linux, budget).unwrap());
        }
    });
    assert!(tools.path(node.dir.path()).exists());
    assert!(kernel.path(node.dir.path()).exists());
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 2);

    // Only the file that left is fetched.
    std::fs::remove_file(tools.path(node.dir.path())).unwrap();
    engine.hold_pinned_files(&linux, budget).unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 3);

    // A firmware guest boots its agent disk: the kernel it never opens is not fetched.
    std::fs::remove_file(kernel.path(node.dir.path())).unwrap();
    engine
        .hold_pinned_files(&reference("agent-disk-fat32"), budget)
        .unwrap();
    assert!(!kernel.path(node.dir.path()).exists());

    // A file the origin does not serve fails the boot at that origin, before any VMM starts.
    node.remote.objects.lock().clear();
    let error = engine.hold_pinned_files(&linux, budget).unwrap_err();
    assert_eq!(
        refusal(&error),
        (
            RefusalCode::NodeFault,
            Some(RefusalSubject::Origin(ORIGIN.to_owned()))
        )
    );
}

#[test]
fn files_held_ahead_of_a_start_are_not_fetched_again_by_its_pull() {
    let node = FakeNode::local();
    let (disk, _) = node.publish_chain(1 << 30, 1, false);
    let root = crate::RegisteredRoot {
        template: crate::RegisteredTemplate {
            artifact: PULLED.to_owned(),
            manifest: agentrun_identity::ContentDigest::of_bytes(b"manifest"),
            origin: ORIGIN.to_owned(),
            root_key: "objects/root.1".to_owned(),
            copies: std::collections::BTreeMap::new(),
            lower_manifests: Vec::new(),
            tools: None,
            kernels: Vec::new(),
            start_vm: None,
        },
        root: disk.document.clone(),
        images: Vec::new(),
    };
    super::hold_registered_files(node.remote.as_ref(), node.dir.path(), &root, u64::MAX).unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    // Held again: nothing is fetched.
    super::hold_registered_files(node.remote.as_ref(), node.dir.path(), &root, u64::MAX).unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    // The template is not installed by the hold; its first start installs it, fetching nothing.
    assert!(!node.engine().holds_template(PULLED));
    let pull = node.template_pull(
        PULLED,
        ORIGIN,
        TemplateDisk::Chain {
            document: disk.document,
        },
    );
    node.engine()
        .create_pulling(node.template_request(sandbox(), PULLED), pull)
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert!(node.engine().holds_template(PULLED));
}

#[test]
fn a_restore_pulls_the_template_its_checkpoint_lies_over_once() {
    let node = FakeNode::local();
    let pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Holes);
    let engine = node.engine();
    engine
        .pull_for_restore(&pull, Duration::from_secs(5))
        .unwrap();
    // The node holds the template now: a second restore pulls nothing.
    let local = node.local.as_ref().unwrap();
    assert_eq!(local.resolve_template(PULLED).unwrap(), pull.template);
    let fetched = node.remote.fetches.load(Ordering::SeqCst);
    engine
        .pull_for_restore(&pull, Duration::from_secs(5))
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), fetched);
}

#[test]
fn a_restore_s_template_of_another_origin_is_infeasible() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.durable_origin = Some(ORIGIN.to_owned());
    });
    let pull = node.template_pull(PULLED, "origin-2", TemplateDisk::Holes);
    let error = node
        .engine()
        .pull_for_restore(&pull, Duration::from_secs(5))
        .unwrap_err();
    assert_eq!(
        refusal(&error),
        (
            RefusalCode::NodeInfeasible,
            Some(RefusalSubject::Origin("origin-2".to_owned()))
        )
    );
}

/// A template a restore stands on whose image's chain is `image`, pinning the tools image
/// `tools` the fake origin holds: answers the pull and the image's one layer.
fn served_pull(
    node: &FakeNode,
    image: &str,
    tools: &[u8],
) -> (
    crate::TemplatePull,
    crate::entry::registered::PoolPin,
    String,
) {
    let path = node.dir.path().join("origin-tools");
    std::fs::write(&path, tools).unwrap();
    let pin = crate::entry::registered::PoolPin {
        digest: agentrun_identity::ObjectDigest::of_bytes(tools),
        size: u64::try_from(tools.len()).unwrap(),
        copy: None,
    };
    node.remote.objects.lock().insert(pin.key(), path);
    let layer = agentrun_artifact_format::DiskChainDocument::decode(image.as_bytes())
        .unwrap()
        .lowers[0]
        .name
        .to_string();
    let mut pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Holes);
    pull.images = vec![image.as_bytes().to_vec()];
    pull.pool = vec![pin.clone()];
    (pull, pin, layer)
}

fn empty_closure() -> crate::subsystems::ServedClosure {
    crate::subsystems::ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    }
}

/// A restore over a template the node does not hold, which can map the template's images from
/// the remote process's devices, holds the template's tools image alone ahead of its start: it
/// names each image's chain and the copy of each layer in its closure, and the node is told the
/// chain, but no layer is fetched nor any image decoded. A second restore fetches nothing.
#[test]
fn a_restore_that_serves_its_template_s_images_holds_the_tools_image_alone() {
    let node = FakeNode::served();
    let image = crate::testing::image_chain(b"image");
    let (mut pull, pin, layer) = served_pull(&node, &image, b"tools image");
    let copy = agentrun_identity::CopyId::new_v7();
    pull.copies.insert(layer.clone(), copy.to_string());
    let engine = node.engine();
    let mut served = empty_closure();
    assert!(
        engine
            .serve_images_for_restore(
                &pull,
                Some(&mut served),
                &crate::StartOptions::default(),
                Duration::from_secs(5),
            )
            .unwrap()
    );
    assert_eq!(
        served.images,
        vec![crate::subsystems::ServedImage {
            manifest: image.clone(),
            grants: vec![agentrun_node_channel::records::backing::Grant { blob: layer, copy }],
        }]
    );
    // The tools image alone is fetched, into the pool.
    let data = node.settings.data_dir.clone();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert_eq!(std::fs::read(pin.path(&data)).unwrap(), b"tools image");
    // The node is told the image's chain, and neither decodes it nor holds the template.
    let document = agentrun_artifact_format::DiskChainDocument::decode(image.as_bytes()).unwrap();
    let assembly = *document.assembly_digest().as_bytes();
    assert!(crate::subsystems::chain_documents::told(&data, &assembly).is_some());
    assert!(!crate::subsystems::chain_documents::decoded_image(&data, &assembly).exists());
    assert!(!engine.holds_template(PULLED));
    let leftovers: Vec<_> = std::fs::read_dir(data.join("decoded"))
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    // A second restore holds the tools image already: nothing is fetched again.
    let mut again = empty_closure();
    assert!(
        engine
            .serve_images_for_restore(
                &pull,
                Some(&mut again),
                &crate::StartOptions::default(),
                Duration::from_secs(5),
            )
            .unwrap()
    );
    assert_eq!(again.images, served.images);
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
}

/// A restore that cannot map its template's images from served devices waits for the pull and
/// holds nothing ahead of it: a start that allows no served root, a node that serves no roots, a
/// pmem node whose VMM maps no served device as pmem, or a layer of no known copy.
#[test]
fn a_restore_that_cannot_serve_its_template_s_images_holds_nothing_ahead_of_the_pull() {
    let image = crate::testing::image_chain(b"image");
    let answer = |node: &FakeNode, copied: bool, options: crate::StartOptions| {
        let (mut pull, _, layer) = served_pull(node, &image, b"tools image");
        if copied {
            pull.copies
                .insert(layer, agentrun_identity::CopyId::new_v7().to_string());
        }
        let mut served = empty_closure();
        let answer = node
            .engine()
            .serve_images_for_restore(&pull, Some(&mut served), &options, Duration::from_secs(5))
            .unwrap();
        assert!(served.images.is_empty());
        assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
        answer
    };
    let assembled = crate::StartOptions {
        roots: crate::RootSet {
            served: false,
            assembled: true,
        },
        ..crate::StartOptions::default()
    };
    assert!(!answer(&FakeNode::served(), true, assembled));
    assert!(!answer(
        &FakeNode::local(),
        true,
        crate::StartOptions::default()
    ));
    assert!(!answer(
        &FakeNode::served(),
        false,
        crate::StartOptions::default()
    ));
    let pmem = FakeNode::served_with(|settings| settings.lower_dax = true);
    assert!(!answer(&pmem, true, crate::StartOptions::default()));
    let proved = FakeNode::served_with(|settings| {
        settings.lower_dax = true;
        settings.served_pmem_images = true;
    });
    let (mut pull, _, layer) = served_pull(&proved, &image, b"tools image");
    pull.copies
        .insert(layer, agentrun_identity::CopyId::new_v7().to_string());
    assert!(
        proved
            .engine()
            .serve_images_for_restore(
                &pull,
                Some(&mut empty_closure()),
                &crate::StartOptions::default(),
                Duration::from_secs(5),
            )
            .unwrap()
    );
    // No closure served by a backing: the checkpoint is laid out from local files.
    assert!(
        !FakeNode::served()
            .engine()
            .serve_images_for_restore(
                &pull,
                None,
                &crate::StartOptions::default(),
                Duration::from_secs(5),
            )
            .unwrap()
    );
}

/// A template held whole is pulled no more: a restore over it fetches nothing and maps its
/// decoded files.
#[test]
fn a_restore_over_a_template_held_whole_maps_its_decoded_files() {
    let node = FakeNode::served();
    let (disk, _) = node.publish_chain(1 << 30, 1, false);
    let pull = node.template_pull(
        PULLED,
        ORIGIN,
        TemplateDisk::Chain {
            document: disk.document,
        },
    );
    let engine = node.engine();
    engine.pull_wanted(&pull, Duration::from_secs(10)).unwrap();
    assert!(engine.holds_template(PULLED));
    let mut served = empty_closure();
    assert!(
        !engine
            .serve_images_for_restore(
                &pull,
                Some(&mut served),
                &crate::StartOptions::default(),
                Duration::from_secs(5),
            )
            .unwrap()
    );
    engine
        .pull_for_restore(&pull, Duration::from_secs(5))
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
}

/// Has the origin hold a copy of each layer of `document`; answers each layer's name and copy.
fn copied(node: &FakeNode, document: &[u8]) -> Vec<(String, String)> {
    let chain = (agentrun_artifact_format::DiskChainDocument::decode(document).unwrap())
        .into_parts()
        .0;
    let mut objects = node.remote.objects.lock();
    (chain.lowers.iter())
        .map(|layer| {
            let (name, copy) = (layer.name.to_string(), agentrun_identity::CopyId::new_v7());
            let file = objects[&name].clone();
            objects.insert(format!("objects/{name}.{copy}"), file);
            (name, copy.to_string())
        })
        .collect()
}

/// A node that serves what it holds boots a template that it pulled whole on the device of the
/// disk's chain, under the copies that the pull named.
#[test]
fn a_boot_of_a_template_held_whole_stands_on_its_device_where_the_node_serves_what_it_holds() {
    for serves in [true, false] {
        let node = FakeNode::served_with(|settings| settings.serve_held_images = serves);
        let (disk, _) = node.publish_chain(1 << 30, 1, false);
        let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
        let assembly = document.assembly_digest();
        let mut pull = node.template_pull(
            PULLED,
            ORIGIN,
            TemplateDisk::Chain {
                document: disk.document.clone(),
            },
        );
        let copies = copied(&node, &disk.document);
        pull.copies.extend(copies.clone());
        let engine = node.engine();
        engine.pull_wanted(&pull, Duration::from_secs(10)).unwrap();
        assert!(engine.holds_template(PULLED));
        let options = crate::StartOptions::default();
        let served = engine.core.served_held_template(PULLED, &options);
        assert_eq!(served.is_some(), serves);
        let Some(closure) = served else {
            continue;
        };
        assert_eq!(closure.source, pull.source);
        let named: Vec<(String, String)> = (closure.grants.iter())
            .map(|grant| (grant.blob.clone(), grant.copy.to_string()))
            .collect();
        assert_eq!(named, copies);
        let text = &closure.disks[0].chain.manifest;
        let told = agentrun_artifact_format::DiskChainDocument::decode(text.as_bytes()).unwrap();
        assert_eq!(told.assembly_digest(), assembly);
    }
}

/// Such a boot opens one root backing. Where the remote process opens none, it boots from the
/// template's files all the same.
#[test]
fn a_boot_over_a_template_held_whole_uses_its_files_where_no_device_opens() {
    let node = FakeNode::served_with(|settings| settings.serve_held_images = true);
    let (drive, size) = node.template_drive();
    let (disk, _) = node.publish_chain(size, drive, false);
    let mut pull = node.template_pull(
        PULLED,
        ORIGIN,
        TemplateDisk::Chain {
            document: disk.document.clone(),
        },
    );
    pull.copies.extend(copied(&node, &disk.document));
    let engine = node.engine();
    engine.pull_wanted(&pull, Duration::from_secs(10)).unwrap();

    let served = crate::testing::sandbox();
    engine
        .create(node.template_request(served, PULLED))
        .unwrap();
    assert_eq!(node.backings.roots.lock().len(), 1);
    let stands_on_device = |sandbox| {
        let alias = agentrun_chains::device_alias(drive);
        std::fs::symlink_metadata(node.run_dir_of(sandbox).join(alias)).is_ok()
    };
    assert!(stands_on_device(served));

    node.backings.refuse_roots.store(true, Ordering::SeqCst);
    let held = crate::testing::sandbox();
    let created = engine.create(node.template_request(held, PULLED)).unwrap();
    assert_eq!(
        created.sandbox.state(),
        agentrun_node_store::NodeState::Running
    );
    assert_eq!(node.backings.roots.lock().len(), 1);
    assert!(!stands_on_device(held));
}

/// The head of a root is the head of its disk's chain and of every image under it: a template
/// held at its head is told its disk's chain too, first as the root reads it, so its head job
/// is filled and the node states the template's head.
#[test]
fn a_template_held_at_its_head_is_told_its_disk_s_chain_first() {
    let node = FakeNode::served();
    let image = crate::testing::image_chain(b"image");
    let disk = crate::testing::image_chain(b"disk");
    let (mut pull, _pin, layer) = served_pull(&node, &image, b"tools image");
    pull.copies
        .insert(layer, agentrun_identity::CopyId::new_v7().to_string());
    pull.disk = TemplateDisk::Chain {
        document: disk.as_bytes().to_vec(),
    };
    let engine = node.engine();
    assert!(
        engine
            .hold_template_head(&pull, Duration::from_secs(5))
            .unwrap()
    );
    let assembly_of = |text: &str| {
        *agentrun_artifact_format::DiskChainDocument::decode(text.as_bytes())
            .unwrap()
            .assembly_digest()
            .as_bytes()
    };
    let (disk, image) = (assembly_of(&disk), assembly_of(&image));
    assert_ne!(disk, image);
    assert!(chain_documents::told(node.dir.path(), &disk).is_some());
    assert!(!chain_documents::decoded_image(node.dir.path(), &disk).exists());
    let heads = node.local.as_ref().unwrap().template_heads();
    assert_eq!(
        heads[0].head.images,
        vec![
            chain_documents::assembly_text(&disk),
            chain_documents::assembly_text(&image)
        ]
    );
}

/// A template held at its head holds its record apart from the templates the node holds whole,
/// the tools files it pins and its images' chains, and decodes nothing.
/// Pulled whole, it is no longer held at its head; let go, it is held no more; a restart reads
/// the record again.
#[test]
fn a_template_held_at_its_head_holds_its_record_tools_and_chains_and_decodes_nothing() {
    let node = FakeNode::served();
    let image = crate::testing::image_chain(b"image");
    let (mut pull, pin, layer) = served_pull(&node, &image, b"tools image");
    pull.copies
        .insert(layer, agentrun_identity::CopyId::new_v7().to_string());
    let engine = node.engine();
    assert!(
        engine
            .hold_template_head(&pull, Duration::from_secs(5))
            .unwrap()
    );
    assert!(engine.holds_template_head(PULLED));
    assert!(!engine.holds_template(PULLED));
    assert!(pin.path(node.dir.path()).exists());
    assert_eq!(
        node.remote.fetches.load(Ordering::SeqCst),
        1,
        "the tools image alone"
    );
    let document = agentrun_artifact_format::DiskChainDocument::decode(image.as_bytes()).unwrap();
    let assembly = *document.assembly_digest().as_bytes();
    assert!(chain_documents::told(node.dir.path(), &assembly).is_some());
    assert!(!chain_documents::decoded_image(node.dir.path(), &assembly).exists());
    let local = node.local.as_ref().unwrap();
    let heads = local.template_heads();
    assert_eq!(heads.len(), 1);
    assert_eq!(heads[0].template.reference, PULLED);
    assert_eq!(heads[0].head.source, "sha256:manifest");
    assert_eq!(
        heads[0].head.images,
        vec![chain_documents::assembly_text(&assembly)]
    );
    // A restart reads the record again.
    let reopened = crate::subsystems::LocalAssembly::open(crate::subsystems::LocalSettings::new(
        node.dir.path(),
        node.dir.path().join("templates"),
        crate::testing::MEMORY_FILE,
    ))
    .unwrap();
    assert_eq!(reopened.template_heads(), heads);
    // Pulled whole, it is held whole only.
    local.install_pulled(&pull.template, None, None).unwrap();
    assert!(engine.holds_template(PULLED));
    assert!(local.template_heads().is_empty());
    assert!(
        engine.holds_template_head(PULLED),
        "held whole is held at its head too"
    );
    // A template the push no longer names is let go.
    let other = node.engine();
    let mut second = pull.clone();
    second.template.reference = "t0a1b2c3/second:1".to_owned();
    assert!(
        other
            .hold_template_head(&second, Duration::from_secs(5))
            .unwrap()
    );
    assert_eq!(
        engine.let_go_template_heads(&|reference| reference == PULLED),
        1
    );
    assert!(!engine.holds_template_head("t0a1b2c3/second:1"));
}

/// A template a restore would wait for the pull of is not held at its head: the node holds
/// nothing of it, and the caller pulls it whole.
#[test]
fn a_template_whose_images_a_restore_cannot_serve_is_not_held_at_its_head() {
    let image = crate::testing::image_chain(b"image");
    let answer = |node: &FakeNode, copied: bool, images: bool| {
        let (mut pull, _, layer) = served_pull(node, &image, b"tools image");
        if copied {
            pull.copies
                .insert(layer, agentrun_identity::CopyId::new_v7().to_string());
        }
        if !images {
            pull.images.clear();
        }
        let held = node
            .engine()
            .hold_template_head(&pull, Duration::from_secs(5))
            .unwrap();
        assert!(!node.engine().holds_template_head(PULLED));
        assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
        held
    };
    assert!(
        !answer(&FakeNode::local(), true, true),
        "a node that serves no roots"
    );
    assert!(
        !answer(&FakeNode::served(), false, true),
        "a layer of no known copy"
    );
    assert!(
        !answer(&FakeNode::served(), true, false),
        "a template with no image"
    );
    let pmem = FakeNode::served_with(|settings| settings.lower_dax = true);
    assert!(
        !answer(&pmem, true, true),
        "pmem images no served device maps"
    );
}

#[test]
fn a_pull_that_panics_gives_its_place_back_and_the_next_start_pulls() {
    let node = FakeNode::with(Default::default(), |settings| {
        settings.template_pulls = 1;
    });
    let path = node.dir.path().join("origin-first");
    std::fs::write(&path, b"x").unwrap();
    (node.remote.objects.lock()).insert("sha256:first".to_owned(), path);
    let template = "t0a1b2c3/first:1";
    let start = || {
        let mut pull = node.template_pull(template, ORIGIN, TemplateDisk::Holes);
        pull.disk = TemplateDisk::Image(RemoteFile {
            digest: "sha256:first".to_owned(),
            size: 1,
            name: String::new(),
            source: None,
        });
        node.engine()
            .create_pulling(node.template_request(sandbox(), template), pull)
    };
    node.remote.panics.store(1, Ordering::SeqCst);
    let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(start));
    assert!(died.is_err(), "the pull panicked");
    // The one place of the origin is free, and nobody waits for the pull that is gone.
    start().unwrap();
}

#[test]
fn a_pull_that_would_fill_the_disk_is_refused_before_a_byte_is_fetched() {
    let node = FakeNode::local();
    let (disk, _) = node.publish_chain(1 << 30, 1, false);
    let start = |node: &FakeNode| {
        let document = disk.document.clone();
        let pull = node.template_pull(PULLED, ORIGIN, TemplateDisk::Chain { document });
        let request = node.template_request(sandbox(), PULLED);
        node.engine().create_pulling(request, pull)
    };
    // The disk has less left under its mark than the layers take.
    node.disk.set(1 << 40, 1 << 10);
    let error = start(&node).unwrap_err();
    assert_eq!(refusal(&error).0, RefusalCode::NodeBusy, "{error}");
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    node.disk.set(1 << 40, 1 << 39);
    start(&node).unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
}

#[test]
fn a_pulled_template_is_decoded_in_its_home_and_boots_there() {
    let node = FakeNode::local_with(crate::testing::two_data_dirs);
    let second = node.home_in_the_second();
    let (image, _) = node.publish_chain(1 << 30, 0, false);
    let image = String::from_utf8(image.document).unwrap();
    let (mut pull, pin, _) = served_pull(&node, &image, b"tools");
    // Another disk than the image: one VM attaches no file twice.
    let (disk, _) = node.publish_chain(2 << 30, 1, true);
    pull.disk = TemplateDisk::Chain {
        document: disk.document,
    };
    let document = agentrun_artifact_format::DiskChainDocument::decode(&pull.images[0]).unwrap();
    let file = agentrun_vmm_ir::ImageFile {
        path: agentrun_vmm_ir::HostPath::new("/described/before/it/has/a/place").unwrap(),
        digest: document.subject,
        size_bytes: document.virtual_size,
    };
    pull.template.spec.overlay.as_mut().unwrap().images = vec![file];
    let mut other = pull.clone();
    let id = sandbox();
    node.engine()
        .create_pulling(node.template_request(id, PULLED), pull)
        .unwrap();

    let local = node.local.as_ref().unwrap();
    let held = local.template(PULLED).unwrap();
    let decoded = second.join("decoded");
    let base = held.disk_base.clone().unwrap();
    assert!(base.starts_with(&decoded), "{}", base.display());
    let images = &held.spec.overlay.as_ref().unwrap().images;
    assert!(images[0].path.as_path().starts_with(&decoded));
    assert!(images[0].path.as_path().is_file());
    // The tools pool is one, in the first data directory.
    assert!(pin.path(&node.settings.data_dir).is_file());
    // The sandbox runs beside its template, and no staging is left in either.
    let generation = (node.engine().get(id).unwrap().entry().record).execution_generation;
    assert_eq!(local.run_data_dir(id, generation), Some(second.clone()));
    for dir in [&node.settings.data_dir, &second] {
        let left = std::fs::read_dir(dir.join("decoded")).unwrap().flatten();
        let left: Vec<_> = left
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.path())
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }

    // Another template over the same image reads it in place.
    let fetches = node.remote.fetches.load(Ordering::SeqCst);
    other.template.reference = "t0a1b2c3/other:1".to_owned();
    node.engine()
        .create_pulling(node.template_request(sandbox(), "t0a1b2c3/other:1"), other)
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), fetches);
}

/// A template on `node` whose disk is a chain and whose VM maps one image, each layer held by the
/// origin at a copy, with a tools image: answers its pull, the image's chain and the disk's.
fn chained_pull(node: &FakeNode) -> (crate::TemplatePull, Vec<u8>, Vec<u8>) {
    let tools = crate::testing::image_chain(b"image");
    let (mut pull, _, _) = served_pull(node, &tools, b"tools image");
    let (drive, size) = node.template_drive();
    let disk = node.publish_chain(size, drive, false).0.document;
    let image = node.publish_chain(256 << 20, drive, false).0.document;
    for document in [&image, &disk] {
        let chain = agentrun_artifact_format::DiskChainDocument::decode(document).unwrap();
        let mut objects = node.remote.objects.lock();
        for layer in &chain.lowers {
            let name = layer.name.to_string();
            let copy = agentrun_identity::CopyId::new_v7().to_string();
            let path = objects[&name].clone();
            objects.insert(format!("objects/{name}.{copy}"), path);
            pull.copies.insert(name, copy);
        }
    }
    let chain = agentrun_artifact_format::DiskChainDocument::decode(&image).unwrap();
    let decoded =
        chain_documents::decoded_image(&node.settings.data_dir, chain.assembly_digest().as_bytes());
    let images = &mut pull.template.spec.overlay.as_mut().unwrap().images;
    images.truncate(1);
    images[0].path = agentrun_vmm_ir::HostPath::from_path(&decoded).unwrap();
    pull.images = vec![image.clone()];
    pull.disk = TemplateDisk::Chain {
        document: disk.clone(),
    };
    (pull, image, disk)
}

/// The kind of parent that the root's writer of `sandbox` stands on.
fn root_parent(
    node: &FakeNode,
    sandbox: agentrun_identity::SandboxId,
) -> agentrun_cow::delta::ParentKind {
    let writer = agentrun_chains::names::writer_name(node.template_drive().0);
    let bytes = std::fs::read(node.run_dir_of(sandbox).join(writer)).unwrap();
    agentrun_cow::DeltaHeader::decode(&bytes[..4096])
        .unwrap()
        .parent_kind
}

/// The first boot of a template that the node does not hold waits for the tools files alone: its
/// writer stands on the device that serves the disk's chain. The template is pulled behind it, and
/// later boots stand on the decoded file.
#[test]
fn a_boot_of_a_template_the_node_does_not_hold_stands_on_its_devices() {
    use agentrun_cow::delta::ParentKind;
    let node = FakeNode::served();
    let (pull, image, disk) = chained_pull(&node);
    let engine = node.engine();
    let first = sandbox();
    engine
        .create_pulling(node.template_request(first, PULLED), pull.clone())
        .unwrap();
    assert_eq!(
        node.remote.fetches.load(Ordering::SeqCst),
        1,
        "the tools image alone"
    );
    assert!(!engine.holds_template(PULLED));
    assert_eq!(root_parent(&node, first), ParentKind::DeviceDescriptor);
    let opened = node.backings.roots.lock().clone();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].manifest.as_bytes(), disk);
    assert_eq!(opened[0].lowers.len(), 1);
    assert_eq!(opened[0].lowers[0].manifest.as_bytes(), image);
    assert_eq!(opened[0].source, pull.source);
    let layers = agentrun_artifact_format::DiskChainDocument::decode(&disk)
        .unwrap()
        .lowers
        .len();
    assert_eq!(opened[0].grants.len(), layers);
    // The run says what it stands on, so its copies stay claimed and its checkpoint is served too.
    let standing = crate::subsystems::ServedClosure::read(&node.run_dir_of(first))
        .unwrap()
        .unwrap();
    assert_eq!(standing.disks[0].chain.manifest.as_bytes(), disk);
    assert_eq!(standing.disks[0].drive, node.template_drive().0);
    // Another boot of it meanwhile fetches nothing.
    let second = sandbox();
    engine
        .create_pulling(node.template_request(second, PULLED), pull.clone())
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert_eq!(root_parent(&node, second), ParentKind::DeviceDescriptor);
    // No push names the template, and the pull behind the boots still has its head.
    assert_eq!(engine.let_go_template_heads(&|_| false), 0);

    engine.pull_wanted(&pull, Duration::from_secs(10)).unwrap();
    let third = sandbox();
    engine
        .create_pulling(node.template_request(third, PULLED), pull)
        .unwrap();
    assert_eq!(root_parent(&node, third), ParentKind::RawFile);
    for id in [first, second, third] {
        engine.kill(id, mutation()).unwrap();
    }
    engine.run_chores();
    assert_eq!(node.backings.closed.lock().len(), 2);
}

/// What needs the template's files waits for its pull: a build of warm stock, a start that names
/// no served root, a disk that is a flat image, and a node whose devices are withdrawn.
#[test]
fn a_boot_that_needs_the_template_s_files_waits_for_them() {
    let node = FakeNode::served();
    let (pull, _, _) = chained_pull(&node);
    let engine = node.engine();
    let budget = Duration::from_secs(5);
    let versions = crate::StartOptions {
        disk_versions: Some(agentrun_domain::DiskVersionsSpec::default()),
        ..crate::StartOptions::default()
    };
    assert!(!engine.hold_for_boot(&pull, &versions, budget).unwrap());
    let assembled = crate::StartOptions {
        roots: crate::RootSet {
            served: false,
            assembled: true,
        },
        ..crate::StartOptions::default()
    };
    assert!(!engine.hold_for_boot(&pull, &assembled, budget).unwrap());
    let flat = crate::TemplatePull {
        disk: TemplateDisk::Image(RemoteFile {
            name: "disk.img".to_owned(),
            digest: "sha256:0123".to_owned(),
            size: 1,
            source: None,
        }),
        ..pull.clone()
    };
    let plain = crate::StartOptions::default();
    assert!(!engine.hold_for_boot(&flat, &plain, budget).unwrap());
    assert!(!engine.holds_template_head(PULLED));
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);

    assert!(engine.hold_for_boot(&pull, &plain, budget).unwrap());
    assert!(engine.boots_template(PULLED, &plain));
    assert!(!engine.boots_template(PULLED, &versions));
    *node.backings.withdrawn.lock() = Some("the remote process is down".into());
    assert!(!engine.boots_template(PULLED, &plain));
}

/// A device that does not open fails the boot, and leaves neither a run nor an open backing.
#[test]
fn a_boot_whose_device_does_not_open_leaves_nothing() {
    let node = FakeNode::served();
    let (pull, _, _) = chained_pull(&node);
    node.backings.refuse_roots.store(true, Ordering::SeqCst);
    node.engine()
        .create_pulling(node.template_request(sandbox(), PULLED), pull.clone())
        .unwrap_err();
    let runs = node.local.as_ref().unwrap().delta_root().vms();
    assert_eq!(std::fs::read_dir(runs).unwrap().count(), 0);
    node.backings.refuse_roots.store(false, Ordering::SeqCst);
    node.engine()
        .create_pulling(node.template_request(sandbox(), PULLED), pull)
        .unwrap();
}
