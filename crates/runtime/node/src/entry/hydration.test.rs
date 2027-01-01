#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::{ArtifactId, AssignedName, CopyId, SandboxId, Uuid};

use super::*;
use crate::entry::holding::{RootShape, StartupHolding};
use crate::hydrated::Standing;
use crate::subsystems::{ServedChain, StartAssembly, TemplateHooks};
use crate::testing::{FakeNode, memory_chain, tenant};

/// A pushed chain: built on a node of its own, whose publication store's objects are what the
/// origin holds.
struct Pushed {
    chain: ChainIdentity,
    served: ServedClosure,
    /// Each object the origin holds, by name, the document left out.
    objects: BTreeMap<String, Vec<u8>>,
}

fn pushed() -> Pushed {
    pushed_with(&[7, 9])
}

/// [`pushed`], each generation's pages filled with the byte `fills` names.
fn pushed_with(fills: &[u8]) -> Pushed {
    let builder = FakeNode::new();
    let chain = memory_chain(&builder, true, fills);
    let dir = builder.settings.data_dir.join("published").join("objects");
    let document_name =
        ObjectName::Content(ObjectDigest::from_bytes(*chain.as_bytes())).to_string();
    let manifest = fs::read_to_string(dir.join(&document_name)).unwrap();
    let mut objects = BTreeMap::new();
    for entry in fs::read_dir(&dir).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != document_name {
            objects.insert(name, fs::read(entry.path()).unwrap());
        }
    }
    let grants = objects
        .keys()
        .map(|blob| Grant {
            blob: blob.clone(),
            copy: CopyId::new_v7(),
        })
        .collect();
    Pushed {
        chain,
        served: ServedClosure {
            source: format!("sha256:{}", "ab".repeat(32)),
            artifact: None,
            grants,
            memory: Some(ServedChain {
                manifest,
                document: ObjectDigest::from_bytes(*chain.as_bytes()),
            }),
            disks: Vec::new(),
            images: Vec::new(),
            image_reads: None,
        },
        objects,
    }
}

/// `pushed`, the data of its newest generation under a name its writer gave it; that name.
fn assigned(mut pushed: Pushed) -> (Pushed, ObjectName) {
    let served = pushed.served.memory.as_mut().unwrap();
    let frozen = MemoryChainDocument::decode(served.manifest.as_bytes()).unwrap();
    let mut document = frozen.into_parts().0;
    let newest = document.generations.last_mut().unwrap();
    let GenerationData::Raw { object } = &mut newest.data else {
        panic!("raw data, not {:?}", newest.data)
    };
    let given = ObjectName::Assigned(AssignedName::new(tenant(), Uuid::now_v7()).unwrap());
    let content = std::mem::replace(&mut object.name, given).to_string();
    let frozen = document.freeze().unwrap();
    served.manifest = String::from_utf8(frozen.bytes().to_vec()).unwrap();
    pushed.chain = frozen.identity();
    served.document = ObjectDigest::from_bytes(*pushed.chain.as_bytes());
    let bytes = pushed.objects.remove(&content).unwrap();
    pushed.objects.insert(given.to_string(), bytes);
    let grants = pushed.served.grants.iter_mut();
    for grant in grants.filter(|grant| grant.blob == content) {
        grant.blob = given.to_string();
    }
    (pushed, given)
}

/// A node with a hydration store whose remote process fills from `origin` and decodes.
fn hydrating(origin: &BTreeMap<String, Vec<u8>>) -> (FakeNode, PathBuf) {
    hydrating_with(origin, |_| {})
}

/// [`hydrating`], its settings tuned by `tune`.
fn hydrating_with(
    origin: &BTreeMap<String, Vec<u8>>,
    tune: impl FnOnce(&mut crate::EngineSettings),
) -> (FakeNode, PathBuf) {
    let node = FakeNode::with(TemplateHooks::default(), |settings| {
        settings.hydration_dirs = vec![settings.data_dir.join("hydrated")];
        tune(settings);
    });
    let store = node.settings.hydration_dirs[0].clone();
    node.remote.serves_fills.store(true, Ordering::SeqCst);
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    *node.remote.fill_into.lock() = Some(store.clone());
    *node.remote.fill_objects.lock() = origin.clone();
    (node, store)
}

/// A node that restores published closures over the remote process's devices, with a
/// hydration store its remote process fills from `origin`; `automatic` as the node file says.
fn serving(origin: &BTreeMap<String, Vec<u8>>, automatic: bool) -> FakeNode {
    serving_with(origin, automatic, 0)
}

/// [`serving`], with a store budget of `max_bytes`.
fn serving_with(origin: &BTreeMap<String, Vec<u8>>, automatic: bool, max_bytes: u64) -> FakeNode {
    let node = FakeNode::served_with(|settings| {
        settings.hydration_dirs = vec![settings.data_dir.join("hydrated")];
        settings.hydration_automatic = automatic;
        settings.hydration_max_bytes = max_bytes;
        settings.hydration_disk_delay = Duration::from_millis(DISK_DELAY_MS);
    });
    let store = node.settings.hydration_dirs[0].clone();
    node.remote.serves_fills.store(true, Ordering::SeqCst);
    node.remote.serves_flattens.store(true, Ordering::SeqCst);
    *node.remote.fill_into.lock() = Some(store);
    *node.remote.fill_objects.lock() = origin.clone();
    node
}

/// How long a running guest's disk waits in these tests.
const DISK_DELAY_MS: u64 = 60;

/// Restores on `node` a checkpoint whose memory the remote process serves from `served`: the
/// run maps the chain's memory device.
fn run_over(node: &FakeNode, served: &ServedClosure) -> SandboxId {
    let mut remote = node.publish_remote();
    remote
        .files
        .retain(|file| file.name != crate::testing::MEMORY_FILE);
    remote.holes = vec![(crate::testing::MEMORY_FILE.to_owned(), 1 << 20)];
    remote.served = Some(served.clone());
    let id = crate::testing::sandbox();
    node.engine()
        .create_from_published(node.remote_request(id, &remote), remote, Vec::new())
        .unwrap();
    assert!(node.host.calls().contains(&"restore over a memory device"));
    id
}

/// Waits until no fill runs.
fn settled(engine: &Engine<crate::testing::FakeDriver>) {
    let until = Instant::now() + Duration::from_secs(10);
    while !engine.core.hydration.state.lock().running.is_empty() {
        assert!(Instant::now() < until, "the fills did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// What the engine holds of its first held checkpoint.
fn holding_of(engine: &Engine<crate::testing::FakeDriver>) -> StartupHolding {
    engine.startup_holdings()[0].1
}

/// A holding of the flat forms named, warmed or not.
fn holding(warmed: bool, flat_disk: bool, flat_memory: bool) -> StartupHolding {
    StartupHolding {
        warmed,
        flat_disk,
        flat_memory,
    }
}

fn artifact() -> ArtifactId {
    ArtifactId::new_v7(true, tenant())
}

/// A template pushed here whose chain is the older generations of a closure's chain: the
/// restore maps the template's device under a part device of the newer generations, which the
/// part device presents too, as the base it asks for none of.
#[test]
fn a_closure_over_a_template_pushed_here_asks_a_part_device_of_its_newer_generations() {
    let pushed = pushed_with(&[7]);
    let node = FakeNode::served_layered_with(|settings| {
        settings.hydration_dirs = vec![settings.data_dir.join("hydrated")];
    });
    node.remote.serves_fills.store(true, Ordering::SeqCst);
    *node.remote.fill_into.lock() = Some(node.settings.hydration_dirs[0].clone());
    *node.remote.fill_objects.lock() = pushed.objects.clone();
    let engine = node.engine();
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    let chain = memory_chain(&node, true, &[7, 9]);
    let other = memory_chain(&node, true, &[8, 9]);
    assert_eq!(
        engine.core.template_part(chain),
        Some(crate::flat::RemotePart {
            chain,
            first: 1,
            last: 1
        })
    );
    assert_eq!(
        engine.core.template_part_device(chain),
        engine.core.template_part(chain)
    );
    // Generations that own nothing but zeros give a device no page: the whole chain's serves.
    let mut document = engine.core.chain_document(chain).unwrap().document.clone();
    document.generations[1].zero_pages = document.generations[1].owned_pages;
    assert!(!crate::engine::holds_data(&document, (1, 1)));
    assert!(crate::engine::holds_data(&document, (0, 1)));
    // A chain the template's is not the older generations of, or the template's own, has none.
    assert_eq!(engine.core.template_part(other), None);
    assert_eq!(engine.core.template_part(pushed.chain), None);

    let mut served = pushed.served.clone();
    served.memory = Some(ServedChain {
        manifest: engine.core.chain_document(chain).unwrap().manifest.clone(),
        document: ObjectDigest::from_bytes(*chain.as_bytes()),
    });
    let mut remote = node.publish_remote();
    remote
        .files
        .retain(|file| file.name != crate::testing::MEMORY_FILE);
    remote.holes = vec![(crate::testing::MEMORY_FILE.to_owned(), 1 << 20)];
    remote.served = Some(served);
    let id = crate::testing::sandbox();
    let created =
        engine.create_from_published(node.remote_request(id, &remote), remote, Vec::new());
    let memory = node.backings.memory.lock().clone();
    assert_eq!(memory.len(), 1);
    let device = memory[0].device.clone().unwrap();
    let part = device.part.unwrap();
    assert_eq!(
        (part.chain, part.first, part.last, device.base),
        (
            ObjectDigest::from_bytes(*chain.as_bytes()).to_string(),
            1,
            1,
            None
        )
    );
    // The fake's device is no block device: binding the base it presents refuses, and the
    // device is closed.
    assert!(created.is_err());
    assert!(!node.backings.closed.lock().is_empty());
}

#[test]
fn a_full_startup_s_chain_is_filled_whole_then_decoded_and_makes_no_job_after() {
    let pushed = pushed();
    let (node, store) = hydrating(&pushed.objects);
    let engine = node.engine();
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    assert_eq!(held.memory_chain(), Some(pushed.chain));
    // The document is where the flat memory build reads it.
    assert!(engine.core.chain_document(pushed.chain).is_some());
    engine.hold_startups(vec![held]);
    // No pass found its chain whole yet, and its memory is not decoded.
    assert_eq!(holding_of(engine), holding(false, true, false));

    // The chain's head job first; its whole job waits for it, as they share the bitmaps.
    *node.remote.fill_paused.lock() = true;
    let report = engine.hydrate();
    assert_eq!((report.derived, report.started, report.waiting), (2, 1, 1));
    node.remote.release_fills();
    settled(engine);
    let report = engine.hydrate();
    assert_eq!((report.complete, report.started), (1, 1));
    settled(engine);
    let fills = node.remote.fills.lock().clone();
    let keys: Vec<&str> = fills.iter().map(|job| job.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            format!("memory-head-{}", pushed.chain).as_str(),
            format!("memory-{}", pushed.chain).as_str(),
        ]
    );
    assert!(fills.iter().all(|job| job.kind == JobKind::Memory
        && job.tenant_id == crate::entry::startup::node_tenant().unwrap()));
    // The head job names each generation's bitmaps, the newest first; the whole job then its
    // data, the newest first, and never the VMM state.
    let held = engine.core.chain_document(pushed.chain).unwrap();
    let document = &held.document;
    let name = |object: &agentrun_artifact_format::ChainObject| object.name.to_string();
    let data = |index: usize| match &document.generations[index].data {
        GenerationData::Raw { object } => name(object),
        other => panic!("raw data, not {other:?}"),
    };
    let head: Vec<String> = fills[0]
        .objects
        .iter()
        .map(|object| object.name.to_string())
        .collect();
    let newest = &document.generations[1];
    let oldest = &document.generations[0];
    assert_eq!(head[..2], [name(&newest.owned), name(&newest.zero)]);
    assert!(head.contains(&name(&oldest.owned)));
    let whole: Vec<String> = fills[1]
        .objects
        .iter()
        .map(|object| object.name.to_string())
        .collect();
    assert_eq!(whole[whole.len() - 2..], [data(1), data(0)]);
    assert!(!whole.contains(&name(&document.state)));
    // Each object is read under the copy the root grants it.
    for object in &fills[1].objects {
        let grant = pushed
            .served
            .grants
            .iter()
            .find(|grant| grant.blob == object.name.to_string())
            .unwrap();
        assert_eq!(object.copy, grant.copy);
        assert_eq!(object.source, pushed.served.source);
    }
    assert!(store.join(data(0)).is_file());

    // Held whole: the next pass starts nothing, and the checkpoint is warmed.
    let report = engine.hydrate();
    assert_eq!(
        (report.complete, report.started, report.missing_bytes),
        (2, 0, 0)
    );
    assert_eq!(holding_of(engine), holding(true, true, false));
    // The flat memory build decodes it from the hydration store, with no VMM state.
    engine.distribute_flat(&[(pushed.chain, true)]);
    assert_eq!(engine.build_flat(&|| false).built, 1);
    assert!(engine.core.plan_flat(Some(pushed.chain)).is_some());
    // Decoded here, the chain's objects are redundant: no job...
    assert_eq!(engine.hydrate().derived, 0);
    assert_eq!(holding_of(engine), holding(true, true, true));
    let standings = Arc::clone(&engine.core.hydration.state.lock().standings);
    assert_eq!(
        standings.of(&ObjectName::parse(&data(0)).unwrap()),
        crate::hydrated::Standing::Redundant
    );
    // ...and a pressed filesystem gives them up first: a full one, all of them.
    node.disk.set(1 << 30, 0);
    let report = engine.guard_disk();
    assert!(report.hydrated_evicted >= 1, "{report:?}");
    assert!(!store.join(data(0)).exists());
}

/// The disk guard gives up the sparse chunk cache's entries under pressure, least recently used
/// first, and leaves an entry a reader holds; below the watermark it takes none.
#[test]
fn the_disk_guard_evicts_the_sparse_chunks_no_reader_holds() {
    let (node, _) = hydrating_with(&BTreeMap::new(), |settings| {
        settings.sparse_cache_dir = Some(settings.data_dir.join("sparse-chunks"));
    });
    let engine = node.engine();
    let root = engine.core.settings.sparse_cache_dir.clone().unwrap();
    let entry = |name: &str| {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("data"), vec![7u8; 64 << 10]).unwrap();
        fs::write(dir.join("records"), [0u8; 8]).unwrap();
        fs::write(dir.join("lock"), b"").unwrap();
        dir
    };
    let (old, held, new) = (
        entry("sha256:old"),
        entry("sha256:held"),
        entry("sha256:new"),
    );
    let reader = fs::File::open(held.join("lock")).unwrap();
    reader.try_lock_shared().unwrap();
    assert_eq!(engine.guard_disk().sparse_evicted, 0);
    node.disk.set(1 << 30, 0);
    let report = engine.guard_disk();
    assert_eq!(report.sparse_evicted, 2, "{report:?}");
    assert!(report.sparse_evicted_bytes > 0, "{report:?}");
    assert!(!old.exists() && !new.exists());
    assert!(held.exists(), "a reader holds it");
}

#[test]
fn a_startup_below_full_fills_only_its_head_and_one_built_here_nothing() {
    let pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    let engine = node.engine();
    let head = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Disk,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![
        head,
        HeldStartup::built_here(artifact(), DistributionLevel::Full),
    ]);
    assert_eq!(engine.hydrate().derived, 1);
    settled(engine);
    // At `disk` nothing warms a start; one built here holds all it needs.
    let holdings = engine.startup_holdings();
    assert_eq!(holdings[0].1, holding(false, true, false));
    assert_eq!(holdings[1].1, holding(true, true, true));
    let fills = node.remote.fills.lock().clone();
    assert_eq!(fills.len(), 1);
    assert_eq!(fills[0].key, format!("memory-head-{}", pushed.chain));
    // The two generations share their bitmaps: two objects, and no data.
    assert_eq!(fills[0].objects.len(), 2);
}

#[test]
fn a_job_whose_fill_did_not_finish_waits_before_it_runs_again() {
    let (filled, failed_before) = (
        METRICS.hydration_filled_bytes_total.value(),
        METRICS.hydration_failed_total.value(),
    );
    let pushed = pushed();
    let mut origin = pushed.objects.clone();
    let document = {
        let frozen =
            MemoryChainDocument::decode(pushed.served.memory.as_ref().unwrap().manifest.as_bytes())
                .unwrap();
        frozen.document().clone()
    };
    let GenerationData::Raw { object } = &document.generations[0].data else {
        panic!("raw data");
    };
    origin.remove(&object.name.to_string());
    let (node, _) = hydrating(&origin);
    let engine = node.engine();
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    *node.remote.fill_paused.lock() = true;
    assert_eq!(engine.hydrate().started, 1);
    node.remote.release_fills();
    settled(engine);
    // The end of a fill wakes the loop that decodes, one that failed does not.
    let woken = || engine.core.flats.wait(Duration::ZERO).unwrap().by_event;
    assert!(woken());
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    assert!(!woken());
    // The head job finished; the whole job lacks an object and waits for its retry.
    let report = engine.hydrate();
    assert_eq!((report.complete, report.waiting, report.started), (1, 1, 0));
    assert_eq!(report.waiting_memory, 1);
    assert_eq!(node.remote.fills.lock().len(), 2);
    assert_eq!(engine.core.hydration.state.lock().reported.0, [1, 0]);
    // Its retry due, it runs again.
    engine
        .core
        .hydration
        .state
        .lock()
        .retry
        .values_mut()
        .for_each(|due| *due = Instant::now());
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    // The head's bytes are counted filled, and each unfinished fill failed; other tests fill
    // beside this one, so the totals only grew.
    assert!(METRICS.hydration_filled_bytes_total.value() > filled);
    assert!(METRICS.hydration_failed_total.value() > failed_before);
}

#[test]
fn a_fill_whose_job_is_no_longer_derived_is_cancelled() {
    let node = FakeNode::new();
    node.remote.serves_fills.store(true, Ordering::SeqCst);
    let chain = memory_chain(&node, false, &[1]);
    let engine = node.engine();
    engine
        .core
        .hydration
        .state
        .lock()
        .running
        .push(RunningFill {
            key: "memory-gone".to_owned(),
            chain: Some(ObjectDigest::from_bytes(*chain.as_bytes())),
            kind: JobKind::Memory,
        });
    let report = engine.hydrate();
    assert_eq!((report.derived, report.cancelled), (0, 1));
    assert_eq!(
        *node.remote.fill_cancels.lock(),
        vec!["memory-gone".to_owned()]
    );
}

#[test]
fn a_node_whose_remote_process_fills_nothing_hydrates_nothing() {
    let pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    node.remote.serves_fills.store(false, Ordering::SeqCst);
    let engine = node.engine();
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    assert_eq!(engine.hydrate(), HydrationReport::default());
    assert!(node.remote.fills.lock().is_empty());
}

#[test]
fn a_memory_object_the_root_grants_no_copy_of_refuses_the_lay_out() {
    let mut pushed = pushed();
    pushed.served.grants.pop();
    let node = FakeNode::new();
    let engine = node.engine();
    let refused = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap_err();
    assert!(refused.to_string().contains("grants no copy"), "{refused}");
    // Nothing was written.
    assert!(engine.core.chain_document(pushed.chain).is_none());
}

#[test]
fn a_checkpoint_with_no_memory_chain_holds_nothing_to_fill() {
    let node = FakeNode::new();
    let engine = node.engine();
    let held = engine
        .lay_out_startup(artifact(), DistributionLevel::Full, None, &[])
        .unwrap();
    assert_eq!(held.memory_chain(), None);
}

#[test]
fn a_running_guest_s_chain_is_filled_whole_for_its_tenant_and_its_end_ends_the_job() {
    let pushed = pushed();
    let node = serving(&pushed.objects, true);
    let engine = node.engine();
    let id = run_over(&node, &pushed.served);
    // The restore woke the pass: the chain's whole job, for the run's tenant.
    assert!(engine.wait_hydration(Duration::ZERO));
    let report = engine.hydrate();
    assert_eq!((report.derived, report.started), (1, 1));
    settled(engine);
    let fills = node.remote.fills.lock().clone();
    assert_eq!(fills.len(), 1);
    assert_eq!(fills[0].key, format!("memory-{}", pushed.chain));
    assert_eq!(fills[0].tenant_id, id.tenant());
    // Every object of the chain but its VMM state, the bitmaps first.
    assert_eq!(fills[0].objects.len(), pushed.objects.len() - 1);
    assert_eq!(engine.hydrate().complete, 1);

    // A second guest on the chain shares the job.
    let second = run_over(&node, &pushed.served);
    assert_eq!(engine.hydrate().derived, 1);

    // The runs end: no job.
    for sandbox in [id, second] {
        engine.kill(sandbox, crate::testing::mutation()).unwrap();
    }
    engine.run_chores();
    assert_eq!(engine.hydrate().derived, 0);
}

#[test]
fn a_running_guest_s_chain_is_left_to_its_origins_when_hydration_is_not_automatic() {
    let pushed = pushed();
    let node = serving(&pushed.objects, false);
    let engine = node.engine();
    run_over(&node, &pushed.served);
    assert_eq!(engine.hydrate(), HydrationReport::default());
    assert!(node.remote.fills.lock().is_empty());
}

#[test]
fn a_running_chain_and_a_full_push_of_it_share_the_whole_job() {
    let pushed = pushed();
    let node = serving(&pushed.objects, true);
    let engine = node.engine();
    let id = run_over(&node, &pushed.served);
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    // The whole job once, the running guest's; the push adds only its head job, which waits
    // while the whole job fills the chain's bitmaps.
    *node.remote.fill_paused.lock() = true;
    let report = engine.hydrate();
    assert_eq!((report.derived, report.started, report.waiting), (2, 1, 1));
    node.remote.release_fills();
    settled(engine);
    let fills = node.remote.fills.lock().clone();
    assert_eq!(fills[0].key, format!("memory-{}", pushed.chain));
    assert_eq!(fills[0].tenant_id, id.tenant());
    // The whole job brought the head objects too: nothing is left to fill.
    let report = engine.hydrate();
    assert_eq!((report.complete, report.started), (2, 0));
}

#[test]
fn a_running_guest_s_served_disk_chain_is_filled_in_chain_order_for_its_tenant() {
    let node = serving(&BTreeMap::new(), true);
    let engine = node.engine();
    let (mut remote, disk, _, _) = node.publish_remote_chain(false);
    // The origin holds the chain's layers, and the root grants each a copy.
    let document = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    let layers: Vec<String> = document
        .document()
        .lowers
        .iter()
        .map(|layer| layer.name.to_string())
        .collect();
    let origin: BTreeMap<String, Vec<u8>> = layers
        .iter()
        .map(|layer| {
            let path = node.remote.objects.lock()[layer].clone();
            (layer.clone(), fs::read(path).unwrap())
        })
        .collect();
    *node.remote.fill_objects.lock() = origin;
    remote.served = Some(ServedClosure {
        source: format!("sha256:{}", "cd".repeat(32)),
        artifact: None,
        grants: layers
            .iter()
            .map(|blob| Grant {
                blob: blob.clone(),
                copy: CopyId::new_v7(),
            })
            .collect(),
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    });
    let id = crate::testing::sandbox();
    engine
        .create_from_published(node.remote_request(id, &remote), remote, vec![disk.clone()])
        .unwrap();
    assert_eq!(node.backings.roots.lock().len(), 1);

    // The disk waits: a burst's link goes to its guests' memory first.
    let report = engine.hydrate();
    assert_eq!((report.derived, report.started, report.waiting), (1, 0, 1));
    std::thread::sleep(Duration::from_millis(DISK_DELAY_MS));
    let report = engine.hydrate();
    assert_eq!((report.derived, report.started), (1, 1));
    settled(engine);
    let fills = node.remote.fills.lock().clone();
    assert_eq!(
        fills[0].key,
        format!("rootfs-{}", ObjectDigest::of_bytes(&disk.document))
    );
    assert_eq!(fills[0].kind, JobKind::Rootfs);
    assert_eq!(fills[0].tenant_id, id.tenant());
    let filled: Vec<String> = fills[0]
        .objects
        .iter()
        .map(|object| object.name.to_string())
        .collect();
    assert_eq!(filled, layers, "the layers in chain order, base first");
    assert_eq!(engine.hydrate().complete, 1);

    // The run ends: no job.
    engine.kill(id, crate::testing::mutation()).unwrap();
    engine.run_chores();
    assert_eq!(engine.hydrate().derived, 0);
}

/// Publishes on `node` a disk chain a restore of `pushed` would serve, whose layers the origin
/// holds and the root grants: the disk, its chain's document and its layers, base first.
fn with_disk(
    node: &FakeNode,
    pushed: &mut Pushed,
) -> (crate::RemoteDisk, ObjectDigest, Vec<String>) {
    let (drive, size) = node.template_drive();
    let (disk, _) = node.publish_chain(size, drive, false);
    let frozen = agentrun_artifact_format::DiskChainDocument::decode(&disk.document).unwrap();
    let layers: Vec<String> = frozen
        .document()
        .lowers
        .iter()
        .map(|layer| layer.name.to_string())
        .collect();
    for layer in &layers {
        let path = node.remote.objects.lock()[layer].clone();
        pushed
            .objects
            .insert(layer.clone(), fs::read(path).unwrap());
        pushed.served.grants.push(Grant {
            blob: layer.clone(),
            copy: CopyId::new_v7(),
        });
    }
    let document = ObjectDigest::of_bytes(&disk.document);
    *node.remote.fill_objects.lock() = pushed.objects.clone();
    (disk, document, layers)
}

#[test]
fn a_held_checkpoint_s_disk_jobs_follow_its_memory_jobs_as_its_level_says() {
    for (level, expected) in [
        (DistributionLevel::Head, vec!["memory-head", "rootfs-head"]),
        (
            DistributionLevel::Hot,
            vec!["memory-head", "rootfs-head", "hot-memory", "hot-rootfs"],
        ),
        (
            DistributionLevel::Disk,
            vec!["memory-head", "rootfs-head", "rootfs"],
        ),
        (
            DistributionLevel::Full,
            vec!["memory-head", "memory", "rootfs-head", "rootfs"],
        ),
    ] {
        let mut pushed = pushed();
        let (node, _) = hydrating(&pushed.objects);
        let (disk, document, layers) = with_disk(&node, &mut pushed);
        let held = node
            .engine()
            .lay_out_startup(artifact(), level, Some(&pushed.served), &[disk])
            .unwrap();
        let jobs = derive(
            &node.engine().core,
            &Vec::new(),
            &Vec::new(),
            &[held],
            tenant(),
        );
        let keys: Vec<String> = jobs.iter().map(|(_, job)| job.key.clone()).collect();
        let want: Vec<String> = expected
            .iter()
            .map(|prefix| match *prefix {
                "memory-head" | "memory" | "hot-memory" => format!("{prefix}-{}", pushed.chain),
                _ => format!("{prefix}-{document}"),
            })
            .collect();
        assert_eq!(keys, want, "{level:?}");
        for (_, job) in &jobs {
            assert_eq!(job.tenant_id, tenant());
            if job.key.starts_with("rootfs-head-") {
                // The base layer's one bootstrap extent the document does not carry.
                assert_eq!(job.kind, JobKind::Rootfs);
                assert_eq!(job.objects.len(), 1);
                assert_eq!(job.objects[0].name.to_string(), layers[0]);
                assert_eq!(
                    job.objects[0].extents,
                    vec![LogicalExtent {
                        offset: 0,
                        length: 4
                    }]
                );
            } else if job.key.starts_with("rootfs-") {
                let names = job.objects.iter().map(|object| object.name.to_string());
                assert_eq!(names.collect::<Vec<_>>(), layers);
            }
        }
    }
}

#[test]
fn a_disk_head_job_warms_its_extents_and_counts_as_held_until_its_hold_ends() {
    let mut pushed = pushed();
    let (node, store) = hydrating(&pushed.objects);
    let engine = node.engine();
    let (disk, document, layers) = with_disk(&node, &mut pushed);
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Head,
            Some(&pushed.served),
            &[disk],
        )
        .unwrap();
    engine.hold_startups(vec![held]);

    // The memory head and the disk head fill side by side: they are different chains.
    let report = engine.hydrate();
    assert_eq!((report.derived, report.started), (2, 2));
    settled(engine);
    let fills = node.remote.fills.lock().clone();
    let head = format!("rootfs-head-{document}");
    assert!(fills.iter().any(|fill| fill.key == head));
    // Warmed into the sparse cache: nothing whole in the store.
    assert!(!store.join(&layers[0]).exists());
    let report = engine.hydrate();
    assert_eq!((report.complete, report.started), (2, 0));

    // Its hold ends: the head job runs again.
    engine
        .core
        .hydration
        .state
        .lock()
        .ranged
        .insert(head.clone(), Instant::now());
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    assert_eq!(
        node.remote
            .fills
            .lock()
            .iter()
            .filter(|fill| fill.key == head)
            .count(),
        2
    );
}

#[test]
fn a_full_checkpoint_s_disk_chain_is_filled_whole_and_then_its_head_job_holds_nothing() {
    let mut pushed = pushed();
    let (node, store) = hydrating(&pushed.objects);
    let engine = node.engine();
    let (disk, document, layers) = with_disk(&node, &mut pushed);
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[disk],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    for _ in 0..8 {
        let report = engine.hydrate();
        settled(engine);
        if report.started == 0 && report.waiting == 0 {
            break;
        }
    }
    for layer in &layers {
        assert!(store.join(layer).exists(), "{layer} is in the store whole");
    }
    let whole = format!("rootfs-{document}");
    let fills = node.remote.fills.lock().clone();
    assert_eq!(fills.iter().filter(|fill| fill.key == whole).count(), 1);
    // Every job is complete: the head job's object is held whole, so its hold is not needed.
    engine.core.hydration.state.lock().ranged.clear();
    let report = engine.hydrate();
    assert_eq!((report.started, report.waiting), (0, 0));
    assert_eq!(report.complete, report.derived);
}

#[test]
fn a_job_the_store_s_budget_has_no_room_for_waits_its_turn() {
    let pushed = pushed();
    // A budget that holds the chain's head but not its data.
    let head: u64 = FakeNode::new()
        .engine()
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap()
        .memory
        .unwrap()
        .head
        .iter()
        .map(|object| object.size)
        .sum();
    let (node, store) = hydrating_with(&pushed.objects, |settings| {
        settings.hydration_max_bytes = head;
    });
    let engine = node.engine();
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    *node.remote.fill_paused.lock() = true;
    let report = engine.hydrate();
    assert_eq!((report.started, report.over_budget), (1, 0));
    node.remote.release_fills();
    settled(engine);
    // The head is whole in the store and fills the budget: the whole job waits, and keeps
    // waiting while nothing gives room back.
    for _ in 0..2 {
        let report = engine.hydrate();
        assert_eq!(
            (report.complete, report.started, report.over_budget),
            (1, 0, 1)
        );
    }
    assert_eq!(node.remote.fills.lock().len(), 1);
    assert!(fs::read_dir(&store).unwrap().count() >= 1);
}

#[test]
fn the_sweep_keeps_what_running_guests_read_and_gives_up_the_rest_to_the_budget() {
    let pushed = pushed();
    // A budget of one byte: only what a running guest reads may stay.
    let node = serving_with(&pushed.objects, false, 1);
    let store = node.settings.hydration_dirs[0].clone();
    fs::create_dir_all(&store).unwrap();
    // The store holds the chain whole, from an earlier fill, and one object nothing reads.
    for (name, bytes) in &pushed.objects {
        fs::write(store.join(name), bytes).unwrap();
    }
    let stray = ObjectName::Content(ObjectDigest::of_bytes(b"stray")).to_string();
    fs::write(store.join(&stray), b"stray").unwrap();
    let engine = node.engine();

    // Before the first pass, everything is kept.
    assert_eq!(engine.sweep_hydration().objects, 0);
    let id = run_over(&node, &pushed.served);
    // Left to its origins, the running chain makes no job, and its objects are kept as read;
    // the stray object goes, and so does the VMM state, which a running guest no longer reads.
    assert_eq!(engine.hydrate().derived, 0);
    let read: Vec<String> = engine
        .core
        .hydration
        .state
        .lock()
        .chains
        .values()
        .next()
        .unwrap()
        .whole()
        .iter()
        .map(|object| object.name.to_string())
        .collect();
    assert!(read.len() < pushed.objects.len());
    let evicted = engine.sweep_hydration();
    assert_eq!(evicted.objects, 1 + pushed.objects.len() - read.len());
    assert!(!store.join(&stray).exists());
    for name in pushed.objects.keys() {
        assert_eq!(store.join(name).exists(), read.contains(name), "{name}");
    }

    // The run ends: its objects go at the next sweep.
    engine.kill(id, crate::testing::mutation()).unwrap();
    engine.run_chores();
    let _ = engine.hydrate();
    assert_eq!(engine.sweep_hydration().objects, read.len());
}

#[test]
fn a_running_guest_s_chain_fills_beyond_the_budget_its_reads_are_not_counted_in() {
    let pushed = pushed();
    // A budget of one byte: no pushed checkpoint's job fits it, but a running guest's does.
    let node = serving_with(&pushed.objects, true, 1);
    let engine = node.engine();
    let id = run_over(&node, &pushed.served);
    let report = engine.hydrate();
    assert_eq!((report.started, report.over_budget), (1, 0));
    settled(engine);
    assert_eq!(engine.hydrate().complete, 1);
    engine.kill(id, crate::testing::mutation()).unwrap();
}

#[test]
fn a_hot_checkpoint_s_chains_are_warmed_held_for_an_hour_and_kept_in_the_ledger() {
    let mut pushed = pushed();
    let (node, _) = hydrating_with(&pushed.objects, |settings| {
        settings.hydration_hot_memory_cap_bytes = 1 << 20;
        settings.hydration_hot_disk_cap_bytes = 3 << 20;
        settings.hydration_hot_budget_bytes = 1 << 30;
        settings.sparse_cache_dir = Some(settings.data_dir.join("sparse-chunks"));
    });
    let engine = node.engine();
    // No look yet: the fake remote process writes nothing into the cache.
    let look_at = |at: Option<Instant>| engine.core.hydration.state.lock().hot_looked = at;
    look_at(Some(Instant::now() + Duration::from_secs(60 * 60)));
    let (disk, document, _) = with_disk(&node, &mut pushed);
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[disk],
        )
        .unwrap()
        .of_template("base");
    engine.hold_startups(vec![held]);
    // A disk chain to lay out, a memory chain not decoded, and no hot entry held yet.
    assert_eq!(holding_of(engine), holding(false, false, false));
    let (memory_key, disk_key) = (
        format!("hot-memory-{}", pushed.chain),
        format!("hot-rootfs-{document}"),
    );
    // A chain's jobs fill one at a time: passes run until every job has had its fill.
    let until = Instant::now() + Duration::from_secs(10);
    while engine.core.hydration.state.lock().hot.entries().len() < 2 {
        assert!(Instant::now() < until, "the hot jobs did not fill");
        engine.hydrate();
        settled(engine);
    }
    let fills = node.remote.fills.lock().clone();
    for (key, want) in [(&memory_key, 1 << 20), (&disk_key, 3 << 20)] {
        let fill = fills.iter().find(|fill| &fill.key == key).unwrap();
        assert!(fill.objects.is_empty());
        let cap = match fill.hot.as_ref().unwrap() {
            HotJob::Disk {
                cap_bytes, hint, ..
            } => {
                assert!(hint.is_empty(), "the chain's own record");
                *cap_bytes
            }
            HotJob::Memory { cap_bytes, .. } => *cap_bytes,
        };
        assert_eq!(cap, want);
    }
    assert_eq!(holding_of(engine), holding(true, false, false));
    {
        let state = engine.core.hydration.state.lock();
        assert_eq!(state.hot.held_bytes(), 2 * (64 << 10));
        assert_eq!(state.hot.cut_bytes(), 2 * (4 << 10));
        let entry = &state.hot.entries()[0];
        assert!(entry.starts.contains(&"base".to_owned()));
    }
    // Held for an hour: the next pass starts no hot fill.
    let filled = node.remote.fills.lock().len();
    let report = engine.hydrate();
    assert_eq!(report.started, 0);
    assert_eq!(node.remote.fills.lock().len(), filled);
    // A look that finds in the cache what the fills brought in changes nothing.
    let cache = engine.core.settings.sparse_cache_dir.clone().unwrap();
    let entries = engine.core.hydration.state.lock().hot.entries().to_vec();
    for range in entries.iter().flat_map(|entry| &entry.ranges) {
        let object = ObjectRef::new(range.name, range.size);
        let chunk = agentrun_artifact_format::PUBLICATION_CHUNK_BYTES as u64;
        for extent in &range.extents {
            let run: Vec<_> = (extent.offset..extent.offset + extent.length)
                .step_by(chunk as usize)
                .map(|at| vec![7u8; chunk.min(range.size - at) as usize].into())
                .collect();
            let cache = agentrun_remote_reads::SparseCache::new(&cache);
            let first = extent.offset / chunk;
            agentrun_remote_reads::ChunkStore::write_run(&cache, &object, first, &run).unwrap();
        }
    }
    look_at(None);
    engine.hydrate();
    assert!(holding_of(engine).warmed);
    // The cache lets the disk's data go behind the node's back: the next look loses the entry,
    // nothing fetches it, and its key waits an hour.
    let disk = entries.iter().find(|entry| entry.key == disk_key).unwrap();
    for range in &disk.ranges {
        fs::remove_dir_all(cache.join(range.name.to_string())).unwrap();
    }
    look_at(None);
    assert_eq!(engine.hydrate().started, 0);
    let known = |key: &String| {
        let state = engine.core.hydration.state.lock();
        state.hot.entries().iter().any(|entry| &entry.key == key)
    };
    assert!(!known(&disk_key) && known(&memory_key));
    assert_eq!(node.remote.fills.lock().len(), filled);
    assert!(!holding_of(engine).warmed, "a lost entry is not held");
    engine.core.hydration.state.lock().ranged.clear();
    let before = node.remote.fills.lock().len();
    engine.hydrate();
    settled(engine);
    let fills = node.remote.fills.lock().clone();
    assert!(
        !fills[before..].iter().any(|fill| fill.key == disk_key),
        "lost for an hour"
    );
}

#[test]
fn a_hot_job_waits_while_the_ledger_has_no_room_and_a_decoded_memory_makes_none() {
    let mut pushed = pushed();
    let (node, _) = hydrating_with(&pushed.objects, |settings| {
        settings.hydration_hot_memory_cap_bytes = 1 << 20;
        settings.hydration_hot_disk_cap_bytes = 1 << 20;
        settings.hydration_hot_budget_bytes = 1 << 19;
    });
    let engine = node.engine();
    let (disk, document, _) = with_disk(&node, &mut pushed);
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[disk],
        )
        .unwrap();
    engine.hold_startups(vec![held.clone()]);
    let skipped = METRICS.hot_skipped_for_budget_total.get(());
    for _ in 0..4 {
        engine.hydrate();
        settled(engine);
    }
    assert!(METRICS.hot_skipped_for_budget_total.get(()) > skipped);
    let fills = node.remote.fills.lock().clone();
    assert!(
        !fills.iter().any(|fill| fill.hot.is_some()),
        "no room for a cap"
    );
    assert!(engine.core.hydration.state.lock().hot.entries().is_empty());
    // A memory chain decoded here plays back from its flat image: no hot memory job.
    engine.run_chores();
    let jobs = derive(&engine.core, &Vec::new(), &Vec::new(), &[held], tenant());
    let keys: Vec<&str> = jobs.iter().map(|(_, job)| job.key.as_str()).collect();
    if decoded_here(
        &engine.core,
        engine.core.hydration.state.lock().held[0]
            .memory
            .as_ref()
            .unwrap(),
    ) {
        assert!(
            !keys.iter().any(|key| key.starts_with("hot-memory-")),
            "{keys:?}"
        );
    }
    assert!(keys.contains(&format!("hot-rootfs-{document}").as_str()));
}

fn queued(key: &str) -> ((), HydrationJob) {
    (
        (),
        HydrationJob {
            version: RecordVersion::CURRENT,
            key: key.to_owned(),
            kind: JobKind::Memory,
            tenant_id: tenant(),
            artifact: None,
            objects: Vec::new(),
            hot: None,
        },
    )
}

#[test]
fn the_queue_puts_the_waited_first_then_the_just_started_then_the_rest_in_derivation_order() {
    let jobs = ["a", "b", "c", "d", "e"].map(queued).to_vec();
    let waited = ["d", "gone", "b"].map(String::from);
    let started = ["e", "b"].map(String::from);
    let keys: Vec<String> = queue(jobs, &waited, &started)
        .into_iter()
        .map(|(_, job)| job.key)
        .collect();
    assert_eq!(keys, ["d", "b", "e", "a", "c"]);
}

#[test]
fn a_job_that_waited_keeps_its_place_ahead_of_one_derived_before_it() {
    let (first, second, third) = (pushed(), pushed_with(&[3, 5]), pushed_with(&[4, 6]));
    let mut origin = first.objects.clone();
    origin.extend(second.objects.clone());
    origin.extend(third.objects.clone());
    let (node, _) = hydrating_with(&origin, |settings| settings.hydration_max_fills = 1);
    let engine = node.engine();
    let lay = |pushed: &Pushed| {
        engine
            .lay_out_startup(
                artifact(),
                DistributionLevel::Full,
                Some(&pushed.served),
                &[],
            )
            .unwrap()
    };
    let whole = |pushed: &Pushed| format!("memory-{}", pushed.chain);
    // One fill at a time: the first chain's head fills, and the rest wait in derivation order.
    // The chains' heads are the same objects, so that fill holds every head.
    engine.hold_startups(vec![lay(&first), lay(&second)]);
    *node.remote.fill_paused.lock() = true;
    let report = engine.hydrate();
    assert_eq!((report.started, report.waiting), (1, 3));
    node.remote.release_fills();
    settled(engine);
    // A third checkpoint now derives ahead of the others; the first's whole job waited, so it
    // goes first, and the third's waits behind the second's.
    engine.hold_startups(vec![lay(&third), lay(&first), lay(&second)]);
    *node.remote.fill_paused.lock() = true;
    let report = engine.hydrate();
    assert_eq!((report.complete, report.started, report.waiting), (3, 1, 2));
    node.remote.release_fills();
    settled(engine);
    let keys: Vec<String> = node
        .remote
        .fills
        .lock()
        .iter()
        .map(|job| job.key.clone())
        .collect();
    assert_eq!(
        keys,
        vec![format!("memory-head-{}", first.chain), whole(&first)]
    );
    assert_eq!(
        engine.core.hydration.state.lock().queue,
        vec![whole(&second), whole(&third)]
    );
}

#[test]
fn a_sandbox_that_starts_running_is_taken_by_the_next_pass_with_its_chain_s_job() {
    let pushed = pushed();
    let node = serving(&pushed.objects, true);
    let id = run_over(&node, &pushed.served);
    let engine = node.engine();
    assert_eq!(engine.core.hydration.state.lock().started, vec![id]);
    let (running, disks) = engine.running_jobs();
    assert_eq!(
        started_keys(&[id], &running, &disks),
        vec![format!("memory-{}", pushed.chain)]
    );
    assert!(started_keys(&[crate::testing::sandbox()], &running, &disks).is_empty());
    engine.hydrate();
    assert!(engine.core.hydration.state.lock().started.is_empty());
}

#[test]
fn passes_are_spaced_while_a_create_runs_and_for_100_ms_after_the_last_ends() {
    let node = FakeNode::new();
    let engine = node.engine();
    let began = Instant::now();
    assert_eq!(engine.hydration_spacing(began, began), Duration::ZERO);
    let running = engine.core.hydration.create_running();
    assert_eq!(engine.hydration_spacing(began, began), HOT_PASS_SPACING);
    assert_eq!(
        engine.hydration_spacing(began, began + Duration::from_millis(100)),
        Duration::from_millis(150)
    );
    assert_eq!(
        engine.hydration_spacing(began, began + Duration::from_secs(1)),
        Duration::ZERO
    );
    drop(running);
    let ended = Instant::now();
    assert!(!engine.hydration_spacing(ended, ended).is_zero());
    assert_eq!(
        engine.hydration_spacing(ended, ended + Duration::from_millis(100)),
        Duration::ZERO
    );
}

#[test]
fn a_held_checkpoint_is_ready_once_each_flat_form_its_ask_names_is_settled() {
    let pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    let engine = node.engine();
    let both = FlatAsk {
        disk: true,
        memory: true,
    };
    let mut full = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    full.flat = both;
    // A flat memory asked below `full` is not heeded; a checkpoint with nothing asked is ready.
    let mut hot = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    hot.flat = both;
    let mut built = HeldStartup::built_here(artifact(), DistributionLevel::Disk);
    built.flat = both;
    engine.hold_startups(vec![full.clone(), hot.clone(), built.clone()]);
    let mut ready = engine.ready_startups();
    ready.sort();
    let mut want = vec![hot.artifact, built.artifact];
    want.sort();
    assert_eq!(ready, want);

    // The full checkpoint's memory chain filled whole and decoded here: ready.
    *node.remote.fill_paused.lock() = false;
    for _ in 0..2 {
        engine.hydrate();
        settled(engine);
    }
    engine.distribute_flat(&[(pushed.chain, true)]);
    assert_eq!(engine.build_flat(&|| false).built, 1);
    engine.hydrate();
    assert!(engine.ready_startups().contains(&full.artifact));
}

#[test]
fn a_flat_disk_asked_of_a_checkpoint_with_a_disk_chain_is_not_settled() {
    let mut pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    let (disk, _, _) = with_disk(&node, &mut pushed);
    let engine = node.engine();
    let mut held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Disk,
            Some(&pushed.served),
            &[disk],
        )
        .unwrap();
    held.flat = FlatAsk {
        disk: true,
        memory: false,
    };
    engine.hold_startups(vec![held.clone()]);
    assert!(engine.ready_startups().is_empty());
    held.flat.disk = false;
    engine.hold_startups(vec![held.clone()]);
    assert_eq!(engine.ready_startups(), vec![held.artifact]);
}

/// A hot node lays out the images a startup build recorded the first reads of: each image it was
/// told the chain of and does not hold decoded makes a hot job of its own, warmed at the recorded
/// reads and cut at the image cap, its layers read by the copies the template's push names.
#[test]
fn a_hot_checkpoint_s_recorded_images_are_warmed_unless_decoded_here() {
    let pushed = pushed();
    let (node, _) = hydrating_with(&pushed.objects, |settings| {
        settings.hydration_hot_memory_cap_bytes = 1 << 20;
        settings.hydration_hot_disk_cap_bytes = 1 << 20;
        settings.hydration_hot_image_cap_bytes = 2 << 20;
        settings.hydration_hot_budget_bytes = 1 << 30;
    });
    let engine = node.engine();
    let data_dir = node.settings.data_dir.clone();
    // The template's image, as its pull told the node: a disk chain whose layers the origin holds.
    let (drive, size) = node.template_drive();
    let (image, _) = node.publish_chain(size, drive, false);
    crate::subsystems::chain_documents::record(&data_dir, &image.document).unwrap();
    let frozen = agentrun_artifact_format::DiskChainDocument::decode(&image.document).unwrap();
    let identity = frozen.identity();
    let copies: BTreeMap<String, String> = frozen
        .document()
        .lowers
        .iter()
        .map(|layer| (layer.name.to_string(), CopyId::new_v7().to_string()))
        .collect();
    let reads = vec![
        agentrun_artifact_format::Extent {
            offset: 8192,
            length: 4096,
        },
        agentrun_artifact_format::Extent {
            offset: 0,
            length: 4096,
        },
    ];
    let document = agentrun_artifact_format::ImageReads {
        images: vec![
            agentrun_artifact_format::ImageRecord {
                image: identity,
                reads: reads.clone(),
            },
            // An image the node was never told the chain of.
            agentrun_artifact_format::ImageRecord {
                image: ChainIdentity::from_bytes([9; 32]),
                reads: reads.clone(),
            },
        ],
    }
    .freeze()
    .unwrap();
    let named = agentrun_artifact_format::SizedObject {
        name: ObjectName::Content(document.digest()),
        size: document.bytes().len() as u64,
    };
    publication_store(&node.settings)
        .unwrap()
        .write_object(&named.name, document.bytes())
        .unwrap();
    let mut held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    let laid = engine.lay_out_startup_images(
        &mut held,
        Some(&(named, format!("objects/{}", named.name))),
        &pushed.served.source,
        &copies,
    );
    assert_eq!(
        laid,
        LaidImages {
            warmed: 1,
            decoded: 0,
            unknown: 1,
            unfit: 0,
        }
    );
    let key = image_key(identity, &reads);
    assert!(key.starts_with("hot-image-sha256:"));
    // Another template over the image reads something else of it first: it has a job of its own.
    let others = [agentrun_artifact_format::Extent {
        offset: 8192,
        length: 4096,
    }];
    assert_ne!(image_key(identity, &others), key);
    let jobs = derive(
        &engine.core,
        &Vec::new(),
        &Vec::new(),
        &[held.clone()],
        tenant(),
    );
    let (_, job) = jobs.iter().find(|(_, job)| job.key == key).unwrap();
    assert_eq!(job.kind, JobKind::Rootfs);
    match job.hot.as_ref().unwrap() {
        HotJob::Disk {
            hint,
            cap_bytes,
            grants,
            manifest,
            ..
        } => {
            assert_eq!(
                hint,
                &vec![
                    LogicalExtent {
                        offset: 8192,
                        length: 4096
                    },
                    LogicalExtent {
                        offset: 0,
                        length: 4096
                    },
                ]
            );
            assert_eq!(*cap_bytes, 2 << 20);
            assert_eq!(grants.len(), frozen.document().lowers.len());
            assert_eq!(manifest.as_bytes(), image.document.as_slice());
        }
        HotJob::Memory { .. } => panic!("an image's job warms a disk chain"),
    }
    // Its first pass warms it into the ledger of hot entries.
    engine.hold_startups(vec![held.clone()]);
    let until = Instant::now() + Duration::from_secs(10);
    while !engine
        .core
        .hydration
        .state
        .lock()
        .hot
        .entries()
        .iter()
        .any(|entry| entry.key == key)
    {
        assert!(Instant::now() < until, "the image's hot job did not fill");
        engine.hydrate();
        settled(engine);
    }
    // Once the node holds the image decoded, its starts read the file: no job.
    let decoded = crate::subsystems::chain_documents::decoded_image(
        &data_dir,
        frozen.document().assembly_digest().as_bytes(),
    );
    fs::create_dir_all(decoded.parent().unwrap()).unwrap();
    fs::write(&decoded, b"").unwrap();
    let jobs = derive(&engine.core, &Vec::new(), &Vec::new(), &[held], tenant());
    assert!(!jobs.iter().any(|(_, job)| job.key == key));
    // A second lay-out finds the image decoded: it keeps the image's hot chain, which makes no
    // job while the file is there and makes one again once it goes.
    let mut again = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    let laid = engine.lay_out_startup_images(
        &mut again,
        Some(&(named, format!("objects/{}", named.name))),
        &pushed.served.source,
        &copies,
    );
    assert_eq!((laid.warmed, laid.decoded), (0, 1));
    assert!(again.hot.iter().any(|chain| chain.key == key));
    let jobs = derive(
        &engine.core,
        &Vec::new(),
        &Vec::new(),
        &[again.clone()],
        tenant(),
    );
    assert!(!jobs.iter().any(|(_, job)| job.key == key));
    fs::remove_file(&decoded).unwrap();
    let jobs = derive(&engine.core, &Vec::new(), &Vec::new(), &[again], tenant());
    assert!(jobs.iter().any(|(_, job)| job.key == key));
}

/// An image-reads document that is not read (none named, one the origin lacks, one the store
/// holds other bytes under the name of, one not named by its content, or one that does not
/// decode) lays out no image: the checkpoint keeps its own hot chains. One fetched from the
/// origin by the key of its copy is stored and laid out; an image of a chain the node was never
/// told is counted unknown.
#[test]
fn an_image_reads_document_that_is_not_read_lays_out_no_image() {
    let pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    let engine = node.engine();
    let mut held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    let before = held.hot.clone();
    let source = pushed.served.source.clone();
    let copies = BTreeMap::new();
    let none = LaidImages::default();
    let document_of = |offset: u64| {
        agentrun_artifact_format::ImageReads {
            images: vec![agentrun_artifact_format::ImageRecord {
                image: ChainIdentity::from_bytes([9; 32]),
                reads: vec![agentrun_artifact_format::Extent {
                    offset,
                    length: 4096,
                }],
            }],
        }
        .freeze()
        .unwrap()
    };
    let named_of = |document: &agentrun_artifact_format::Frozen<
        agentrun_artifact_format::ImageReads,
    >| agentrun_artifact_format::SizedObject {
        name: ObjectName::Content(document.digest()),
        size: document.bytes().len() as u64,
    };
    let key_of = |named: &agentrun_artifact_format::SizedObject| format!("objects/{}", named.name);
    // No document named.
    assert_eq!(
        engine.lay_out_startup_images(&mut held, None, &source, &copies),
        none
    );
    // A document the origin does not hold: its fetch fails, and nothing is left staged.
    let missing = named_of(&document_of(0));
    assert_eq!(
        engine.lay_out_startup_images(
            &mut held,
            Some(&(missing, key_of(&missing))),
            &source,
            &copies
        ),
        none
    );
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    let staged: Vec<_> = fs::read_dir(node.settings.data_dir.join("decoded"))
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name())
                .filter(|name| name.to_string_lossy().starts_with(".image-reads."))
                .collect()
        })
        .unwrap_or_default();
    assert!(staged.is_empty(), "{staged:?}");
    // Other bytes under the document's name: read from the store, and refused.
    let store = publication_store(&node.settings).unwrap();
    let other = named_of(&document_of(4096));
    store.write_object(&other.name, b"other bytes").unwrap();
    assert_eq!(
        engine.lay_out_startup_images(&mut held, Some(&(other, key_of(&other))), &source, &copies),
        none
    );
    // A document not named by its content.
    let assigned = agentrun_artifact_format::SizedObject {
        name: ObjectName::Assigned(agentrun_identity::AssignedName::new_v7(tenant())),
        size: 100,
    };
    assert_eq!(
        engine.lay_out_startup_images(
            &mut held,
            Some(&(assigned, key_of(&assigned))),
            &source,
            &copies
        ),
        none
    );
    // Bytes named by their content that are no image-reads document.
    let garbage = b"not an image-reads document";
    let undecoded = agentrun_artifact_format::SizedObject {
        name: ObjectName::Content(ObjectDigest::of_bytes(garbage)),
        size: garbage.len() as u64,
    };
    store.write_object(&undecoded.name, garbage).unwrap();
    assert_eq!(
        engine.lay_out_startup_images(
            &mut held,
            Some(&(undecoded, key_of(&undecoded))),
            &source,
            &copies
        ),
        none
    );
    assert_eq!(held.hot, before);
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);

    // A document the origin holds under the key of its copy: fetched, stored, and laid out.
    let fetched = document_of(8192);
    let named = named_of(&fetched);
    let at_origin = node.dir.path().join("origin-image-reads");
    fs::write(&at_origin, fetched.bytes()).unwrap();
    let key = format!("objects/{}.{}", named.name, CopyId::new_v7());
    node.remote.objects.lock().insert(key.clone(), at_origin);
    assert_eq!(
        engine.lay_out_startup_images(&mut held, Some(&(named, key)), &source, &copies),
        LaidImages {
            unknown: 1,
            ..LaidImages::default()
        }
    );
    assert_eq!(
        fs::read(store.object_path(&named.name)).unwrap(),
        fetched.bytes()
    );
    assert_eq!(held.hot, before);
}

/// A template held at its head makes the head job of each image the node does not hold decoded:
/// the bootstrap extents of an image's layer, an overlay metadata image's layers whole; an image
/// whose chain the node was not told makes none. A finished head job states the image's head
/// held.
#[test]
fn a_template_held_at_its_head_warms_each_image_s_head_and_states_it_held() {
    let lower = crate::testing::image_chain(b"lower");
    let metadata = crate::testing::image_chain_of(
        b"metadata",
        agentrun_artifact_format::RootRole::OverlayMetadata {
            layers: vec![
                agentrun_identity::ContentDigest::of_bytes(b"base"),
                agentrun_identity::ContentDigest::of_bytes(b"top"),
            ],
        },
    );
    let untold = crate::testing::image_chain(b"untold");
    let parts = |text: &str| {
        let frozen = DiskChainDocument::decode(text.as_bytes()).unwrap();
        let assembly = *frozen.assembly_digest().as_bytes();
        (assembly, frozen.document().lowers[0].name.to_string())
    };
    let (lower_assembly, lower_layer) = parts(&lower);
    let (metadata_assembly, metadata_layer) = parts(&metadata);
    let (untold_assembly, untold_layer) = parts(&untold);
    let origin = BTreeMap::from([
        (lower_layer.clone(), vec![1u8; 64]),
        (metadata_layer.clone(), vec![2u8; 64]),
    ]);
    let node = serving(&origin, true);
    let engine = node.engine();
    let mut pull = node.template_pull("t0a1b2c3/held:1", "origin-1", crate::TemplateDisk::Holes);
    pull.images = vec![lower.clone().into_bytes(), metadata.clone().into_bytes()];
    for layer in [&lower_layer, &metadata_layer, &untold_layer] {
        pull.copies.insert(
            layer.clone(),
            agentrun_identity::CopyId::new_v7().to_string(),
        );
    }
    assert!(
        engine
            .hold_template_head(&pull, "sha256:manifest", Duration::from_secs(5))
            .unwrap()
    );
    // The head names an image whose chain the node was not told.
    let mut heads = node.local.as_ref().unwrap().template_heads();
    heads[0]
        .head
        .images
        .push(crate::subsystems::chain_documents::assembly_text(
            &untold_assembly,
        ));
    let jobs = template_head_jobs(
        &engine.core.settings.data_dir,
        &engine.core.settings.shard_dirs(),
        &heads,
        crate::entry::startup::node_tenant().unwrap(),
    );
    let keys: Vec<&str> = jobs.iter().map(|(_, job)| job.key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            image_head_key(&lower_assembly).as_str(),
            image_head_key(&metadata_assembly).as_str()
        ]
    );
    let (_, head) = &jobs[0];
    assert_eq!(head.objects.len(), 1);
    assert_eq!(head.objects[0].source, "sha256:manifest");
    assert_eq!(
        head.objects[0].extents,
        vec![LogicalExtent {
            offset: 0,
            length: 4
        }]
    );
    let (_, whole) = &jobs[1];
    assert!(
        whole.objects[0].extents.is_empty(),
        "the metadata image whole"
    );
    // The pass fills both; the warmed head is held.
    let shape = RootShape {
        images: vec![crate::entry::holding::RootImage::of(
            lower_assembly,
            Some(
                DiskChainDocument::decode(lower.as_bytes())
                    .unwrap()
                    .document(),
            ),
        )],
    };
    assert!(!engine.root_holding(&shape).head);
    assert_eq!(engine.hydrate().started, 2);
    settled(engine);
    assert!(engine.image_head_held(&lower_assembly));
    let holding = engine.root_holding(&shape);
    assert!(
        holding.head && !holding.realized && !holding.encoded,
        "{holding:?}"
    );
    // An image held decoded makes no head job.
    let decoded = crate::subsystems::chain_documents::decoded_image(
        &engine.core.settings.data_dir,
        &lower_assembly,
    );
    fs::create_dir_all(decoded.parent().unwrap()).unwrap();
    fs::write(&decoded, b"").unwrap();
    let jobs = template_head_jobs(
        &engine.core.settings.data_dir,
        &engine.core.settings.shard_dirs(),
        &heads,
        crate::entry::startup::node_tenant().unwrap(),
    );
    assert_eq!(jobs.len(), 1);
}

/// A checkpoint whose image record names an image the node was not told the chain of when it
/// was laid out keeps what lays the records out again: once a pull or a head hold of its
/// template tells the node the chain, the image's hot chain is made, and nothing is pending.
#[test]
fn image_records_laid_out_before_the_template_s_chains_are_told_are_laid_out_again() {
    let pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    let engine = node.engine();
    let data_dir = node.settings.data_dir.clone();
    let (drive, size) = node.template_drive();
    let (image, _) = node.publish_chain(size, drive, false);
    let frozen = agentrun_artifact_format::DiskChainDocument::decode(&image.document).unwrap();
    let copies: BTreeMap<String, String> = frozen
        .document()
        .lowers
        .iter()
        .map(|layer| (layer.name.to_string(), CopyId::new_v7().to_string()))
        .collect();
    let document = agentrun_artifact_format::ImageReads {
        images: vec![agentrun_artifact_format::ImageRecord {
            image: frozen.identity(),
            reads: vec![agentrun_artifact_format::Extent {
                offset: 0,
                length: 4096,
            }],
        }],
    }
    .freeze()
    .unwrap();
    let named = agentrun_artifact_format::SizedObject {
        name: ObjectName::Content(document.digest()),
        size: document.bytes().len() as u64,
    };
    publication_store(&node.settings)
        .unwrap()
        .write_object(&named.name, document.bytes())
        .unwrap();
    let mut held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    let laid = engine.lay_out_startup_images(
        &mut held,
        Some(&(named, format!("objects/{}", named.name))),
        &pushed.served.source,
        &copies,
    );
    assert_eq!(laid.unknown, 1);
    assert!(held.images_pending());
    let key = image_key(frozen.identity(), &document_reads(document.bytes()));
    assert!(!held.hot.iter().any(|chain| chain.key == key));
    // Nothing told yet: nothing changes.
    assert!(!engine.relay_startup_images(&mut held));
    assert!(held.images_pending());
    // Told the chain, the record makes the image's hot chain.
    crate::subsystems::chain_documents::record(&data_dir, &image.document).unwrap();
    assert!(engine.relay_startup_images(&mut held));
    assert!(held.hot.iter().any(|chain| chain.key == key));
    assert!(!held.images_pending());
    assert!(!engine.relay_startup_images(&mut held));
}

/// The key of the job that warms the first `reads` of `image`.
fn image_key(image: ChainIdentity, reads: &[agentrun_artifact_format::Extent]) -> String {
    format!(
        "hot-image-{}-{:016x}",
        ObjectDigest::from_bytes(*image.as_bytes()),
        reads_digest(reads)
    )
}

/// The reads of the one image of an image-reads document.
fn document_reads(bytes: &[u8]) -> Vec<agentrun_artifact_format::Extent> {
    let document = agentrun_artifact_format::ImageReads::decode(bytes).unwrap();
    document.document().images[0].reads.clone()
}

/// A node whose remote process fills, with one pull place for each origin.
fn template_node() -> FakeNode {
    let node = FakeNode::served_with(|settings| settings.template_pulls = 1);
    node.remote.serves_fills.store(true, Ordering::SeqCst);
    node
}

/// A template its origin holds as `reference`, over a disk of `gib` GiB: one of another size has
/// other layers.
fn template_of(node: &FakeNode, reference: &str, gib: u64) -> TemplatePull {
    let (disk, _) = node.publish_chain(gib << 30, 1, false);
    let document = disk.document;
    node.template_pull(
        reference,
        "origin-1",
        crate::TemplateDisk::Chain { document },
    )
}

/// The first restore that left a template to the loop did so before the disks' wait began.
fn waited_out(engine: &Engine<crate::testing::FakeDriver>) {
    let delay = engine.core.settings.hydration_disk_delay;
    let mut state = engine.core.hydration.state.lock();
    for wanted in &mut state.templates {
        wanted.since = wanted.since.checked_sub(delay).unwrap();
    }
    state.retry.clear();
}

#[test]
fn a_template_left_to_the_loop_is_pulled_once_and_only_after_the_disks_wait() {
    let node = template_node();
    let pull = template_of(&node, "t0a1b2c3/left:1", 1);
    let engine = node.engine();
    // Two restores of a burst leave it to the loop: neither fetches anything of it.
    engine.pull_in_background(pull.clone(), Duration::from_secs(10));
    engine.pull_in_background(pull.clone(), Duration::from_secs(10));
    let report = engine.hydrate();
    assert_eq!((report.started, report.waiting), (0, 1));
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 0);
    waited_out(engine);
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    assert!(engine.holds_template("t0a1b2c3/left:1"));
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert!(!node.remote.purposes.lock()[0].is_waited());
    assert_eq!(engine.hydrate(), HydrationReport::default());
    // One a start pulled meanwhile leaves the loop nothing to pull.
    engine.pull_in_background(pull, Duration::from_secs(10));
    assert_eq!(engine.hydrate(), HydrationReport::default());
    assert!(engine.core.hydration.state.lock().templates.is_empty());
}

#[test]
fn a_boot_that_joins_the_loop_s_pull_is_waited_for_and_finds_its_place_free() {
    let node = template_node();
    let pull = template_of(&node, "t0a1b2c3/left:1", 1);
    let other = template_of(&node, "t0a1b2c3/other:1", 2);
    *node.remote.delay.lock() = Duration::from_millis(500);
    let engine = node.engine();
    engine.pull_in_background(pull.clone(), Duration::from_secs(10));
    waited_out(engine);
    assert_eq!(engine.hydrate().started, 1);
    let until = Instant::now() + Duration::from_secs(10);
    while node.remote.purposes.lock().is_empty() {
        assert!(Instant::now() < until, "the pull asked for nothing");
        std::thread::sleep(Duration::from_millis(2));
    }
    // The origin's one pull place is free for a boot of another template.
    engine
        .pull_for_restore(&other, Duration::from_secs(5))
        .unwrap();
    assert!(node.remote.purposes.lock()[1].is_waited());
    settled(engine);

    let third = template_of(&node, "t0a1b2c3/third:1", 3);
    engine.pull_in_background(third.clone(), Duration::from_secs(10));
    waited_out(engine);
    assert_eq!(engine.hydrate().started, 1);
    while node.remote.purposes.lock().len() < 3 {
        assert!(Instant::now() < until, "the pull asked for nothing");
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!node.remote.purposes.lock()[2].is_waited());
    engine
        .pull_for_restore(&third, Duration::from_secs(5))
        .unwrap();
    assert!(node.remote.purposes.lock()[2].is_waited(), "a start waits");
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 3);
}

#[test]
fn a_template_that_cannot_be_pulled_is_left_to_its_next_start() {
    let node = template_node();
    let pull = template_of(&node, "t0a1b2c3/lost:1", 1);
    node.remote.objects.lock().clear();
    let engine = node.engine();
    engine.pull_in_background(pull.clone(), Duration::from_secs(10));
    for pulls in 1..=PULL_TRIES {
        waited_out(engine);
        assert_eq!(engine.hydrate().started, 1, "pull {pulls}");
        settled(engine);
        assert_eq!(engine.hydrate().started, 0, "a failed one waits first");
    }
    waited_out(engine);
    assert_eq!(engine.hydrate(), HydrationReport::default());
    assert_eq!(
        node.remote.fetches.load(Ordering::SeqCst),
        u64::from(PULL_TRIES)
    );
    engine.pull_in_background(pull, Duration::from_secs(10));
    assert_eq!(engine.hydrate().waiting, 1, "its next start asks again");
}

/// What the remote process could not let go of is asked for again at the next pass.
#[test]
fn chunks_that_were_not_let_go_are_asked_for_again() {
    let pushed = pushed();
    let (node, _) = hydrating_with(&pushed.objects, |_| {});
    let engine = node.engine();
    let digest = ObjectDigest::from_bytes([9; 32]);
    let range = agentrun_node_channel::records::jobs::HotRange {
        kind: agentrun_node_channel::records::jobs::JobKind::Memory,
        source: "manifest".to_owned(),
        name: agentrun_artifact_format::ObjectName::Content(digest),
        size: 1 << 20,
        extents: vec![agentrun_node_channel::records::backing::LogicalExtent {
            offset: 0,
            length: 64 << 10,
        }],
    };
    let waiting = || engine.core.hydration.state.lock().unforgotten.clone();
    engine.core.hydration.state.lock().unforgotten = vec![range.clone()];
    node.remote.refuses_forgets.store(true, Ordering::SeqCst);
    engine.hydrate();
    assert_eq!(waiting(), [range]);
    node.remote.refuses_forgets.store(false, Ordering::SeqCst);
    engine.hydrate();
    assert!(waiting().is_empty());
    assert_eq!(node.remote.forgets.lock().len(), 2);
}

/// What a guest wrote is named by its writer, not by its bytes: its chain is filled as any other.
#[test]
fn a_chain_with_an_object_its_writer_named_is_filled_kept_and_evicted() {
    let (pushed, given) = assigned(pushed());
    let (node, store) = hydrating(&pushed.objects);
    let engine = node.engine();
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Full,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    for _ in 0..2 {
        engine.hydrate();
        settled(engine);
    }
    let stored = store.join(given.to_string());
    assert_eq!(
        fs::read(&stored).unwrap(),
        pushed.objects[&given.to_string()]
    );
    let report = engine.hydrate();
    assert_eq!((report.complete, report.missing_bytes), (2, 0));
    let standing = || engine.core.hydration.state.lock().standings.of(&given);
    assert_eq!(standing(), crate::hydrated::Standing::Kept);

    // A file of another size is not the object.
    fs::write(&stored, b"short").unwrap();
    assert_eq!(engine.hydrate().complete, 1);
    settled(engine);

    // With nothing left that names it, it counts against the budget and goes.
    let held = fs::read_dir(&store).unwrap().flatten();
    let held = held.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()));
    let held = held.count();
    engine.hold_startups(Vec::new());
    engine.hydrate();
    assert_eq!(standing(), crate::hydrated::Standing::Ordinary);
    let dirs = std::slice::from_ref(&store);
    let evicted = crate::hydrated::sweep(
        dirs,
        &engine.core.hydration.state.lock().standings,
        0,
        &|_| false,
    );
    assert_eq!((evicted.objects, evicted.in_use), (held, 0));
    assert!(!stored.exists());
}

#[test]
fn a_fill_that_panics_gives_its_place_back_and_runs_again() {
    let pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    let engine = node.engine();
    // The head job alone: a chain's other job would run in the place that the panic gave back.
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Disk,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    node.remote.panics.store(1, Ordering::SeqCst);
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    let key = format!("memory-head-{}", pushed.chain);
    {
        let mut state = engine.core.hydration.state.lock();
        assert!(state.committed.is_empty());
        // It waits as any fill that did not finish.
        assert!(state.retry.remove(&key).is_some());
    }
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    let fills = node.remote.fills.lock();
    let filled = fills.iter().filter(|job| job.key == key).count();
    assert_eq!(filled, 2, "the job that panicked ran again, to its end");
    drop(fills);
    assert_eq!(engine.hydrate().complete, 1);
}

#[test]
fn what_failed_while_the_remote_process_was_away_runs_when_it_serves_again() {
    let pushed = pushed();
    let (node, _) = hydrating(&pushed.objects);
    let engine = node.engine();
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Head,
            Some(&pushed.served),
            &[],
        )
        .unwrap();
    engine.hold_startups(vec![held]);
    node.remote.panics.store(1, Ordering::SeqCst);
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    let report = engine.hydrate();
    assert_eq!(
        (report.started, report.waiting),
        (0, 1),
        "its retry is ahead"
    );
    engine.remote_serves();
    assert!(engine.wait_hydration(Duration::ZERO), "the pass is woken");
    assert_eq!(engine.hydrate().started, 1);
    settled(engine);
    assert_eq!(engine.hydrate().complete, 1);
}

/// Such a run maps the generations below as a file: their data is never read from its objects.
#[test]
fn a_guest_over_a_decoded_base_has_the_data_above_it_filled_and_kept_alone() {
    let pushed = pushed_with(&[7, 9, 11]);
    let node = serving(&pushed.objects, true);
    let core = &node.engine().core;
    let id = crate::testing::sandbox();
    let chain = |from| Arc::new(running_chain(id, &pushed.served, from).unwrap());
    let (whole, above) = (chain(0), chain(1));
    assert_eq!(above.head, whole.head, "every bitmap is read");
    assert_eq!(above.data, whole.data[..2]);
    let base = whole.data[2].name;

    let keys = |running: &Running<HeldChain>| -> Vec<(String, bool)> {
        derive(core, running, &Vec::new(), &[], tenant())
            .into_iter()
            .map(|(_, job)| {
                let names = job.objects.iter().any(|object| object.name == base);
                (job.key, names)
            })
            .collect()
    };
    let over_base = vec![(id, Arc::clone(&above))];
    let partial = (format!("memory-{}-from-1", pushed.chain), false);
    assert_eq!(keys(&over_base), std::slice::from_ref(&partial));
    let jobs = derive(core, &over_base, &Vec::new(), &[], tenant());
    let found = standings(core, &over_base, &Vec::new(), &[], &jobs);
    assert_eq!(found.of(&base), Standing::Ordinary);
    assert_eq!(found.of(&above.data[1].name), Standing::Kept);
    // Beside a guest that reads the whole chain, the whole chain is asked for too.
    let both = vec![(id, above), (id, whole)];
    let all = (format!("memory-{}", pushed.chain), true);
    assert_eq!(keys(&both), [partial, all]);
}

#[test]
fn a_control_process_that_starts_over_goes_on_with_the_hot_entries_of_the_last_one() {
    let mut pushed = pushed();
    let (node, _) = hydrating_with(&pushed.objects, |settings| {
        settings.hydration_hot_memory_cap_bytes = 1 << 20;
        settings.hydration_hot_disk_cap_bytes = 1 << 20;
        settings.hydration_hot_budget_bytes = 1 << 30;
    });
    let engine = node.engine();
    let (disk, _, _) = with_disk(&node, &mut pushed);
    let held = engine
        .lay_out_startup(
            artifact(),
            DistributionLevel::Hot,
            Some(&pushed.served),
            &[disk],
        )
        .unwrap()
        .of_template("base");
    engine.hold_startups(vec![held]);
    let until = Instant::now() + Duration::from_secs(10);
    while engine.core.hydration.state.lock().hot.entries().len() < 2 {
        assert!(Instant::now() < until, "the hot jobs did not fill");
        engine.hydrate();
        settled(engine);
    }
    // The pass after the last fill's end keeps what it brought in.
    engine.hydrate();
    let brought = engine.core.hydration.state.lock().hot.held_bytes();
    assert!(brought > 0);

    // What a process that starts over knows of it: the file alone.
    let forget = || {
        let mut state = engine.core.hydration.state.lock();
        state.hot = HotLedger::default();
        state.hot_kept = None;
        state.held.clear();
    };
    forget();
    engine.hydrate();
    {
        let state = engine.core.hydration.state.lock();
        assert_eq!(state.hot.entries().len(), 2);
        assert_eq!(state.hot.held_bytes(), brought);
    }
    // A file that does not read is an empty ledger.
    fs::write(engine.core.settings.data_dir.join(HOT_FILE), b"{").unwrap();
    forget();
    engine.hydrate();
    assert!(engine.core.hydration.state.lock().hot.entries().is_empty());
}

#[test]
fn the_sparse_cache_comes_down_to_its_budget_without_pressure_once_a_minute() {
    let (node, _) = hydrating_with(&BTreeMap::new(), |settings| {
        settings.sparse_cache_dir = Some(settings.data_dir.join("sparse-chunks"));
        settings.sparse_cache_max_bytes = 100 << 10;
    });
    let engine = node.engine();
    let root = engine.core.settings.sparse_cache_dir.clone().unwrap();
    let entry = |name: &str, used: u64| {
        let dir = root.join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("data"), vec![7u8; 64 << 10]).unwrap();
        let lock = fs::File::create(dir.join("lock")).unwrap();
        lock.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(used))
            .unwrap();
        dir
    };
    let (new, old) = (entry("sha256:new", 2_000), entry("sha256:old", 1_000));
    let report = engine.guard_disk();
    assert_eq!(report.sparse_evicted, 1, "{report:?}");
    assert!(new.exists() && !old.exists());
    // The next sweep is a minute away.
    let more = entry("sha256:more", 1_000);
    assert_eq!(engine.guard_disk().sparse_evicted, 0);
    assert!(more.exists());
    engine.core.hydration.state.lock().sparse_swept = None;
    assert_eq!(engine.guard_disk().sparse_evicted, 1);
    assert!(new.exists() && !more.exists());
}

#[test]
fn the_sparse_cache_s_budget_is_a_tenth_of_its_filesystem_up_to_32_gib() {
    let node = FakeNode::local();
    let dir = node.dir.path();
    let meter = node.disk.as_ref();
    let of = |max| crate::hydrated::sparse_budget(dir, max, meter);
    node.disk.set(100 << 30, 1 << 30);
    assert_eq!((of(0), of(7)), (Some(10 << 30), Some(7)));
    node.disk.set(1 << 40, 1 << 30);
    assert_eq!(of(0), Some(32 << 30));
}
