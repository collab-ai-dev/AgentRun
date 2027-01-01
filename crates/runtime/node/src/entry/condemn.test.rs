#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::{DiskChainDocument, ObjectName};
use agentrun_identity::{ContentDigest, CopyId, ObjectDigest, OperationId};
use agentrun_node_channel::records::backing::Grant;
use agentrun_node_store::{NodeState, WriterUse};

use super::{CondemnationMode, CondemnedObject};
use crate::engine::{ObjectRead, OriginRead};
use crate::entry::owners::{Except, Gathered, object_path};
use crate::metrics::{Holder, METRICS};
use crate::subsystems::{SERVED_CLOSURE, ServedChain, ServedClosure, ServedDisk};
use crate::testing::{FakeNode, sandbox};

/// The objects among `names` a read at some copy is refused for.
fn untrusted(node: &FakeNode, names: &[&str]) -> Vec<String> {
    let refused = |name: &&&str| {
        let read = ObjectRead {
            name: (**name).to_owned(),
            copy: Some(CopyId::new_v7()),
        };
        node.engine().core.reads.admit(vec![read]).is_err()
    };
    names
        .iter()
        .filter(refused)
        .map(|name| (*name).to_owned())
        .collect()
}

fn condemned(name: &str) -> Vec<String> {
    vec![format!("blobs/{name}")]
}

fn name(bytes: &[u8]) -> String {
    ObjectName::Content(ObjectDigest::of_bytes(bytes)).to_string()
}

#[test]
fn a_condemnation_claims_what_the_node_holds_and_is_answered_again_as_recorded() {
    let node = FakeNode::new();
    let engine = node.engine();
    let data = engine.settings().data_dir.clone();
    let held = name(b"held");
    let decoded = name(b"decoded");
    let root = format!("sha256:{}", "ab".repeat(32));
    fs::create_dir_all(data.join("published/objects")).unwrap();
    fs::write(data.join("published/objects").join(&held), b"held").unwrap();
    let image = crate::entry::remote::decoded_image(&data, &decoded);
    fs::create_dir_all(image.parent().unwrap()).unwrap();
    fs::write(&image, b"decoded").unwrap();
    fs::create_dir_all(data.join("published/roots")).unwrap();
    fs::write(data.join("published/roots").join(&root), b"root").unwrap();
    let gone = name(b"gone");
    let candidates = vec![
        format!("blobs/{held}"),
        format!("blobs/{decoded}"),
        format!("roots/{root}"),
        format!("blobs/{gone}"),
        "roots/sha256:other".to_owned(),
        "blobs/../escape".to_owned(),
    ];
    let claimed = engine
        .hold_condemnation("drill", 7, CondemnationMode::Enforce, candidates.clone())
        .unwrap();
    assert_eq!(
        claimed,
        vec![
            format!("blobs/{held}"),
            format!("blobs/{decoded}"),
            format!("roots/{root}"),
        ]
    );
    // A second delivery answers what the first recorded, whatever changed since.
    fs::remove_file(data.join("published/objects").join(&held)).unwrap();
    let again = engine
        .hold_condemnation("drill", 7, CondemnationMode::Enforce, candidates)
        .unwrap();
    assert_eq!(again, claimed);
    let held_now = engine.condemnations().unwrap();
    assert_eq!(held_now.len(), 1);
    assert_eq!(held_now[0].origin, "drill");
    assert_eq!(held_now[0].mode, CondemnationMode::Enforce);
    assert_eq!((held_now[0].candidates, held_now[0].claimed), (6, 3));

    // The unclaimed candidates are untrusted; the claimed ones are not.
    let untrusted_now = untrusted(&node, &[&gone, &held]);
    assert_eq!(untrusted_now, vec![gone.clone()]);

    // A purged condemnation is forgotten, and nothing is untrusted again.
    assert!(engine.forget_condemnation("drill", 7).unwrap());
    assert!(!engine.forget_condemnation("drill", 7).unwrap());
    assert!(untrusted(&node, &[&gone]).is_empty());
}

#[test]
fn an_observed_condemnation_refuses_no_read() {
    let node = FakeNode::new();
    let engine = node.engine();
    let gone = name(b"gone");
    engine
        .hold_condemnation(
            "drill",
            1,
            CondemnationMode::Observe,
            vec![format!("blobs/{gone}")],
        )
        .unwrap();
    // The read is counted as a touch, and as no refusal. Other tests touch and refuse too: the
    // touches are read as a floor.
    let touches = METRICS.condemned_object_touches_total.value();
    assert!(untrusted(&node, &[&gone]).is_empty());
    assert!(METRICS.condemned_object_touches_total.value() > touches);
}

#[test]
fn the_condemnations_held_are_counted_once_each_and_across_a_restart() {
    let mut node = FakeNode::new();
    let held = |node: &FakeNode| node.engine().core.condemnations.load(Ordering::Acquire);
    let hold = |node: &FakeNode, id: u64, mode: CondemnationMode| {
        node.engine()
            .hold_condemnation("drill", id, mode, vec![format!("blobs/{}", name(b"gone"))])
            .unwrap();
    };
    assert_eq!(held(&node), 0);
    hold(&node, 1, CondemnationMode::DryRun);
    hold(&node, 2, CondemnationMode::Enforce);
    hold(&node, 2, CondemnationMode::Enforce);
    assert_eq!(held(&node), 2);
    // A dry run touches nothing, an enforced one refuses: both reads name one object.
    let (touches, refused) = (
        METRICS.condemned_object_touches_total.value(),
        METRICS.condemned_reads_refused_total.value(),
    );
    let gone = name(b"gone");
    assert_eq!(
        untrusted(&node, &[&gone, "sha256:other"]),
        vec![gone.clone()]
    );
    assert!(METRICS.condemned_object_touches_total.value() > touches);
    assert!(METRICS.condemned_reads_refused_total.value() > refused);
    // The node database keeps them: a restarted node still refuses.
    node.restart();
    assert_eq!(held(&node), 2);
    assert_eq!(untrusted(&node, &[&gone]), vec![gone.clone()]);
    assert!(node.engine().forget_condemnation("drill", 2).unwrap());
    assert!(!node.engine().forget_condemnation("drill", 2).unwrap());
    assert_eq!(held(&node), 0);
    assert!(untrusted(&node, &[&gone]).is_empty());
}

/// The collector tells the nodes the latest purged condemnation alone: one it gave up in the same
/// round, and one purged while the node was away, go with it. A later one, and another origin's,
/// stay.
#[test]
fn a_purged_condemnation_lets_every_earlier_one_of_its_origin_go() {
    let node = FakeNode::new();
    let engine = node.engine();
    let held = || {
        engine
            .condemnations()
            .unwrap()
            .into_iter()
            .map(|c| (c.origin, c.id))
            .collect::<Vec<_>>()
    };
    for (origin, id) in [
        ("drill", 1),
        ("drill", 2),
        ("drill", 3),
        ("drill", 4),
        ("other", 1),
    ] {
        engine
            .hold_condemnation(
                origin,
                id,
                CondemnationMode::Observe,
                vec![format!("blobs/{}", name(b"gone"))],
            )
            .unwrap();
    }
    assert!(engine.forget_condemnation("drill", 3).unwrap());
    assert_eq!(
        held(),
        vec![("drill".to_owned(), 4), ("other".to_owned(), 1)]
    );
    assert_eq!(engine.core.condemnations.load(Ordering::Acquire), 2);
}

/// The files of `remote` named by a copy key each, as a root binds them; answers each file's
/// object and copy.
fn key_files(node: &FakeNode, remote: &mut crate::RemoteCheckpoint) -> Vec<(String, CopyId)> {
    let mut keyed = Vec::new();
    for file in &mut remote.files {
        let path = node.remote.objects.lock().get(&file.digest).cloned();
        let path = path.unwrap();
        let object = name(&fs::read(&path).unwrap());
        let copy = CopyId::new_v7();
        let key = format!("objects/{object}.{copy}");
        node.remote.objects.lock().insert(key.clone(), path);
        file.digest = key;
        keyed.push((object, copy));
    }
    keyed
}

#[test]
fn a_fetch_of_a_condemned_copy_is_refused_retryably_and_the_next_start_restores() {
    let node = FakeNode::new();
    let mut keyed = node.publish_remote();
    let objects = key_files(&node, &mut keyed);
    let engine = node.engine();
    engine
        .hold_condemnation(
            "drill",
            2,
            CondemnationMode::Enforce,
            condemned(&objects[0].0),
        )
        .unwrap();
    let id = sandbox();
    let error = engine
        .create_from_remote(node.remote_request(id, &keyed), keyed.clone())
        .unwrap_err();
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
    // Once the collector purged it, the start reads the copy.
    engine.forget_condemnation("drill", 2).unwrap();
    let created = engine
        .create_from_remote(node.remote_request(id, &keyed), keyed)
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
}

#[test]
fn an_object_stored_again_is_read_at_its_new_copy_while_its_old_one_is_condemned() {
    let node = FakeNode::new();
    let mut old = node.publish_remote();
    let mut new = old.clone();
    let taken: Vec<CondemnedObject> = key_files(&node, &mut old)
        .into_iter()
        .map(|(object, copy)| CondemnedObject {
            key: format!("blobs/{object}"),
            copies: vec![copy],
        })
        .collect();
    key_files(&node, &mut new);
    let engine = node.engine();
    engine
        .hold_condemnation("drill", 1, CondemnationMode::Enforce, taken)
        .unwrap();
    let start = |remote: &crate::RemoteCheckpoint| {
        let id = sandbox();
        engine.create_from_remote(node.remote_request(id, remote), remote.clone())
    };
    assert!(start(&old).is_err());
    assert_eq!(start(&new).unwrap().sandbox.state(), NodeState::Running);
}

/// What only the devices of a run read is in no file its start fetches.
#[test]
fn a_start_is_refused_for_a_condemned_copy_only_its_devices_would_read() {
    let node = FakeNode::served();
    let (remote, disk, layer, copy) = served(&node);
    let taken = CondemnedObject {
        key: format!("blobs/{layer}"),
        copies: vec![copy],
    };
    let engine = node.engine();
    engine
        .hold_condemnation("drill", 1, CondemnationMode::Enforce, vec![taken])
        .unwrap();
    let id = sandbox();
    let request = node.remote_request(id, &remote);
    let error = engine
        .create_from_published(request, remote, vec![disk])
        .unwrap_err();
    assert!(error.to_string().contains(&layer), "{error}");
    assert!(agentrun_error::ErrorExt::is_retryable(&error));
}

/// A published checkpoint whose disk a device serves, the name of a layer of it, and that
/// layer's copy.
fn served(node: &FakeNode) -> (crate::RemoteCheckpoint, crate::RemoteDisk, String, CopyId) {
    let (mut remote, disk, _, _) = node.publish_remote_chain(false);
    let document = DiskChainDocument::decode(&disk.document).unwrap();
    let layer = document.lowers[0].name.to_string();
    let copy = CopyId::new_v7();
    remote.served = Some(ServedClosure {
        source: name(b"manifest"),
        artifact: None,
        grants: vec![Grant {
            blob: layer.clone(),
            copy,
        }],
        memory: None,
        disks: Vec::new(),
        images: Vec::new(),
        image_reads: None,
    });
    (remote, disk, layer, copy)
}

/// A sandbox that stands on a device of a published disk's chain, the directory of its
/// checkpoint, and a layer only the device reads.
fn standing(node: &FakeNode) -> (agentrun_identity::SandboxId, std::path::PathBuf, String) {
    let (remote, disk, layer, _) = served(node);
    let id = sandbox();
    let artifact = remote.artifact_id;
    let request = node.remote_request(id, &remote);
    let engine = node.engine();
    let created = engine.create_from_published(request, remote, vec![disk]);
    assert_eq!(created.unwrap().sandbox.state(), NodeState::Running);
    let record = crate::entry::create::load_checkpoint(&engine.core, &artifact).unwrap();
    (id, record.directory.into(), layer)
}

/// Gives the node something of the kind `holder` and answers the object it holds, with the read
/// that must go on where the holder is one.
fn hold_by(node: &FakeNode, holder: Holder) -> (String, Option<OriginRead>) {
    let engine = node.engine();
    let core = &engine.core;
    let chain = || {
        let (disk, _) = node.publish_chain(8 << 20, 0, false);
        let document = DiskChainDocument::decode(&disk.document).unwrap();
        (disk.document, document.lowers[0].name.to_string(), document)
    };
    let object = name(b"held");
    let kept = match holder {
        Holder::Publication => {
            // Encoded, its objects not sent: the layer below its own is another's.
            let (text, layer, _) = chain();
            let artifact = crate::entry::publish::tests::encoded_over(node, &text);
            assert!(engine.publication_status(artifact).unwrap().is_some());
            layer
        }
        Holder::Cut => {
            let (text, layer, _) = chain();
            crate::entry::rootfs_cut::tests::captured_over(node, &text);
            layer
        }
        Holder::Head => {
            let (text, layer, _) = chain();
            crate::entry::maintenance::tests::install_head(node, &text);
            layer
        }
        Holder::Run => {
            // Its checkpoint was released: the VM's own record is all that names the closure.
            let (_, checkpoint, layer) = standing(node);
            fs::remove_file(checkpoint.join(SERVED_CLOSURE)).unwrap();
            layer
        }
        Holder::Checkpoint => {
            let (id, _, layer) = standing(node);
            engine.kill(id, crate::testing::mutation()).unwrap();
            engine.run_chores();
            layer
        }
        Holder::Image => {
            let (text, layer, document) = chain();
            let data = &core.settings.data_dir;
            crate::subsystems::chain_documents::record(data, &text).unwrap();
            let assembly = document.assembly_digest();
            let image =
                crate::subsystems::chain_documents::decoded_image(data, assembly.as_bytes());
            fs::create_dir_all(image.parent().unwrap()).unwrap();
            fs::write(image, b"decoded").unwrap();
            layer
        }
        Holder::MemoryBase => crate::entry::memory_bases::tests::based(node),
        Holder::MemoryEncode => {
            // The chain that a held capture's diff lies over, which only its owed encode names.
            let parent = crate::testing::rounds_chain(node);
            crate::entry::owed_encodes::tests::owed_over(node, parent);
            crate::entry::memory_bases::tests::data_of(node, parent)
        }
        Holder::Toolkit => {
            let image = crate::entry::exports::tests::mounted_image(node).1;
            crate::entry::exports::tests::unused_for_long(node);
            image
        }
        Holder::Custody => {
            use crate::entry::custody::{CustodyPhase, CustodyRecord};
            core.journal_custody(
                OperationId::new_create(),
                CustodyPhase::Held,
                &CustodyRecord {
                    artifact: agentrun_identity::ArtifactId::new_v7(false, sandbox().tenant()),
                    manifest: ContentDigest::from_bytes([9; 32]),
                    root: ObjectDigest::from_bytes([7; 32]),
                    holder: core.import_holder(),
                    linked: vec![object_path(&ObjectName::parse(&object).unwrap())],
                    settlement: None,
                },
            )
            .unwrap();
            object
        }
        Holder::Import => {
            let imports = crate::entry::held::imports_dir(&core.settings.data_dir);
            crate::entry::held::keep_entry(
                &imports.join("m.entry"),
                ObjectDigest::from_bytes([8; 32]),
                &[ObjectDigest::of_bytes(b"held")],
            );
            object
        }
        Holder::Read => {
            let key = format!("objects/{object}.{}", CopyId::new_v7());
            let read = core.reads.admit(vec![ObjectRead::of_key(&key)]);
            return (object, Some(read.unwrap()));
        }
        Holder::DiskVersion => {
            // The version was deleted: its document is what the next upload stands on.
            let (text, layer, document) = chain();
            let root = core.shards.roots().next().unwrap().path().join("versions");
            let store = root.join(sandbox().to_string());
            fs::create_dir_all(&store).unwrap();
            let name = document.assembly_digest().to_string();
            fs::write(store.join(format!("{name}.document")), text).unwrap();
            layer
        }
        Holder::File => {
            let objects = core.publication_dir().join("objects");
            fs::create_dir_all(&objects).unwrap();
            fs::write(objects.join(&object), b"held").unwrap();
            object
        }
    };
    (kept, None)
}

#[test]
fn every_holder_s_objects_are_claimed() {
    let all = [
        Holder::Publication,
        Holder::Cut,
        Holder::Head,
        Holder::Run,
        Holder::Checkpoint,
        Holder::Image,
        Holder::MemoryBase,
        Holder::MemoryEncode,
        Holder::Toolkit,
        Holder::Custody,
        Holder::Import,
        Holder::Read,
        Holder::DiskVersion,
        Holder::File,
    ];
    // The list is the metric's: a holder added to it has a case here.
    assert_eq!(
        all.len(),
        <Holder as agentrun_metrics::LabelSet>::CARDINALITY
    );
    for holder in all {
        let node = FakeNode::served();
        let engine = node.engine();
        let (object, _read) = hold_by(&node, holder);
        // It alone holds the object.
        let path = object_path(&ObjectName::parse(&object).unwrap());
        let holders = engine.core.holders(Except::Nothing).unwrap().named;
        let naming: Vec<Holder> = holders
            .into_iter()
            .filter(|named| named.paths.contains(&path))
            .map(|named| named.holder)
            .collect();
        match holder {
            Holder::Read | Holder::File => assert!(naming.is_empty(), "{naming:?}"),
            _ => assert_eq!(naming, [holder]),
        }
        let gone = name(b"gone");
        let candidates = vec![format!("blobs/{object}"), format!("blobs/{gone}")];
        let counted = || METRICS.condemnation_claims_total.get(holder);
        let before = counted();
        let claimed = engine
            .hold_condemnation("drill", 1, CondemnationMode::Enforce, candidates)
            .unwrap();
        assert_eq!(claimed, condemned(&object), "{holder:?}");
        assert!(counted() > before, "{holder:?}");
        assert_eq!(untrusted(&node, &[&object, &gone]), [gone], "{holder:?}");
    }
}

/// The checkpoint of a running guest is released, and a restart forgets every open: what its
/// memory and its disks still read is claimed whole.
#[test]
fn a_guest_whose_checkpoint_was_released_keeps_every_object_of_its_chains() {
    let mut node = FakeNode::served();
    let (mut remote, disk, _, _) = served(&node);
    let memory = crate::testing::memory_chain(&node, true, &[7]);
    let manifest = node
        .engine()
        .core
        .chain_document(memory)
        .unwrap()
        .manifest
        .clone();
    let document = agentrun_artifact_format::MemoryChainDocument::decode(manifest.as_bytes());
    let state = document.unwrap().state.name.to_string();
    remote
        .files
        .retain(|file| file.name != crate::testing::MEMORY_FILE);
    remote.holes = vec![(crate::testing::MEMORY_FILE.to_owned(), 1 << 20)];
    remote.served.as_mut().unwrap().memory = Some(ServedChain {
        document: ObjectDigest::from_bytes(*memory.as_bytes()),
        manifest,
    });
    let layers: Vec<String> = DiskChainDocument::decode(&disk.document)
        .unwrap()
        .lowers
        .iter()
        .map(|layer| layer.name.to_string())
        .collect();
    let id = sandbox();
    let artifact = remote.artifact_id;
    let request = node.remote_request(id, &remote);
    node.engine()
        .create_from_published(request, remote, vec![disk])
        .unwrap();
    let record = crate::entry::create::load_checkpoint(&node.engine().core, &artifact).unwrap();
    fs::remove_file(std::path::Path::new(&record.directory).join(SERVED_CLOSURE)).unwrap();
    node.restart();
    let mut candidates: Vec<String> = layers.iter().map(|name| format!("blobs/{name}")).collect();
    candidates.push(format!("blobs/{state}"));
    candidates.push(format!(
        "blobs/sha256:{}",
        ContentDigest::from_bytes(*memory.as_bytes())
            .to_string()
            .trim_start_matches("sha256:")
    ));
    let claimed = node
        .engine()
        .hold_condemnation("drill", 1, CondemnationMode::Enforce, candidates.clone())
        .unwrap();
    assert_eq!(claimed, candidates);
}

#[test]
fn a_holder_that_does_not_read_ends_the_answer_and_nothing_is_held() {
    let node = FakeNode::served();
    let (_, checkpoint, layer) = standing(&node);
    let engine = node.engine();
    let hold =
        || engine.hold_condemnation("drill", 1, CondemnationMode::Enforce, condemned(&layer));
    let record = checkpoint.join(SERVED_CLOSURE);
    let whole = fs::read(&record).unwrap();
    // The record itself, and a chain document in it.
    let mut torn: ServedClosure = serde_json::from_slice(&whole).unwrap();
    torn.disks = vec![ServedDisk {
        drive: 0,
        chain: ServedChain {
            manifest: "{}".to_owned(),
            document: ObjectDigest::from_bytes([3; 32]),
        },
    }];
    for bytes in [b"{".to_vec(), serde_json::to_vec(&torn).unwrap()] {
        fs::write(&record, bytes).unwrap();
        let error = hold().unwrap_err();
        assert!(error.to_string().contains("does not read"), "{error}");
        assert!(engine.condemnations().unwrap().is_empty());
        assert!(untrusted(&node, &[&layer]).is_empty());
    }
    fs::write(&record, whole).unwrap();
    assert_eq!(hold().unwrap(), condemned(&layer));
}

/// Writes the rows that say what `holder` holds again, each with a field that `later` adds or
/// takes away: a record of a later build, which this one does not read.
fn rewrite(node: &FakeNode, holder: Holder, later: bool) {
    use agentrun_node_store::{BodyCodec, JsonBody};
    let of = |body: &JsonBody, table| {
        let mut value: serde_json::Value = body.decode(table).unwrap();
        let fields = value.as_object_mut().unwrap();
        if later {
            fields.insert("of_a_later_build".to_owned(), true.into());
        } else {
            fields.remove("of_a_later_build").unwrap();
        }
        BodyCodec::json(table, &value).unwrap()
    };
    let store = node.engine().store().node();
    let count = store
        .write(WriterUse::Metadata, |txn| {
            let mut rows = 0;
            match holder {
                Holder::Checkpoint => {
                    for mut row in txn.artifacts()? {
                        row.body = of(&row.body, "artifacts");
                        txn.put_artifact(&row)?;
                        rows += 1;
                    }
                }
                Holder::Cut => {
                    for phase in crate::entry::rootfs_cut::phase::PENDING {
                        for mut row in txn.rootfs_cuts_in(phase)? {
                            row.body = of(&row.body, "rootfs_cuts");
                            txn.put_rootfs_cut(&row)?;
                            rows += 1;
                        }
                    }
                }
                Holder::Custody => {
                    for mut row in txn.custody_page("", 10)? {
                        row.body = of(&row.body, crate::entry::custody::TABLE);
                        txn.put_custody(&row)?;
                        rows += 1;
                    }
                }
                _ => unreachable!("no row of {holder:?}"),
            }
            Ok(rows)
        })
        .unwrap();
    assert!(count > 0, "{holder:?}");
}

#[test]
fn a_row_of_a_later_build_ends_the_answer_and_stops_a_reclaim() {
    for holder in [Holder::Checkpoint, Holder::Cut, Holder::Custody] {
        let node = FakeNode::served();
        let engine = node.engine();
        let (object, _read) = hold_by(&node, holder);
        let candidates = condemned(&object);
        let hold =
            || engine.hold_condemnation("drill", 1, CondemnationMode::Enforce, candidates.clone());
        rewrite(&node, holder, true);
        let error = hold().unwrap_err();
        assert!(
            error.to_string().contains("does not read"),
            "{holder:?}: {error}"
        );
        assert!(engine.condemnations().unwrap().is_empty(), "{holder:?}");
        assert!(untrusted(&node, &[&object]).is_empty(), "{holder:?}");
        let gathered = engine.core.gather_owners(Except::Nothing).unwrap();
        assert!(matches!(gathered, Gathered::Waits(_)), "{holder:?}");
        rewrite(&node, holder, false);
        assert_eq!(hold().unwrap(), candidates, "{holder:?}");
    }
}

#[test]
fn a_decision_taken_without_the_node_is_claimed_by_nothing_it_holds() {
    let node = FakeNode::served();
    let (_, _, layer) = standing(&node);
    let engine = node.engine();
    engine
        .hold_decision("drill", 4, CondemnationMode::Enforce, condemned(&layer))
        .unwrap();
    assert_eq!(untrusted(&node, &[&layer]), std::slice::from_ref(&layer));
    // One the node had answered stays as it answered it.
    engine
        .hold_condemnation("drill", 5, CondemnationMode::Enforce, condemned(&layer))
        .unwrap();
    engine
        .hold_decision("drill", 5, CondemnationMode::Enforce, condemned(&layer))
        .unwrap();
    assert_eq!(engine.condemnations().unwrap()[1].claimed, 1);
}

/// A row whose record does not read says nothing of what was taken.
#[test]
fn a_held_condemnation_that_does_not_read_trusts_no_copy_until_it_is_purged() {
    let mut node = FakeNode::new();
    let row = agentrun_node_store::CondemnationRow {
        origin_id: "drill".to_owned(),
        condemnation_id: 3,
        acknowledged: true,
        body: agentrun_node_store::BodyCodec::json("condemnations", &serde_json::json!({}))
            .unwrap(),
    };
    node.engine()
        .store()
        .node()
        .write(WriterUse::Metadata, |txn| txn.put_condemnation(&row))
        .unwrap();
    node.restart();
    assert_eq!(untrusted(&node, &["sha256:any"]), ["sha256:any"]);
    assert!(node.engine().forget_condemnation("drill", 3).unwrap());
    assert!(untrusted(&node, &["sha256:any"]).is_empty());
}

/// Whether the node claims `image` of a condemnation numbered `id`.
fn claims(node: &FakeNode, id: u64, image: &str) -> bool {
    let answer =
        node.engine()
            .hold_condemnation("drill", id, CondemnationMode::Enforce, condemned(image));
    answer.unwrap() == condemned(image)
}

/// The toolkit may be deleted at any time: whoever mounts its image reads it on, here and
/// wherever the sandbox goes.
#[test]
fn a_toolkit_s_image_is_claimed_by_all_that_may_mount_it_again() {
    use crate::entry::exports::tests::{mounted_image, unused_for_long};
    let node = FakeNode::new();
    let engine = node.engine();
    let (id, image) = mounted_image(&node);
    unused_for_long(&node);
    assert!(claims(&node, 1, &image), "its running sandbox");
    let pause = crate::PauseRequest {
        mutation: crate::testing::mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    engine.pause(id, pause).unwrap();
    assert!(claims(&node, 2, &image), "its paused sandbox");
    engine.resume(id, crate::testing::mutation()).unwrap();
    let snapshot = crate::SnapshotRequest {
        mutation: crate::testing::mutation(),
        hook_timeout_ms: None,
    };
    engine.snapshot(id, snapshot).unwrap();
    engine.kill(id, crate::testing::mutation()).unwrap();
    engine.run_chores();
    assert!(engine.core.store.live_rows().is_empty());
    assert!(claims(&node, 3, &image), "a checkpoint alone");

    // A start that just found the image here has no row yet.
    let other = FakeNode::new();
    let (id, image) = mounted_image(&other);
    other.engine().kill(id, crate::testing::mutation()).unwrap();
    other.engine().run_chores();
    assert!(claims(&other, 1, &image), "used in the last hour");
    unused_for_long(&other);
    assert!(!claims(&other, 2, &image), "nobody's");
}

/// A row that does not say what it mounts is no row that mounts nothing.
#[test]
fn a_sandbox_whose_toolkits_do_not_read_keeps_the_node_from_answering() {
    let node = FakeNode::new();
    let (id, image) = crate::entry::exports::tests::mounted_image(&node);
    crate::entry::exports::tests::unused_for_long(&node);
    let core = &node.engine().core;
    let row = core.store.row_any(&id).unwrap().unwrap();
    let mut draft = row.to_draft();
    draft.record.toolkits = crate::engine::section(&"not a list").unwrap();
    core.commit(
        &OperationId::new_create(),
        agentrun_node_store::WriterUse::Step,
        id,
        Some(draft),
        &[],
        None,
    )
    .unwrap();
    let answer =
        node.engine()
            .hold_condemnation("drill", 1, CondemnationMode::Enforce, condemned(&image));
    assert!(
        matches!(answer, Err(crate::EngineError::HolderUnreadable { .. })),
        "{answer:?}"
    );
    // Nor is its image evicted.
    let evicted = node
        .engine()
        .evict_toolkits(&[], crate::pushed_tools::KEEP_UNNAMED);
    assert_eq!(evicted.files, 0);
}
