#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::atomic::Ordering;

use agentrun_identity::ArtifactId;
use agentrun_node_store::{NodeState, ServedFrom};

use super::RemoteCheckpoint;
use crate::subsystems::{StartAssembly as _, chain_documents};
use crate::testing::{FakeNode, sandbox, tenant};
use crate::{EngineError, StartSource};

fn published(node: &FakeNode) -> RemoteCheckpoint {
    node.publish_remote()
}

fn remote_request(
    node: &FakeNode,
    id: agentrun_identity::SandboxId,
    remote: &RemoteCheckpoint,
) -> crate::CreateRequest {
    node.remote_request(id, remote)
}

#[test]
fn a_checkpoint_not_held_is_fetched_then_restored() {
    let node = FakeNode::new();
    let remote = published(&node);
    let engine = node.engine();
    let id = sandbox();
    let created = engine
        .create_from_remote(remote_request(&node, id, &remote), remote.clone())
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert_eq!(created.served_from, ServedFrom::Snapshot);
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    let record = crate::entry::create::load_checkpoint(&engine.core, &remote.artifact_id).unwrap();
    assert!(PathBuf::from(&record.directory).exists());
    // The laid-out closure is learned as held, under the manifest its root binds.
    assert_eq!(
        engine.held_manifests(),
        vec![agentrun_identity::ObjectDigest::of_bytes(
            b"remote manifest"
        )]
    );

    // The node holds it now: a second restore fetches nothing.
    let again = sandbox();
    engine
        .create_from_remote(remote_request(&node, again, &remote), remote.clone())
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
}

#[test]
fn a_fetch_the_origin_refuses_writes_nothing() {
    let node = FakeNode::new();
    let mut remote = published(&node);
    remote.files[0].digest = "missing".to_owned();
    let id = sandbox();
    let error = node
        .engine()
        .create_from_remote(remote_request(&node, id, &remote), remote.clone())
        .unwrap_err();
    assert!(matches!(error, EngineError::Subsystem { .. }), "{error}");
    assert!(matches!(
        node.engine().get(id),
        Err(EngineError::NotFound { .. })
    ));
    let staged = node
        .settings
        .snapshots_dir()
        .join(format!(".remote-{}.tmp", remote.artifact_id));
    assert!(!staged.exists(), "the staging directory is removed");
}

#[test]
fn a_create_that_names_another_checkpoint_than_its_descriptor_is_refused() {
    let node = FakeNode::new();
    let remote = published(&node);
    let mut request = remote_request(&node, sandbox(), &remote);
    request.source = StartSource::Checkpoint {
        artifact_id: ArtifactId::new_v7(false, tenant()),
    };
    assert!(matches!(
        node.engine().create_from_remote(request, remote),
        Err(EngineError::InvalidRequest { .. })
    ));
}

// ---------------------------------------------------------------- published disk chains

use agentrun_chains::Hold;
use agentrun_chains::names::{image_name, sealed_name, writer_name};
use agentrun_cow::engine::{CowEngine, EngineOptions};

use super::RemoteDisk;

/// A checkpoint published with its template disk stored as a chain, not as a file of the
/// closure.
fn published_chain(node: &FakeNode, base: bool) -> (RemoteCheckpoint, RemoteDisk, Vec<u8>, u32) {
    node.publish_remote_chain(base)
}

/// The first `len` bytes of the disk a restored sandbox's writer serves.
fn read_disk(node: &FakeNode, id: agentrun_identity::SandboxId, drive: u32, len: usize) -> Vec<u8> {
    let view = node.engine().get(id).unwrap();
    let run = node.local.as_ref().unwrap().run_dir(id, view.generation());
    let mut engine =
        CowEngine::open(&run.join(writer_name(drive)), EngineOptions::default()).unwrap();
    let mut bytes = vec![0xffu8; len];
    engine.read(0, &mut bytes).unwrap();
    bytes
}

fn hold_of(node: &FakeNode, artifact: ArtifactId) -> Hold {
    Hold::open(
        node.local.as_ref().unwrap().delta_root(),
        &format!("remote-{artifact}"),
    )
    .unwrap()
}

#[test]
fn a_published_disk_chain_is_laid_out_over_holes_and_restored() {
    let node = FakeNode::local();
    let (remote, disk, shown, drive) = published_chain(&node, false);
    let id = sandbox();
    let created = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert!(
        read_disk(&node, id, drive, shown.len()) == shown,
        "the restored disk reads as the published chain"
    );
    // The layers above the image are one sealed delta of the closure's hold; the closure
    // names the image; the fetched layers are gone.
    let hold = hold_of(&node, remote.artifact_id);
    let head = sealed_name(&format!("remote-{}", remote.artifact_id), drive, None);
    assert_eq!(hold.chain(&head).unwrap().sealed().len(), 1);
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    assert!(closure.join(image_name(drive)).is_file());
    let leftovers: Vec<_> = std::fs::read_dir(node.settings.snapshots_dir())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 2);

    // The node holds the closure laid out: a second restore fetches nothing and reads the same.
    let again = sandbox();
    node.engine()
        .create_from_published(
            remote_request(&node, again, &remote),
            remote.clone(),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 2);
    assert!(read_disk(&node, again, drive, shown.len()) == shown);
}

/// The images that `node` holds decoded, without the files of holes that disks with no image stand on.
fn decoded_images(node: &FakeNode) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(node.dir.path().join("decoded")) else {
        return Vec::new();
    };
    entries
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("sha256-"))
        .map(|entry| entry.path())
        .collect()
}

#[test]
fn the_template_a_root_names_is_decoded_once_for_every_checkpoint_over_it() {
    let node = FakeNode::local_with(|settings| {
        settings.durable_origin = Some("o1".to_owned());
    });
    let (mut remote, disk, shown, drive) = published_chain(&node, true);
    let base = disk.base.unwrap();
    let frozen = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    let document = frozen.document();
    let grants: Vec<_> = (document.lowers.iter())
        .map(|layer| agentrun_node_channel::records::backing::Grant {
            blob: layer.name.to_string(),
            copy: agentrun_identity::CopyId::new_v7(),
        })
        .collect();
    // The origin has each layer under its copy's key.
    for (layer, grant) in document.lowers.iter().zip(&grants) {
        let mut objects = node.remote.objects.lock();
        let path = objects.remove(&layer.name.to_string()).unwrap();
        objects.insert(super::granted_key(&grants, layer.name), path);
        drop(objects);
        assert_eq!(grant.blob, layer.name.to_string());
    }
    remote.served = Some(ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants: grants.clone(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    });
    let start = |remote: &RemoteCheckpoint| {
        let id = sandbox();
        node.engine()
            .create_from_published(
                remote_request(&node, id, remote),
                remote.clone(),
                vec![disk.clone()],
            )
            .unwrap();
        assert!(read_disk(&node, id, drive, shown.len()) == shown);
    };
    start(&remote);
    let image = chain_documents::decoded_image(&node.settings.data_dir, base.image.as_bytes());
    assert_eq!(decoded_images(&node), [image]);

    // Another checkpoint over it reads no layer of the template: the origin holds it no more.
    let beneath = super::granted_key(&grants, document.lowers[0].name);
    node.remote.objects.lock().remove(&beneath).unwrap();
    let other = RemoteCheckpoint {
        artifact_id: ArtifactId::new_v7(false, remote.artifact_id.tenant()),
        ..remote.clone()
    };
    start(&other);
    assert_eq!(decoded_images(&node).len(), 1);

    // What a guest over it publishes names the template's layers where the origin holds them, and
    // names them as its template again.
    let data_dir = &node.settings.data_dir;
    let told = chain_documents::told(data_dir, base.image.as_bytes()).unwrap();
    assert_eq!(told.document().lowers, document.lowers[..1]);
    assert_eq!(
        chain_documents::layer_copies(data_dir, base.image.as_bytes(), told.document(), "o1"),
        chain_documents::LayerCopies::Known(vec![agentrun_publication::GrantedCopy {
            name: document.lowers[0].name,
            copy: grants[0].copy,
        }])
    );
    assert_eq!(chain_documents::shared_base(data_dir, document), Some(base));
}

/// The root's word is checked against the chain: a wrong one costs the image, not the restore.
#[test]
fn layers_that_a_root_names_wrongly_are_laid_out_like_the_others() {
    let node = FakeNode::local();
    let (remote, mut disk, shown, drive) = published_chain(&node, true);
    let mut base = disk.base.unwrap();
    base.image = agentrun_identity::ObjectDigest::of_bytes(b"other layers");
    disk.base = Some(base);
    let id = sandbox();
    node.engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    assert!(read_disk(&node, id, drive, shown.len()) == shown);
    assert_eq!(decoded_images(&node), Vec::<PathBuf>::new());
}

#[test]
fn layers_that_a_store_of_the_node_holds_are_not_fetched() {
    let node = FakeNode::local_with(|settings| {
        settings.hydration_dirs = vec![settings.data_dir.join("hydrated")];
    });
    let (remote, disk, shown, drive) = published_chain(&node, false);
    // One in the store of what was published or installed, one in that of a served disk's fill.
    let stores = [
        node.dir.path().join("published").join("objects"),
        node.settings.hydration_dirs[0].clone(),
    ];
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    for (layer, store) in document.document().lowers.iter().zip(&stores) {
        std::fs::create_dir_all(store).unwrap();
        let name = layer.name.to_string();
        let published = node.remote.objects.lock().remove(&name).unwrap();
        std::fs::copy(published, store.join(&name)).unwrap();
    }
    let id = sandbox();
    node.engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    assert_eq!(
        node.remote.fetches.load(Ordering::SeqCst),
        1,
        "only the closure is fetched"
    );
    assert!(read_disk(&node, id, drive, shown.len()) == shown);
}

#[test]
fn a_chain_document_that_does_not_decode_is_refused_before_any_fetch() {
    let node = FakeNode::local();
    let (remote, mut disk, _, _) = published_chain(&node, false);
    disk.document = b"{}".to_vec();
    let id = sandbox();
    let error = node
        .engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap_err();
    assert!(
        matches!(error, EngineError::ArtifactUnavailable { .. }),
        "{error}"
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    assert!(node.engine().get(id).is_err());
}

#[test]
fn a_layer_the_origin_lacks_removes_the_placed_closure() {
    let node = FakeNode::local();
    let (remote, disk, _, _) = published_chain(&node, false);
    node.remote
        .objects
        .lock()
        .retain(|digest, _| !digest.starts_with("sha256:"));
    let id = sandbox();
    let error = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap_err();
    assert!(matches!(error, EngineError::Subsystem { .. }), "{error}");
    let closure = node
        .settings
        .snapshots_dir()
        .join(format!("remote-{}", remote.artifact_id));
    assert!(!closure.exists(), "the placed closure is removed");
    assert!(node.engine().get(id).is_err());
}

#[test]
fn a_published_manifest_names_the_placed_directory_again() {
    let mut value = serde_json::json!({
        "state_path": "vm.state",
        "spec": {"root": "$ARTIFACT/drive-0.img", "dir": "$ARTIFACT", "other": "$ARTIFACTS/x"},
        "list": ["$ARTIFACT/a", 3, null],
    });
    assert!(super::localize(&mut value, "/data/snapshots/remote-x"));
    assert_eq!(
        value["spec"]["root"],
        "/data/snapshots/remote-x/drive-0.img"
    );
    assert_eq!(value["spec"]["dir"], "/data/snapshots/remote-x");
    // A name that only starts like the placeholder is not one.
    assert_eq!(value["spec"]["other"], "$ARTIFACTS/x");
    assert_eq!(value["list"][0], "/data/snapshots/remote-x/a");
    assert_eq!(value["state_path"], "vm.state");
    let mut plain = serde_json::json!({"a": "b"});
    assert!(!super::localize(&mut plain, "/d"));
}

// ---------------------------------------------------------------- served closures

use crate::subsystems::{BackingKind, ServedChain, ServedClosure};

/// A checkpoint published with its memory stored as a chain and its template disk as a chain:
/// both are served, and the closure holds holes for them.
fn published_served(node: &FakeNode) -> (RemoteCheckpoint, RemoteDisk, u32) {
    let (mut remote, disk, _, drive) = published_chain(node, false);
    remote
        .files
        .retain(|file| file.name != crate::testing::MEMORY_FILE);
    let manifest = "{\"memory chain\":1}".to_owned();
    remote.served = Some(ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: Some(ServedChain {
            document: agentrun_identity::ObjectDigest::of_bytes(manifest.as_bytes()),
            manifest,
        }),
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    });
    remote.holes = vec![(crate::testing::MEMORY_FILE.to_owned(), 1 << 20)];
    (remote, disk, drive)
}

/// A capture over a served disk holds what the run wrote above the device: a resume whose hold
/// lost that chain is refused, and never runs a fresh writer over the bare device.
#[test]
fn a_resume_over_a_served_disk_whose_hold_lost_its_chain_is_refused() {
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    let request = crate::PauseRequest {
        mutation: crate::testing::mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    let paused = engine.pause(id, request).unwrap();
    let artifact = paused.checkpoint().unwrap();
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let held: crate::subsystems::HeldChains =
        serde_json::from_value(record.disk_chain.clone().unwrap()).unwrap();
    let hold = engine.core.hold_root(&held.hold).holds().join(&held.hold);
    let head = hold.join(&held.drives[0].head);
    let away = head.with_extension("away");
    std::fs::rename(&head, &away).unwrap();
    let refused = engine.resume(id, crate::testing::mutation()).unwrap_err();
    assert!(refused.to_string().contains("keeps no chain"), "{refused}");
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    std::fs::rename(&away, &head).unwrap();
    engine.resume(id, crate::testing::mutation()).unwrap();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Running);
}

#[test]
fn a_served_closure_whose_chain_is_decoded_here_maps_the_image_and_opens_no_memory_device() {
    let node = FakeNode::served();
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    let chain = crate::testing::memory_chain(&node, true, &[7]);
    let engine = node.engine();
    engine
        .core
        .flat_builds
        .note(chain, crate::testing::tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let offer = engine.core.plan_flat(Some(chain)).unwrap();
    let (mut remote, disk, _) = published_served(&node);
    let manifest = engine.core.chain_document(chain).unwrap().manifest.clone();
    if let Some(served) = remote.served.as_mut() {
        served.memory = Some(ServedChain {
            document: agentrun_identity::ObjectDigest::from_bytes(*chain.as_bytes()),
            manifest,
        });
    }
    let id = sandbox();
    let created = engine
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    // The image is the run's memory: no memory device opens, and the disk is still served.
    assert!(
        !node.host.calls().contains(&"restore over a memory device"),
        "{:?}",
        node.host.calls()
    );
    assert!(node.backings.memory.lock().is_empty());
    assert_eq!(node.backings.roots.lock().len(), 1);
    // Its first reads are read ahead.
    assert_eq!(
        node.host.read_aheads(),
        vec![(
            offer.image.clone(),
            vec![agentrun_vmm_driver::ByteRun {
                offset: agentrun_artifact_format::PAGE_SIZE,
                len: agentrun_artifact_format::PAGE_SIZE,
            }]
        )]
    );
    let view = engine.core.flat.view();
    assert_eq!((view[0].chain, view[0].leases), (Some(chain), 1));
}

/// A served closure whose memory chain is two generations (7, then 9) over a chain of its first
/// alone, of which the node decoded an image: the closure's chain, the closure and its disk.
fn served_over_a_prefix_image(
    node: &FakeNode,
) -> (
    agentrun_identity::ChainIdentity,
    RemoteCheckpoint,
    RemoteDisk,
) {
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    let engine = node.engine();
    let base = crate::testing::memory_chain(node, true, &[7]);
    engine.core.flat_builds.note(base, crate::testing::tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let chain = crate::testing::memory_chain(node, true, &[7, 9]);
    // The origin holds the chain's objects, which a publication over it holds whole first.
    let objects = node.settings.data_dir.join("published").join("objects");
    for entry in std::fs::read_dir(&objects).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        node.remote.objects.lock().insert(name, entry.path());
    }
    let (mut remote, disk, _) = published_served(node);
    let manifest = engine.core.chain_document(chain).unwrap().manifest.clone();
    if let Some(served) = remote.served.as_mut() {
        served.memory = Some(ServedChain {
            document: agentrun_identity::ObjectDigest::from_bytes(*chain.as_bytes()),
            manifest,
        });
    }
    (chain, remote, disk)
}

/// Writes `byte` into page `page` of the memory writer at `path` as a VMM's diff does.
fn write_memory_page(path: &std::path::Path, page: u64, byte: u8) {
    use std::os::unix::fs::FileExt;
    let file = std::fs::File::options().write(true).open(path).unwrap();
    let header = agentrun_cow::DeltaHeader::decode(&std::fs::read(path).unwrap()[..4096]).unwrap();
    file.write_all_at(&[byte; 4096], header.payload_offset() + page * 4096)
        .unwrap();
    file.write_all_at(&[1], 4096 + page).unwrap();
}

#[test]
fn a_served_closure_over_an_image_of_its_older_generations_maps_the_newer_from_a_part_device() {
    let node = FakeNode::served_layered();
    let (chain, remote, disk) = served_over_a_prefix_image(&node);
    let engine = node.engine();
    let id = sandbox();
    let created = engine
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk.clone()],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    // One memory backing: the device of the part of the newer generation, over the image the
    // run links.
    let memory = node.backings.memory.lock().clone();
    assert_eq!(memory.len(), 1);
    let device = memory[0].device.clone().unwrap();
    let part = device.part.clone().unwrap();
    assert_eq!(
        (part.chain, part.first, part.last),
        (
            agentrun_identity::ObjectDigest::from_bytes(*chain.as_bytes()).to_string(),
            1,
            1
        )
    );
    let local = node.local.clone().unwrap();
    let run = local.run_dir(id, agentrun_identity::ExecutionGeneration(1));
    assert_eq!(
        device.base.as_deref().and_then(std::path::Path::parent),
        Some(run.as_path())
    );
    // The run's chain: the part's descriptor over the image, the device beside it; the VMM is
    // lent the device in the descriptor's place.
    let head = crate::flat::part_name(chain, 1, 1);
    let header =
        agentrun_cow::DeltaHeader::decode(&std::fs::read(run.join(&head)).unwrap()[..4096])
            .unwrap();
    assert_eq!(
        header.part_kind,
        agentrun_cow::delta::PartKind::RemoteDescriptor
    );
    assert_eq!(
        (header.parent_kind, header.parent_name.as_str()),
        (agentrun_cow::delta::ParentKind::RawFile, "memory.base")
    );
    let lent = node.host.restored_layers();
    assert_eq!(lent.len(), 1);
    let (base, layers, runs) = &lent[0];
    assert_eq!(base, &run.join("memory.base"));
    assert_eq!(layers, &vec![run.join("memory.part.0.dev")]);
    let table =
        agentrun_cow::RunTable::decode(&std::fs::read(runs.as_ref().unwrap()).unwrap()).unwrap();
    assert_eq!(table.layers, 1);
    // The part owns every page: one packed range from the device's start.
    assert!(
        table
            .runs
            .iter()
            .all(|run| run.source == agentrun_cow::RunSource::Layer(1) && run.offset == run.first),
        "{table:?}"
    );
    // The settling loop is asked for the part's copy.
    let due = engine
        .core
        .flat_builds
        .due(std::time::Instant::now() + std::time::Duration::from_secs(3600));
    assert!(due.iter().any(|wanted| wanted.chain == chain), "{due:?}");

    // A snapshot: the guest wrote pages 0 and 2, and the seal's merge joins page 1 between
    // them and page 3 after them into one run, each read from the part's device.
    node.host.guests_write_nothing();
    write_memory_page(&run.join("memory.cow"), 0, 0xA0);
    write_memory_page(&run.join("memory.cow"), 2, 0xA2);
    let artifact = engine
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let held: crate::subsystems::HeldChains =
        serde_json::from_value(record.disk_chain.clone().unwrap()).unwrap();
    let hold = agentrun_chains::Hold::open(local.delta_root(), &held.hold).unwrap();
    let held_head = held.memory.clone().unwrap();
    let held_chain = hold.chain(&held_head).unwrap();
    assert_eq!(
        held_chain.sealed()[1].name,
        head,
        "the part lies under the layer"
    );
    let newest = std::fs::read(hold.dir().join(&held_chain.sealed()[0].name)).unwrap();
    let sealed = agentrun_cow::SealedDelta::decode(&newest).unwrap();
    assert_eq!(
        sealed
            .map()
            .owned()
            .map(|(page, _)| page)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    for (page, byte) in [(0usize, 0xA0u8), (1, 9), (2, 0xA2), (3, 9)] {
        let at = sealed.header().payload_offset() as usize + page * 4096;
        assert!(
            newest[at..at + 4096].iter().all(|b| *b == byte),
            "page {page} holds {byte:#x}"
        );
    }

    // Its publication stops at the part: one generation over the closure's chain, holding the
    // pages the guest's layer owns.
    engine
        .ensure_publication(crate::entry::publish::tests::order(
            artifact,
            agentrun_identity::OperationId::new_create(),
        ))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let sealed_chain = steps
        .iter()
        .find_map(|step| {
            step["memory"]["sealed"]["chain"]
                .as_str()
                .map(str::to_owned)
        })
        .unwrap_or_else(|| panic!("a sealed memory plan: {steps:#?}"));
    let published = agentrun_identity::ChainIdentity::parse(&sealed_chain).unwrap();
    let document = engine
        .core
        .chain_document(published)
        .unwrap()
        .document
        .clone();
    assert_eq!(document.generations.len(), 3);
    assert_eq!(document.generations[2].owned_pages, 4);

    // A fork of the snapshot stands on its own base and the part from its device: the guest's
    // layer above the part's device. The restore asks the build for the part's copy again.
    engine.core.flat_builds.ended(
        chain,
        crate::flat::BuildEnd::Built,
        std::time::Instant::now(),
    );
    let fork = sandbox();
    let mut request = node.boot_request(fork);
    request.source = StartSource::Checkpoint {
        artifact_id: artifact,
    };
    engine.create(request.clone()).unwrap();
    let memory = node.backings.memory.lock().clone();
    assert_eq!(memory.len(), 2);
    let fork_run = local.run_dir(fork, agentrun_identity::ExecutionGeneration(1));
    let device = memory[1].device.clone().unwrap();
    assert_eq!(
        (device.part.clone().unwrap().first, device.base.clone()),
        (1, Some(fork_run.join("memory.base")))
    );
    let due = engine
        .core
        .flat_builds
        .due(std::time::Instant::now() + std::time::Duration::from_secs(3600));
    assert!(due.iter().any(|wanted| wanted.chain == chain), "{due:?}");
    let lent = node.host.restored_layers();
    let (base, layers, _) = lent.last().unwrap();
    assert_eq!(base, &fork_run.join("memory.base"));
    assert_eq!(
        layers,
        &vec![
            fork_run.join(&held_chain.sealed()[0].name),
            fork_run.join("memory.part.0.dev")
        ]
    );

    // The settling loop fills the part, and the next restore of the chain maps the copy with
    // no device.
    assert_eq!(engine.build_flat(&|| false).built, 1);
    assert!(engine.core.parts.find(chain, 1, 1, None).is_some());
    let next = sandbox();
    engine
        .create_from_published(
            remote_request(&node, next, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(
        node.backings.memory.lock().len(),
        2,
        "no device for the copy"
    );
    let lent = node.host.restored_layers();
    let (_, layers, _) = lent.last().unwrap();
    let copy = local
        .run_dir(next, agentrun_identity::ExecutionGeneration(1))
        .join(&head);
    assert_eq!(layers, &vec![copy]);
    // So does the next fork of the snapshot: the copy in the descriptor's place.
    let again = sandbox();
    request.sandbox_id = again;
    engine.create(request).unwrap();
    assert_eq!(
        node.backings.memory.lock().len(),
        2,
        "no device for the copy"
    );
    let again_run = local.run_dir(again, agentrun_identity::ExecutionGeneration(1));
    let lent = node.host.restored_layers();
    let (_, layers, runs) = lent.last().unwrap();
    assert_eq!(
        layers,
        &vec![
            again_run.join(&held_chain.sealed()[0].name),
            again_run.join(&head)
        ]
    );
    use std::os::unix::fs::MetadataExt;
    assert_eq!(
        std::fs::metadata(again_run.join(&head)).unwrap().ino(),
        std::fs::metadata(&engine.core.parts.find(chain, 1, 1, None).unwrap().path)
            .unwrap()
            .ino()
    );
    // Its run table maps the copy's payload, not a device's packing.
    let table =
        agentrun_cow::RunTable::decode(&std::fs::read(runs.as_ref().unwrap()).unwrap()).unwrap();
    assert_eq!(table.layers, 2);
}

/// A held chain over a part whose base was a device, as a capture over a template pushed here
/// holds it: a fork maps an image of the generations below the part in the device's place, with
/// the part from its device over it, then its filled copy once the build filled one.
#[test]
fn a_held_chain_over_a_part_on_a_device_maps_an_image_of_the_generations_below_it() {
    use std::os::unix::fs::MetadataExt;
    let node = FakeNode::served_layered();
    let (chain, remote, disk) = served_over_a_prefix_image(&node);
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    let artifact = engine
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    let local = node.local.clone().unwrap();
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let held: crate::subsystems::HeldChains =
        serde_json::from_value(record.disk_chain.clone().unwrap()).unwrap();
    let hold = agentrun_chains::Hold::open(local.delta_root(), &held.hold).unwrap();
    let head = crate::flat::part_name(chain, 1, 1);
    let descriptor = hold.dir().join(&head);
    let bytes = std::fs::read(&descriptor).unwrap();
    let sealed = agentrun_cow::SealedDelta::decode(&bytes).unwrap();
    let mut header = sealed.header().clone();
    header.parent_kind = agentrun_cow::delta::ParentKind::DeviceDescriptor;
    std::fs::remove_file(&descriptor).unwrap();
    agentrun_cow::file::write_descriptor(&descriptor, &header, sealed.map()).unwrap();
    let offer = engine
        .core
        .plan_under_part(std::path::Path::new(&record.directory))
        .unwrap();
    assert_eq!((offer.generations, offer.under_hold), (1, true));
    assert!(offer.part.is_none());

    let fork = sandbox();
    let mut request = node.boot_request(fork);
    request.source = StartSource::Checkpoint {
        artifact_id: artifact,
    };
    engine.create(request.clone()).unwrap();
    let run = local.run_dir(fork, agentrun_identity::ExecutionGeneration(1));
    // The part device stands over the image the run links, not over a device of its own.
    let memory = node.backings.memory.lock().clone();
    let device = memory.last().unwrap().device.clone().unwrap();
    assert_eq!(device.base, Some(run.join("memory.base")));
    let link = run.join(format!("flat-memory-{}", offer.id));
    assert_eq!(
        std::fs::metadata(run.join("memory.base")).unwrap().ino(),
        std::fs::metadata(&link).unwrap().ino()
    );
    assert_eq!(
        std::fs::metadata(&link).unwrap().ino(),
        std::fs::metadata(&offer.image).unwrap().ino()
    );
    let restamped =
        agentrun_cow::DeltaHeader::decode(&std::fs::read(run.join(&head)).unwrap()[..4096])
            .unwrap();
    assert_eq!(
        restamped.parent_kind,
        agentrun_cow::delta::ParentKind::RawFile
    );
    let lent = node.host.restored_layers();
    let (base, layers, _) = lent.last().unwrap();
    assert_eq!(base, &run.join("memory.base"));
    assert_eq!(layers.last(), Some(&run.join("memory.part.0.dev")));

    // Once the build filled the part, the next fork maps the copy over the image: no device.
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let devices = node.backings.memory.lock().len();
    let again = sandbox();
    request.sandbox_id = again;
    engine.create(request).unwrap();
    assert_eq!(
        node.backings.memory.lock().len(),
        devices,
        "no device for the copy"
    );
    let run = local.run_dir(again, agentrun_identity::ExecutionGeneration(1));
    let lent = node.host.restored_layers();
    let (_, layers, _) = lent.last().unwrap();
    assert_eq!(layers.last(), Some(&run.join(&head)));
    assert_eq!(
        std::fs::metadata(run.join(&head)).unwrap().ino(),
        std::fs::metadata(&engine.core.parts.find(chain, 1, 1, None).unwrap().path)
            .unwrap()
            .ino()
    );
}

#[test]
fn a_checkpoint_captured_over_a_served_closure_is_not_planned_as_the_closure_s_chain() {
    let node = FakeNode::served();
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    let chain = crate::testing::memory_chain(&node, true, &[7]);
    let engine = node.engine();
    engine
        .core
        .flat_builds
        .note(chain, crate::testing::tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let (mut remote, disk, _) = published_served(&node);
    let manifest = engine.core.chain_document(chain).unwrap().manifest.clone();
    if let Some(served) = remote.served.as_mut() {
        served.memory = Some(ServedChain {
            document: agentrun_identity::ObjectDigest::from_bytes(*chain.as_bytes()),
            manifest,
        });
    }
    let id = sandbox();
    engine
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    let artifact = engine
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    // The snapshot carries the closure's served record, and its memory is its own: a fork of it
    // does not map the closure's image, which only the first run leased.
    let fork = sandbox();
    let mut request = node.boot_request(fork);
    request.source = StartSource::Checkpoint {
        artifact_id: artifact,
    };
    engine.create(request).unwrap();
    let view = engine.core.flat.view();
    assert_eq!(
        (view[0].chain, view[0].leases),
        (Some(chain), 1),
        "{view:?}"
    );
}

#[test]
fn a_served_closure_restores_over_the_remote_process_devices() {
    let node = FakeNode::served();
    let (remote, disk, drive) = published_served(&node);
    let id = sandbox();
    let created = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk.clone()],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    // Only the closure's own files were fetched: no layer of the disk, no memory.
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert!(
        node.host.calls().contains(&"restore over a memory device"),
        "{:?}",
        node.host.calls()
    );
    let memory = node.backings.memory.lock().clone();
    assert_eq!(memory.len(), 1);
    assert_eq!(memory[0].sandbox, id);
    assert_eq!(memory[0].tenant_id, id.tenant());
    assert_eq!(memory[0].manifest, "{\"memory chain\":1}");
    let roots = node.backings.roots.lock().clone();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].manifest.as_bytes(), disk.document.as_slice());
    assert_eq!(roots[0].execution, memory[0].execution);

    // The closure holds holes and its served record; nothing of the disk is laid out.
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    assert_eq!(
        std::fs::metadata(closure.join(crate::testing::MEMORY_FILE))
            .unwrap()
            .len(),
        1 << 20
    );
    let served = crate::subsystems::ServedClosure::read(&closure)
        .unwrap()
        .unwrap();
    assert_eq!(served.disks.len(), 1);
    assert_eq!(served.disks[0].drive, drive);
    assert!(
        std::fs::read_dir(node.dir.path().join("published"))
            .map(|dir| dir.count() == 0)
            .unwrap_or(true)
    );

    // The run's writer stands on the device's descriptor.
    let view = node.engine().get(id).unwrap();
    let run = node.local.as_ref().unwrap().run_dir(id, view.generation());
    let descriptor =
        std::fs::read(run.join(agentrun_chains::device_descriptor_name(drive))).unwrap();
    let descriptor = agentrun_cow::DeviceDescriptor::decode(&descriptor).unwrap();
    assert_eq!(descriptor.name, agentrun_chains::device_alias(drive));
    assert_eq!(descriptor.disk_sequence, 7);
    let header = std::fs::read(run.join(writer_name(drive))).unwrap();
    let header = agentrun_cow::DeltaHeader::decode(&header[..4096]).unwrap();
    assert_eq!(
        header.parent_kind,
        agentrun_cow::delta::ParentKind::DeviceDescriptor
    );

    // The kill's VMM exit closes the run's backings.
    node.engine().kill(id, crate::testing::mutation()).unwrap();
    node.engine().run_chores();
    let closed = node.backings.closed.lock().clone();
    assert!(
        closed
            .iter()
            .any(|(kind, _, _)| *kind == BackingKind::Memory)
    );
    assert!(
        closed
            .iter()
            .any(|(kind, _, _)| *kind == BackingKind::Rootfs)
    );

    // A second restore of the held closure opens backings of its own and fetches nothing.
    let again = sandbox();
    node.engine()
        .create_from_published(
            remote_request(&node, again, &remote),
            remote.clone(),
            Vec::new(),
        )
        .unwrap();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert_eq!(node.backings.memory.lock().len(), 2);
}

#[test]
fn a_served_restore_sends_its_memory_open_before_its_disks_and_reads_the_answer_after() {
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    let id = sandbox();
    node.engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    // The remote process opens the memory device while the disks are laid out, on the
    // layout's own thread: no thread is made for the open.
    assert_eq!(
        *node.backings.events.lock(),
        ["memory sent", "root opened", "memory answered"]
    );
}

#[test]
fn a_restore_whose_disks_fail_reads_its_sent_memory_open_and_closes_the_backing() {
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    node.backings.refuse_roots.store(true, Ordering::SeqCst);
    let id = sandbox();
    node.engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap_err();
    assert_eq!(
        *node.backings.events.lock(),
        ["memory sent", "root opened", "memory answered"]
    );
    // The answer read, the device the remote process opened is closed with the failed run.
    assert_eq!(node.backings.memory.lock().len(), 1);
    assert!(
        node.backings
            .closed
            .lock()
            .iter()
            .any(|(kind, _, _)| *kind == BackingKind::Memory),
        "{:?}",
        node.backings.closed.lock()
    );
    assert!(!node.host.calls().contains(&"restore over a memory device"));
}

#[test]
fn a_serving_node_lays_out_the_disk_of_a_start_that_allows_no_served_root() {
    let node = FakeNode::served();
    let (remote, disk, drive) = published_served(&node);
    let id = sandbox();
    let options = crate::StartOptions {
        roots: crate::RootSet {
            served: false,
            assembled: true,
        },
        ..crate::StartOptions::default()
    };
    let created = node
        .engine()
        .create_from_published_with(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
            options,
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    // The memory is still the remote process's; the disk is laid out, not served.
    assert_eq!(node.backings.memory.lock().len(), 1);
    assert!(node.backings.roots.lock().is_empty());
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    let served = crate::subsystems::ServedClosure::read(&closure)
        .unwrap()
        .unwrap();
    assert!(served.disks.is_empty());
    assert!(served.memory.is_some());
    assert!(closure.join(image_name(drive)).is_file());
    let head = sealed_name(&format!("remote-{}", remote.artifact_id), drive, None);
    assert_eq!(
        hold_of(&node, remote.artifact_id)
            .chain(&head)
            .unwrap()
            .sealed()
            .len(),
        1
    );
}

#[test]
fn a_served_only_start_is_refused_before_any_fetch_where_its_disk_would_be_laid_out() {
    let node = FakeNode::local();
    let (remote, disk, _, _) = published_chain(&node, false);
    let id = sandbox();
    let options = crate::StartOptions {
        roots: crate::RootSet {
            served: true,
            assembled: false,
        },
        ..crate::StartOptions::default()
    };
    let error = node
        .engine()
        .create_from_published_with(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
            options,
        )
        .unwrap_err();
    let EngineError::Refused { refusal, .. } = &error else {
        panic!("{error}");
    };
    // This node serves no disks now: a fault of the node, not a verdict on the request.
    assert_eq!(refusal.code(), agentrun_launch::RefusalCode::NodeFault);
    assert_eq!(
        refusal.subject(),
        Some(&agentrun_launch::RefusalSubject::RootRealization(
            "served".to_owned()
        ))
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    assert!(matches!(
        node.engine().get(id),
        Err(EngineError::NotFound { .. })
    ));
}

#[test]
fn a_backing_that_cannot_open_unwinds_the_start() {
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    node.backings.refuse.store(true, Ordering::SeqCst);
    let live = node.host.live().len();
    let id = sandbox();
    let error = node
        .engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap_err();
    assert!(matches!(error, EngineError::Undone { .. }), "{error}");
    assert_eq!(error.disposition(), agentrun_error::Disposition::NotApplied);
    assert!(
        node.engine()
            .get(id)
            .is_ok_and(|view| view.state() != NodeState::Running)
            || node.engine().get(id).is_err()
    );
    assert_eq!(node.host.live().len(), live);
    assert!(!node.host.calls().contains(&"restore over a memory device"));
}

#[test]
fn a_node_that_serves_no_memory_refuses_a_chain_that_does_not_decode_before_any_fetch() {
    let node = FakeNode::local();
    let (remote, disk, _) = published_served(&node);
    let error = node
        .engine()
        .create_from_published(
            remote_request(&node, sandbox(), &remote),
            remote,
            vec![disk],
        )
        .unwrap_err();
    assert!(
        matches!(error, EngineError::ArtifactUnavailable { .. }),
        "{error}"
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    assert!(node.remote.flattens.lock().is_empty());
}

/// A memory chain of `pages` zero pages encoded into the node's publication store, as a peer
/// import installs one: its manifest text.
fn stored_memory_chain(node: &FakeNode, artifact: ArtifactId, pages: u64) -> String {
    stored_chain_of(
        node,
        artifact,
        &vec![0; usize::try_from(pages).unwrap() * 4096],
    )
}

/// The chain of one generation of `memory`, whose objects the node holds.
fn stored_chain_of(node: &FakeNode, artifact: ArtifactId, memory: &[u8]) -> String {
    let work = tempfile::tempdir().unwrap();
    let image = work.path().join("memory");
    std::fs::write(&image, memory).unwrap();
    let state = work.path().join("state");
    std::fs::write(&state, b"vm state").unwrap();
    let store = agentrun_publication::store::PublicationStore::open(
        &node.settings.data_dir.join("published"),
    )
    .unwrap();
    let encoded = agentrun_publication::memory::encode_seed(
        &store,
        &agentrun_publication::memory::SeedInput {
            image: &image,
            state: &state,
            regions: &[agentrun_artifact_format::Region {
                guest_base: 0,
                len: memory.len() as u64,
            }],
            vmm: agentrun_artifact_format::VmmIdentity {
                backend: "simulated".to_owned(),
                snapshot_format: "sim-v1".to_owned(),
                cpu_template: "T0".to_owned(),
            },
            compression: Default::default(),
            subject: artifact,
            producer: "test",
        },
        &agentrun_publication::Stop::new(),
    )
    .unwrap();
    String::from_utf8(encoded.document.bytes().to_vec()).unwrap()
}

#[test]
fn a_node_that_serves_no_memory_decodes_a_chained_memory_into_its_file() {
    let node = FakeNode::local();
    let (mut remote, disk, _) = published_served(&node);
    let manifest = stored_memory_chain(&node, remote.artifact_id, 256);
    let served = remote.served.as_mut().unwrap();
    served.memory = Some(ServedChain {
        document: agentrun_identity::ObjectDigest::of_bytes(manifest.as_bytes()),
        manifest: manifest.clone(),
    });
    let id = sandbox();
    let created = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert!(!node.host.calls().contains(&"restore over a memory device"));
    // The chain's objects were read where the store holds them: the closure's files and the
    // disk's layers were fetched, never an object of the chain.
    let flattens = node.remote.flattens.lock().clone();
    assert_eq!(flattens.len(), 1);
    assert_eq!(flattens[0].manifest, manifest);
    assert!(
        flattens[0]
            .roots
            .contains(&node.settings.data_dir.join("published").join("objects"))
    );
    assert!(!flattens[0].keep_writable);
    // The closure holds the decoded file the chain stood for, and no served record.
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    assert_eq!(
        std::fs::metadata(closure.join(crate::testing::MEMORY_FILE))
            .unwrap()
            .len(),
        256 * 4096
    );
    assert!(
        crate::subsystems::ServedClosure::read(&closure)
            .unwrap()
            .is_none()
    );
    // Nothing fetched beside the staging stays.
    let left: Vec<_> = std::fs::read_dir(node.settings.snapshots_dir())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .filter(|name| name.to_string_lossy().ends_with(".memory"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_node_that_serves_no_memory_restores_layers_from_the_base_their_chain_decodes_into() {
    let node = FakeNode::local();
    let (mut remote, disk, _) = published_served(&node);
    let manifest = stored_memory_chain(&node, remote.artifact_id, 256);
    remote.served.as_mut().unwrap().memory = Some(ServedChain {
        document: agentrun_identity::ObjectDigest::of_bytes(manifest.as_bytes()),
        manifest,
    });
    // A checkpoint taken as layers over a base publishes a chain that stands for the base's
    // file, not for the file a capture of an image writes.
    assert_eq!(remote.holes.len(), 1);
    crate::subsystems::MEMORY_BASE.clone_into(&mut remote.holes[0].0);
    let id = sandbox();
    let created = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    let base = closure.join(crate::subsystems::MEMORY_BASE);
    assert_eq!(std::fs::metadata(&base).unwrap().len(), 256 * 4096);
    assert!(!closure.join(crate::testing::MEMORY_FILE).exists());
}

/// Marks the checkpoint `remote` publishes as a running handoff's held capture taken after
/// rounds: its record names the diff the rounds' chain completes.
fn published_diff(node: &FakeNode, remote: &mut RemoteCheckpoint) {
    let file = remote
        .files
        .iter_mut()
        .find(|file| file.name == crate::testing::CHECKPOINT_FILE)
        .unwrap();
    let path = node
        .remote
        .objects
        .lock()
        .get(&file.digest)
        .cloned()
        .unwrap();
    crate::testing::FakeDriver::mark_diff(path.parent().unwrap());
    file.size = std::fs::metadata(&path).unwrap().len();
}

/// The directory a fetch placed the closure of `remote` in, and whether its record still names
/// its memory a diff.
fn placed_diff(node: &FakeNode, remote: &RemoteCheckpoint) -> (PathBuf, bool) {
    let engine = node.engine();
    let record = crate::entry::create::load_checkpoint(&engine.core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    assert!(super::is_fetched_closure(&closure));
    let diff = crate::entry::rounds::is_diff_over_rounds(&engine.core, &closure);
    (closure, diff)
}

#[test]
fn a_held_diff_s_closure_restores_over_the_device_of_the_chain_its_target_serves() {
    let node = FakeNode::served();
    let (mut remote, disk, _) = published_served(&node);
    published_diff(&node, &mut remote);
    let id = sandbox();
    let created = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    // The device of the chain stands in the diff file's place, a hole: the record keeps the
    // diff, which the driver never maps.
    assert!(node.host.calls().contains(&"restore over a memory device"));
    assert!(!node.host.calls().contains(&"memory_laid_whole"));
    let (closure, diff) = placed_diff(&node, &remote);
    assert!(diff, "the served closure's record still names the diff");
    assert!(crate::entry::create::served_chain(&closure).is_some());
}

#[test]
fn a_held_diff_s_chain_laid_out_whole_on_its_target_restores_as_an_image() {
    let node = FakeNode::local();
    let (mut remote, disk, _) = published_served(&node);
    let manifest = stored_memory_chain(&node, remote.artifact_id, 256);
    remote.served.as_mut().unwrap().memory = Some(ServedChain {
        document: agentrun_identity::ObjectDigest::of_bytes(manifest.as_bytes()),
        manifest,
    });
    published_diff(&node, &mut remote);
    let id = sandbox();
    let created = node
        .engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    // The chain was decoded whole into the diff's file, which the record names an image now:
    // the restore maps it, and no driver refuses it as a diff.
    assert_eq!(node.remote.flattens.lock().len(), 1);
    assert!(!node.host.calls().contains(&"restore over a memory device"));
    assert!(node.host.calls().contains(&"memory_laid_whole"));
    let (closure, diff) = placed_diff(&node, &remote);
    assert!(!diff, "the laid-out closure's record names an image");
    assert!(crate::entry::create::served_chain(&closure).is_none());
}

#[test]
fn a_closure_that_carries_a_held_diff_alone_is_refused_before_it_is_placed() {
    for node in [FakeNode::new(), FakeNode::served(), FakeNode::local()] {
        let mut remote = published(&node);
        published_diff(&node, &mut remote);
        let asked = node.host.calls().len();
        let error = node
            .engine()
            .create_from_remote(remote_request(&node, sandbox(), &remote), remote.clone())
            .unwrap_err();
        assert!(
            matches!(error, EngineError::ArtifactUnavailable { .. }),
            "{error}"
        );
        assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
        assert!(
            !node.host.calls()[asked..].contains(&"restore"),
            "no VMM is asked"
        );
        // Nothing of the closure is placed or recorded.
        assert!(
            crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id)
                .is_err()
        );
        let placed: Vec<_> = std::fs::read_dir(node.settings.snapshots_dir())
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(&remote.artifact_id.to_string()))
            .collect();
        assert!(placed.is_empty(), "{placed:?}");
    }
}

#[test]
fn a_lost_backing_ends_its_run_and_only_its_run() {
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    let id = sandbox();
    node.engine()
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    let generation = node.engine().get(id).unwrap().generation().0;
    // Another run's verdict, and a sandbox the node does not hold, end nothing.
    assert!(!node.engine().end_lost_backing(id, generation + 1).unwrap());
    assert!(!node.engine().end_lost_backing(sandbox(), 1).unwrap());
    assert!(node.engine().end_lost_backing(id, generation).unwrap());
    let view = node.engine().get(id).unwrap();
    assert_eq!(view.state(), NodeState::Ended);
    assert_eq!(view.end_reason(), Some("backing_lost"));
    // The run's backings close once its VMM exited.
    node.engine().run_chores();
    assert!(!node.backings.closed.lock().is_empty());
    // A second verdict finds the run ended.
    assert!(!node.engine().end_lost_backing(id, generation).unwrap());
}

/// A VMM may exit for its backing's end before a keeper hears of that end.
#[test]
fn a_vmm_that_exits_once_its_backing_ended_ends_its_run_for_the_backing() {
    let node = FakeNode::served();
    let engine = node.engine();
    let (remote, disk, _) = published_served(&node);
    for (ended, reason) in [(false, "vmm_exited"), (true, "backing_lost")] {
        let id = sandbox();
        engine
            .create_from_published(
                remote_request(&node, id, &remote),
                remote.clone(),
                vec![disk.clone()],
            )
            .unwrap();
        node.backings.ended.store(ended, Ordering::SeqCst);
        let vmm = engine.get(id).unwrap().backend_id().unwrap();
        node.host.crash(vmm, false);
        assert_eq!(engine.run_chores(), 1);
        let view = engine.get(id).unwrap();
        assert_eq!(view.state(), NodeState::Ended);
        assert_eq!(view.end_reason(), Some(reason));
    }
}

/// A verdict on a run whose row does not run waits on no lock: a start or a restore holds its
/// sandbox's lock while its row does not run yet, and a later pass judges the run once it runs.
#[test]
fn a_lost_backing_of_a_run_that_does_not_run_waits_on_no_lock() {
    let node = FakeNode::served();
    let id = sandbox();
    let _held = node
        .engine()
        .core
        .lock(id, crate::engine::Access::Recovery)
        .unwrap();
    let engine = node.engine().clone();
    let (sent, answered) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = sent.send(
            engine
                .end_lost_backing(id, 1)
                .map_err(|error| error.to_string()),
        );
    });
    let answer = answered
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the verdict waits on no lock");
    assert!(!answer.unwrap());
}

#[test]
fn an_object_the_root_grants_a_copy_is_fetched_by_that_copy() {
    let digest = agentrun_identity::ObjectDigest::of_bytes(b"a layer");
    let name = agentrun_artifact_format::ObjectName::Content(digest);
    let copy = agentrun_identity::CopyId::new_v7();
    let grants = vec![agentrun_node_channel::records::backing::Grant {
        blob: name.to_string(),
        copy,
    }];
    assert_eq!(
        super::granted_key(&grants, name),
        format!("objects/{name}.{copy}")
    );
    // An object no copy is granted for is keyed by its name.
    assert_eq!(super::granted_key(&[], name), name.to_string());
}

#[test]
fn a_served_record_a_closure_carries_is_dropped_for_the_one_its_root_serves() {
    let node = FakeNode::new();
    let mut remote = published(&node);
    // The source's checkpoint stood on devices of its own: its record travels as a file.
    let carried = node.dir.path().join("carried");
    std::fs::create_dir_all(&carried).unwrap();
    let source = crate::subsystems::ServedClosure {
        source: "sha256:source".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    };
    std::fs::write(
        carried.join(crate::subsystems::SERVED_CLOSURE),
        serde_json::to_vec(&source).unwrap(),
    )
    .unwrap();
    remote
        .files
        .extend(node.remote.publish_dir(&carried, "carried"));
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_from_remote(remote_request(&node, id, &remote), remote.clone())
        .unwrap();
    // The root serves nothing: the closure keeps no served record.
    let record = crate::entry::create::load_checkpoint(&engine.core, &remote.artifact_id).unwrap();
    let directory = PathBuf::from(&record.directory);
    assert!(
        crate::subsystems::ServedClosure::read(&directory)
            .unwrap()
            .is_none()
    );
}

/// A sandbox restored with its template disk served by the remote process and its memory a
/// file of the closure: the node, the sandbox, the drive and the disk's chain.
fn over_a_served_disk() -> (FakeNode, agentrun_identity::SandboxId, u32, RemoteDisk) {
    let node = FakeNode::served();
    let (mut remote, disk, _, drive) = published_chain(&node, false);
    remote.served = Some(ServedClosure {
        source: "sha256:0123".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    });
    let id = sandbox();
    node.engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote,
            vec![disk.clone()],
        )
        .unwrap();
    (node, id, drive, disk)
}

/// The disk plan an encode step names, wherever the step's JSON holds it.
fn disk_plan(value: &serde_json::Value) -> Option<serde_json::Value> {
    match value {
        serde_json::Value::Object(map) => map
            .get("disk")
            .filter(|plan| !plan.is_null())
            .cloned()
            .or_else(|| map.values().find_map(disk_plan)),
        serde_json::Value::Array(items) => items.iter().find_map(disk_plan),
        _ => None,
    }
}

#[test]
fn a_checkpoint_over_a_served_disk_is_published_as_layers_over_the_served_chain() {
    let (node, id, drive, disk) = over_a_served_disk();
    let engine = node.engine();
    let artifact = engine
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    // The seal stood a hole of the chain's size for the drive's image, beside the closure's
    // served record.
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    let directory = PathBuf::from(&record.directory);
    let image = std::fs::metadata(directory.join(image_name(drive))).unwrap();
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    assert_eq!(image.len(), document.virtual_size);
    let served = crate::subsystems::ServedClosure::read(&directory)
        .unwrap()
        .unwrap();
    assert_eq!(served.disks[0].drive, drive);
    let fetches = node.remote.fetches.load(Ordering::SeqCst);

    engine
        .ensure_publication(crate::entry::publish::tests::order(
            artifact,
            agentrun_identity::OperationId::new_create(),
        ))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    // The served chain's layers were fetched into the store once, and the disk's plan lays the
    // checkpoint's deltas over that chain, standing for the drive's image.
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), fetches + 1);
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    for layer in &document.document().lowers {
        assert!(store.holds(&layer.name, layer.encoded_size));
    }
    let steps = node.publisher.state.lock().steps.clone();
    let plan = steps.iter().find_map(disk_plan).expect("a disk plan");
    let local = &plan["local"];
    assert_eq!(local["file"], image_name(drive), "{plan}");
    assert!(local["base"]["chain"].is_string(), "{plan}");
    assert_eq!(local["content_names"], true, "{plan}");
    assert!(!local["deltas"].as_array().unwrap().is_empty(), "{plan}");
}

#[test]
fn a_cut_over_a_served_disk_carries_the_first_reads_its_device_recorded_as_its_prefetch() {
    let (node, id, drive, _) = over_a_served_disk();
    *node.backings.root_reads.lock() =
        Some(agentrun_node_channel::records::backing::DiskReadRecord {
            version: agentrun_node_channel::records::RecordVersion::CURRENT,
            reads: 4,
            full: false,
            block_bytes: 4096,
            runs: vec![[9, 2], [0, 1]],
        });
    let engine = node.engine();
    let artifact = engine
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    // The seal flushed the run's root device and kept its record in the checkpoint's hold.
    assert_eq!(node.backings.root_flushes.lock().len(), 1);
    assert_eq!(node.backings.root_flushes.lock()[0].0, id);
    engine
        .ensure_publication(crate::entry::publish::tests::order(
            artifact,
            agentrun_identity::OperationId::new_create(),
        ))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let plan = steps.iter().find_map(disk_plan).expect("a disk plan");
    let local = &plan["local"];
    assert_eq!(local["file"], image_name(drive), "{plan}");
    assert_eq!(
        local["recorded"],
        serde_json::json!([[36864, 8192], [0, 4096]]),
        "{plan}"
    );
}

#[test]
fn a_cut_over_a_served_disk_whose_device_recorded_nothing_keeps_its_parents_hint() {
    let (node, id, _, _) = over_a_served_disk();
    let engine = node.engine();
    let artifact = engine
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    engine
        .ensure_publication(crate::entry::publish::tests::order(
            artifact,
            agentrun_identity::OperationId::new_create(),
        ))
        .unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let plan = steps.iter().find_map(disk_plan).expect("a disk plan");
    assert!(plan["local"].get("recorded").is_none(), "{plan}");
}

#[test]
fn a_cold_boot_over_a_served_disk_opens_its_device_again_and_no_memory() {
    let node = FakeNode::served();
    let (remote, disk, drive) = published_served(&node);
    let id = sandbox();
    let engine = node.engine();
    engine
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    let pause_disks = || crate::PauseRequest {
        mutation: crate::testing::mutation(),
        filesystem_only: true,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    engine.pause(id, pause_disks()).unwrap();
    engine.run_chores();
    let opened = node.backings.roots.lock().len();

    // A device that does not open leaves the sandbox paused, to be resumed later.
    node.backings.refuse_roots.store(true, Ordering::SeqCst);
    engine.resume(id, crate::testing::mutation()).unwrap_err();
    assert_eq!(engine.get(id).unwrap().state(), NodeState::Paused);
    node.backings.refuse_roots.store(false, Ordering::SeqCst);

    let resumed = engine.resume(id, crate::testing::mutation()).unwrap();
    assert_eq!(resumed.state(), NodeState::Running);
    let roots = node.backings.roots.lock().clone();
    assert_eq!(roots.len(), opened + 1);
    let last = roots.last().unwrap();
    assert_eq!(last.manifest, roots[0].manifest);
    assert_eq!(last.execution, resumed.generation().0);
    // The guest booted: its memory is new, and nothing it captures stands on the closure's.
    assert_eq!(node.backings.memory.lock().len(), 1);
    let local = node.local.as_ref().unwrap();
    let run = local.run_dir(id, resumed.generation());
    let served = crate::subsystems::ServedClosure::read(&run)
        .unwrap()
        .unwrap();
    assert!(served.memory.is_none());
    assert_eq!(served.disks[0].drive, drive);
    // The writer lies over what the guest wrote before its pause, and that over the device.
    let chain = agentrun_chains::DiskChain::from_writer(&run, &writer_name(drive)).unwrap();
    assert_eq!(
        chain.base().0,
        agentrun_cow::delta::ParentKind::DeviceDescriptor
    );
    assert_eq!(chain.sealed().len(), 1);

    // It pauses and boots once more, and its end closes what it stood on.
    engine.pause(id, pause_disks()).unwrap();
    engine.run_chores();
    let again = engine.resume(id, crate::testing::mutation()).unwrap();
    engine.kill(id, crate::testing::mutation()).unwrap();
    engine.run_chores();
    let closed = node.backings.closed.lock().clone();
    for generation in [resumed.generation().0, again.generation().0] {
        assert!(
            closed.iter().any(
                |(kind, execution, _)| *kind == BackingKind::Rootfs && *execution == generation
            ),
            "{closed:?}"
        );
    }
}

#[test]
fn a_fetched_closure_s_held_entry_is_learned_again_after_a_restart() {
    let mut node = FakeNode::new();
    let remote = published(&node);
    let id = sandbox();
    node.engine()
        .create_from_remote(remote_request(&node, id, &remote), remote.clone())
        .unwrap();
    node.restart();
    let restarted = node.engine();
    assert!(restarted.held_manifests().is_empty());
    let told = restarted.held_update((1, 1)).unwrap();
    assert!(told.replace);
    let (manifest, objects) = remote.holds.clone().unwrap();
    assert_eq!(restarted.held_manifests(), vec![manifest]);
    assert_eq!(
        told.learned[0].objects,
        objects
            .iter()
            .map(|object| object.as_bytes().to_vec())
            .collect::<Vec<_>>()
    );
}

/// The hold a checkpoint's record names.
fn hold_of_checkpoint(node: &FakeNode, artifact: ArtifactId) -> Hold {
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    let held: crate::subsystems::HeldChains =
        serde_json::from_value(record.disk_chain.unwrap()).unwrap();
    Hold::open(node.local.as_ref().unwrap().delta_root(), &held.hold).unwrap()
}

#[test]
fn a_recorder_s_reads_count_from_the_first_calls_of_its_guest() {
    use crate::entry::recorder::FirstCalls;
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    let id = sandbox();
    let created = (node.engine())
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    // A create runs no command of a build.
    assert!(node.guest.script.lock().execs.is_empty());
    *node.backings.memory_record.lock() =
        Some(agentrun_node_channel::records::backing::MemoryReadRecord {
            version: agentrun_node_channel::records::RecordVersion::CURRENT,
            reads: 5,
            full: false,
            runs: vec![[40, 3], [2, 2]],
        });
    let application = |timeout_ms: u32| {
        let application = serde_json::json!({
            "command": {"argv": ["/app"]},
            "readiness": {
                "probe": {"kind": "tcp", "port": 80},
                "period_ms": 1,
                "timeout_ms": timeout_ms,
            },
        });
        serde_json::from_value(application).unwrap()
    };
    let start = serde_json::json!({"prime": [{"argv": ["warm"], "timeout_ms": 1_000}]});
    let prime = crate::StartupPrime::of(&start).unwrap();
    let operation = agentrun_identity::OperationId::from_uuid(agentrun_identity::Uuid::now_v7());
    let record = |timeout_ms: u32| {
        let application = application(timeout_ms);
        let first = FirstCalls {
            application: Some(&application),
            prime: prime.as_ref(),
        };
        (node.engine()).record_reads(id, operation, created.sandbox.generation(), first)
    };
    let flushes = || node.backings.memory_flushes.lock().len();
    // A check that never passes ends the record, before a command ran or a read was counted.
    node.guest.script.lock().unready_probes = usize::MAX;
    let error = record(20).unwrap_err();
    assert!(error.to_string().contains("readiness check"), "{error}");
    assert!(node.guest.script.lock().execs.is_empty());
    assert_eq!(flushes(), 0);
    // So does a command that fails, once the check passed.
    {
        let mut script = node.guest.script.lock();
        script.unready_probes = 3;
        script.probes = 0;
        script
            .program_ends
            .insert("warm".to_owned(), crate::subsystems::CommandEnd::TimedOut);
    }
    let error = record(10_000).unwrap_err();
    assert!(error.to_string().contains("prime"), "{error}");
    assert_eq!(node.guest.script.lock().probes, 4);
    assert_eq!(flushes(), 0);

    node.guest.script.lock().program_ends.clear();
    let settled = record(10_000).unwrap();
    assert!(settled.quiet, "the guest stopped reading");
    let runs: Vec<_> = (settled.runs.iter())
        .map(|run| (run.first_page, run.pages))
        .collect();
    assert_eq!(runs, [(40, 3), (2, 2)]);
    assert!(flushes() > 1);
    let script = node.guest.script.lock();
    let (of, key, _) = script.execs.last().unwrap();
    assert_eq!(*of, id);
    // The restored guest has seen the build's keys: these are others.
    assert!(key.ends_with(":prime:record:0"), "{key}");
}

#[test]
fn a_capture_over_a_memory_device_keeps_its_read_record_and_a_failed_flush_costs_the_hint_only() {
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    let id = sandbox();
    node.engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    *node.backings.memory_record.lock() =
        Some(agentrun_node_channel::records::backing::MemoryReadRecord {
            version: agentrun_node_channel::records::RecordVersion::CURRENT,
            reads: 5,
            full: false,
            runs: vec![[40, 3], [2, 2]],
        });
    let snapshot = || {
        node.engine()
            .snapshot(
                id,
                crate::SnapshotRequest {
                    mutation: crate::testing::mutation(),
                    hook_timeout_ms: None,
                },
            )
            .unwrap()
            .artifact_id
    };
    let first = snapshot();
    // One flush a snapshot, and the record is kept in the checkpoint's hold.
    assert_eq!(node.backings.memory_flushes.lock().len(), 1);
    assert_eq!(node.backings.memory_flushes.lock()[0].0, id);
    let kept = hold_of_checkpoint(&node, first)
        .dir()
        .join(crate::subsystems::MEMORY_READS);
    let record: agentrun_node_channel::records::backing::MemoryReadRecord =
        serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    assert_eq!(record.runs, vec![[40, 3], [2, 2]]);
    assert_eq!(
        crate::subsystems::kept_memory_reads(&kept),
        vec![[40, 3], [2, 2]]
    );

    // A flush that fails costs the hint only: the capture seals without it.
    node.backings
        .fail_memory_flush
        .store(true, Ordering::SeqCst);
    let second = snapshot();
    assert_eq!(node.backings.memory_flushes.lock().len(), 2);
    assert!(
        !hold_of_checkpoint(&node, second)
            .dir()
            .join(crate::subsystems::MEMORY_READS)
            .exists()
    );
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Running);
}

/// The chain under the resumed run is the one its first run stood on, with an order that another
/// guest recorded; what this guest read first is in its checkpoint's hold.
#[test]
fn a_local_resume_over_a_memory_device_plays_back_what_its_own_run_read_first() {
    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    let (engine, id) = (node.engine(), sandbox());
    engine
        .create_from_published(remote_request(&node, id, &remote), remote, vec![disk])
        .unwrap();
    let read = vec![[40, 3], [2, 2]];
    *node.backings.memory_record.lock() =
        Some(agentrun_node_channel::records::backing::MemoryReadRecord {
            version: agentrun_node_channel::records::RecordVersion::CURRENT,
            reads: 5,
            full: false,
            runs: read.clone(),
        });
    let pause = || {
        engine
            .pause(
                id,
                crate::PauseRequest {
                    mutation: crate::testing::mutation(),
                    filesystem_only: false,
                    drop_page_cache: false,
                    hook_timeout_ms: None,
                    archived: false,
                },
            )
            .unwrap()
            .checkpoint()
            .unwrap()
    };
    let first = pause();
    engine.resume(id, crate::testing::mutation()).unwrap();
    // A record that does not read costs the order, not the resume.
    let second = pause();
    assert_ne!(first, second);
    let kept = hold_of_checkpoint(&node, second).dir().to_path_buf();
    std::fs::write(kept.join(crate::subsystems::MEMORY_READS), b"{").unwrap();
    engine.resume(id, crate::testing::mutation()).unwrap();

    let opened = node.backings.memory.lock();
    let first_reads: Vec<_> = opened.iter().map(|spec| spec.first_reads.clone()).collect();
    assert_eq!(first_reads, [Vec::new(), read, Vec::new()]);
    assert!(
        opened
            .iter()
            .all(|spec| spec.manifest == opened[0].manifest)
    );
}

#[test]
fn a_held_served_closure_is_refused_at_once_while_its_backings_are_withdrawn() {
    use agentrun_error::ErrorExt as _;

    let node = FakeNode::served();
    let (remote, disk, _) = published_served(&node);
    let first = sandbox();
    node.engine()
        .create_from_published(
            remote_request(&node, first, &remote),
            remote.clone(),
            vec![disk.clone()],
        )
        .unwrap();
    let opened = node.backings.memory.lock().len();

    *node.backings.withdrawn.lock() = Some("no beat for 5000 ms, past 10 missed beats".to_owned());
    let refused = sandbox();
    let started = std::time::Instant::now();
    let error = node
        .engine()
        .create_from_published(
            remote_request(&node, refused, &remote),
            remote.clone(),
            vec![disk.clone()],
        )
        .unwrap_err();
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    assert!(error.to_string().contains("withdrawn"), "{error}");
    assert!(error.is_retryable());
    assert_eq!(
        node.backings.memory.lock().len(),
        opened,
        "no backing opened"
    );

    *node.backings.withdrawn.lock() = None;
    let again = sandbox();
    let created = node
        .engine()
        .create_from_published(remote_request(&node, again, &remote), remote, vec![disk])
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
}

#[test]
fn a_held_served_closure_that_opens_no_backing_restores_while_backings_are_withdrawn() {
    let node = FakeNode::served();
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    let chain = crate::testing::memory_chain(&node, true, &[7]);
    let engine = node.engine();
    engine
        .core
        .flat_builds
        .note(chain, crate::testing::tenant());
    assert_eq!(engine.build_flat(&|| false).built, 1);
    let (mut remote, disk, _) = published_served(&node);
    let manifest = engine.core.chain_document(chain).unwrap().manifest.clone();
    if let Some(served) = remote.served.as_mut() {
        served.memory = Some(ServedChain {
            document: agentrun_identity::ObjectDigest::from_bytes(*chain.as_bytes()),
            manifest,
        });
    }
    let roots = |served, assembled| crate::StartOptions {
        roots: crate::RootSet { served, assembled },
        ..crate::StartOptions::default()
    };
    let start = |options: crate::StartOptions| {
        let id = sandbox();
        engine.create_from_published_with(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk.clone()],
            options,
        )
    };
    // The first start lays the disk out and maps the image of the chain: the closure is held
    // with nothing of it left for a device to serve.
    let first = start(roots(false, true)).unwrap();
    assert_eq!(first.sandbox.state(), NodeState::Running);
    assert!(node.backings.memory.lock().is_empty());
    assert!(node.backings.roots.lock().is_empty());

    *node.backings.withdrawn.lock() = Some("its watch ended and no dial reaches it".to_owned());
    // Its record still names the memory chain, but the plan maps the image: no backing would
    // open, and the restore runs with the remote process down.
    let second = start(roots(false, true)).unwrap();
    assert_eq!(second.sandbox.state(), NodeState::Running);
    assert!(node.backings.memory.lock().is_empty());
    assert!(node.backings.roots.lock().is_empty());
    let view = engine.core.flat.view();
    assert_eq!((view[0].chain, view[0].leases), (Some(chain), 2));
    // A start that allows only a served disk keeps its dependency on the remote process.
    let error = start(roots(true, false)).unwrap_err();
    let EngineError::Refused { refusal, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!(refusal.code(), agentrun_launch::RefusalCode::NodeFault);
    assert!(error.to_string().contains("withdrawn"), "{error}");
}

/// A chain names no base image: a node that holds its template decoded finds it by the layers the
/// chain begins with, reads none of them, and shares the image.
#[test]
fn a_disk_over_a_template_that_the_node_holds_stands_on_the_template_s_image() {
    use std::os::unix::fs::MetadataExt as _;
    let node = FakeNode::local();
    let (remote, mut disk, shown, drive) = published_chain(&node, true);
    let image = node.hold_template_of(&mut disk);
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    // The template's layer is nowhere: a read of it would fail the restore.
    let lowest = document.document().lowers[0].name.to_string();
    node.remote.objects.lock().remove(&lowest).unwrap();
    let id = sandbox();
    node.engine()
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert!(read_disk(&node, id, drive, shown.len()) == shown);
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id).unwrap();
    let laid = std::fs::metadata(PathBuf::from(&record.directory).join(image_name(drive))).unwrap();
    let image = std::fs::metadata(&image).unwrap();
    assert_eq!((laid.dev(), laid.ino()), (image.dev(), image.ino()));
    // The delta holds what the layers above the template hold: two blocks of 4 KiB.
    let hold = hold_of(&node, remote.artifact_id);
    let head = sealed_name(&format!("remote-{}", remote.artifact_id), drive, None);
    let chain = hold.chain(&head).unwrap();
    let delta = std::fs::metadata(hold.dir().join(&chain.sealed()[0].name)).unwrap();
    assert!(delta.blocks() * 512 < 1 << 20, "{} blocks", delta.blocks());

    // What the guest seals from here still says which template it stands on.
    let captured = node
        .engine()
        .snapshot(
            id,
            crate::SnapshotRequest {
                mutation: crate::testing::mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    let record =
        crate::entry::create::load_checkpoint(&node.engine().core, &captured.artifact_id).unwrap();
    let held: crate::subsystems::HeldChains =
        serde_json::from_value(record.disk_chain.unwrap()).unwrap();
    let mut template = document.document().clone();
    template.lowers.truncate(1);
    assert_eq!(
        held.drives[0].base.as_deref(),
        Some(template.assembly_digest().to_string().as_str())
    );
}

/// What `node` publishes of the root disk of the checkpoint `artifact`, encoded by the plan that
/// it made: the chain's document. Each of its new objects goes into `origin`, by name.
fn publish_disk(
    node: &FakeNode,
    artifact: ArtifactId,
    origin: &mut std::collections::BTreeMap<String, PathBuf>,
) -> agentrun_artifact_format::Frozen<agentrun_artifact_format::DiskChainDocument> {
    use agentrun_publication::disk::{DiskEncoder, LocalBase, read_document};
    use agentrun_publication::{DiskBase, LocalDisk};
    let engine = node.engine();
    let operation = agentrun_identity::OperationId::new_create();
    let order = crate::entry::publish::tests::order(artifact, operation);
    engine.ensure_publication(order).unwrap();
    engine.turn_publication(artifact).unwrap();
    let steps = node.publisher.state.lock().steps.clone();
    let mut plan = steps.iter().rev().find_map(disk_plan).unwrap();
    let plan: LocalDisk = serde_json::from_value(plan["local"].take()).unwrap();
    let store = crate::entry::maintenance::publication_store(&node.settings).unwrap();
    let stop = agentrun_publication::Stop::new();
    let encoder = DiskEncoder {
        store: &store,
        compression: plan.compression,
        tenant: tenant(),
        producer: "agentrun-test 1",
        stop: &stop,
        reserve: 0,
    };
    let encoded = |base: LocalBase<'_>| {
        encoder
            .local_named(base, &plan.deltas, plan.content_names)
            .unwrap()
    };
    let disk = match &plan.base {
        DiskBase::Chain(document) => encoded(LocalBase::Held(&read_document(document).unwrap())),
        DiskBase::Registered(base) => {
            encoded(LocalBase::Chain(&read_document(&base.document).unwrap()))
        }
        DiskBase::Image(image) => match &plan.derived_from {
            Some(known) => encoded(LocalBase::Realized(image, &read_document(known).unwrap())),
            None => encoded(LocalBase::Image(image)),
        },
    };
    for layer in &disk.layers {
        origin.insert(layer.name.to_string(), store.object_path(&layer.name));
    }
    disk.document
}

#[test]
fn a_disk_that_goes_from_node_to_node_reads_as_its_guests_wrote_it() {
    // Each node, for the files that the next one reads of it.
    let mut nodes = vec![FakeNode::local()];
    let (remote, disk, mut model, drive) = published_chain(&nodes[0], false);
    let mut id = sandbox();
    nodes[0]
        .engine()
        .create_from_published(remote_request(&nodes[0], id, &remote), remote, vec![disk])
        .unwrap();
    let mut origin = nodes[0].remote.objects.lock().clone();
    let blocks = model.len() as u64 / 4096;
    let mut random = 0x9E37_79B9_7F4A_7C15_u64;
    for hop in 0..4u8 {
        let node = nodes.last().unwrap();
        // The guest writes, over some of what the hop before left and beside it.
        let mut wrote = Vec::new();
        for write in 0..6u8 {
            random = random.wrapping_mul(0xD134_2543_DE82_EF95).wrapping_add(1);
            wrote.push(((random >> 33) % blocks, [1 + hop * 8 + write; 4096]));
        }
        // Its filesystem's superblock says of which kind the disk is.
        let mut first = [0u8; 4096];
        first[1024 + 0x18..1024 + 0x1C].copy_from_slice(&2u32.to_le_bytes());
        first[1024 + 0x38..1024 + 0x3A].copy_from_slice(&0xEF53u16.to_le_bytes());
        wrote.push((0, first));
        for (block, bytes) in &wrote {
            crate::entry::maintenance::tests::write_block(node, id, drive, *block, bytes);
            let at = usize::try_from(block * 4096).unwrap();
            model[at..at + 4096].copy_from_slice(bytes);
        }

        let artifact = crate::entry::publish::tests::snapshot_of(node, id);
        let document = publish_disk(node, artifact, &mut origin);
        let mut remote = node.publish_remote_of(id);
        let image = image_name(drive);
        remote.files.retain(|file| file.name != image);
        origin.extend(node.remote.objects.lock().clone());
        let disk = RemoteDisk {
            drive,
            document: document.bytes().to_vec(),
            base: None,
        };

        let next = FakeNode::local();
        next.remote.objects.lock().clone_from(&origin);
        id = sandbox();
        next.engine()
            .create_from_published(remote_request(&next, id, &remote), remote, vec![disk])
            .unwrap();
        assert!(
            read_disk(&next, id, drive, model.len()) == model,
            "hop {hop} reads as it was written"
        );
        nodes.push(next);
    }
}

/// The data directory that the closure of `remote` and the run of `id` are in.
fn placed(node: &FakeNode, remote: &RemoteCheckpoint, id: agentrun_identity::SandboxId) -> PathBuf {
    let core = &node.engine().core;
    let record = crate::entry::create::load_checkpoint(core, &remote.artifact_id).unwrap();
    let closure = PathBuf::from(&record.directory);
    let dir = closure.parent().and_then(std::path::Path::parent).unwrap();
    let generation = (node.engine().get(id).unwrap().entry().record).execution_generation;
    let run = node.local.as_ref().unwrap().run_data_dir(id, generation);
    assert_eq!(run.as_deref(), Some(dir));
    dir.to_path_buf()
}

#[test]
fn a_fetched_closure_comes_to_the_home_of_its_template() {
    let node = FakeNode::local_with(crate::testing::two_data_dirs);
    let second = node.home_in_the_second();
    let (remote, disk, shown, drive) = published_chain(&node, true);
    let base = disk.base.unwrap();
    let start = |remote: &RemoteCheckpoint, disk: &RemoteDisk| {
        let id = sandbox();
        let request = remote_request(&node, id, remote);
        node.engine()
            .create_from_published(request, remote.clone(), vec![disk.clone()])
            .unwrap();
        assert!(read_disk(&node, id, drive, shown.len()) == shown);
        id
    };
    // The node holds nothing of the template: both come to the home it is given.
    let id = start(&remote, &disk);
    assert_eq!(placed(&node, &remote, id), second);
    let image = chain_documents::decoded_image(&second, base.image.as_bytes());
    assert!(image.is_file());
    assert!(decoded_images(&node).is_empty(), "none in the first");

    // The first has room, and is the lighter one now: another checkpoint still goes to the
    // template, and its disk links the image there.
    let weight = second.join("snapshots").join("heavy");
    std::fs::create_dir_all(&weight).unwrap();
    std::fs::write(weight.join("memory"), vec![1u8; 16 << 20]).unwrap();
    let other = RemoteCheckpoint {
        artifact_id: ArtifactId::new_v7(false, remote.artifact_id.tenant()),
        ..remote.clone()
    };
    let id = start(&other, &disk);
    assert_eq!(placed(&node, &other, id), second);
    assert!(decoded_images(&node).is_empty());
}

/// A node whose remote process presents no device and pages guests' memory: the chain is served all
/// the same, the disk is laid out, and the VMM is given the pager.
#[test]
fn a_node_without_devices_pages_the_memory_and_lays_the_disk_out() {
    let node = FakeNode::served_layered();
    node.backings.pages.store(true, Ordering::SeqCst);
    node.backings.no_devices.store(true, Ordering::SeqCst);
    let (mut remote, disk, drive) = published_served(&node);
    // Memory of zeros alone would be an empty image here, and no page of it asked for.
    let mut memory = vec![0; 256 * 4096];
    memory[3 * 4096..][..4096].fill(7);
    let chain = stored_chain_of(&node, remote.artifact_id, &memory);
    if let Some(served) = remote.served.as_mut() {
        served.memory = Some(ServedChain {
            document: agentrun_identity::ObjectDigest::of_bytes(chain.as_bytes()),
            manifest: chain,
        });
    }
    let id = sandbox();
    let created = (node.engine())
        .create_from_published(
            remote_request(&node, id, &remote),
            remote.clone(),
            vec![disk],
        )
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
    assert!(node.backings.roots.lock().is_empty());
    let calls = node.host.calls();
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &remote.artifact_id);
    let closure = PathBuf::from(&record.unwrap().directory);
    let served = crate::subsystems::ServedClosure::read(&closure).unwrap();
    let opened = node.backings.memory.lock();
    assert_eq!(opened.len(), 1, "{calls:?}");
    assert!(opened[0].device.is_none());
    assert!(calls.contains(&"restore over a pager"), "{calls:?}");
    let served = served.unwrap();
    assert!(served.disks.is_empty() && served.images.is_empty());
    assert!(served.memory.is_some());
    assert!(closure.join(image_name(drive)).is_file());
}
