use std::fs;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{Compression, MAX_ROOT_BYTES};
use agentrun_origin::{DirectoryOrigin, Origin};

use super::*;
use crate::FailureClass;
use crate::encode::encode;
use crate::record::{DiskBase, DiskPlan, EncodeOrder, GrantedCopy, LocalDisk, RegisteredBase};
use crate::target::OriginTarget;
use crate::testkit::{Checkpoint, Registry, template_of};

struct Bed {
    root: tempfile::TempDir,
    checkpoint: Checkpoint,
    store: PublicationStore,
    journal: StepJournal,
    origin_dir: PathBuf,
    origin: Arc<OriginTarget>,
    registry: Registry,
    encoded: EncodedPublication,
    encode: EncodeOrder,
}

fn bed(adjust: impl FnOnce(&mut Checkpoint)) -> Bed {
    bed_named(adjust, false)
}

/// A handoff's closure: its layers are named by their content, as a peer serves them.
fn handoff_bed() -> Bed {
    bed_named(|_| {}, true)
}

fn bed_named(adjust: impl FnOnce(&mut Checkpoint), content_names: bool) -> Bed {
    bed_of(adjust, |_, _, local| local.content_names = content_names)
}

/// A publication whose disk stands on a registered template: the store holds none of its layers,
/// and its image is gone, so a read of it fails. With the template's layer.
fn registered_bed() -> (Bed, ObjectName) {
    let mut layer = None;
    let bed = bed_of(
        |_| {},
        |root, checkpoint, local| {
            let (document, name) = template_of(root, checkpoint);
            let told = GrantedCopy {
                name,
                copy: CopyId::new_v7(),
            };
            local.content_names = true;
            local.base = DiskBase::Registered(RegisteredBase {
                document: document.clone(),
                copies: vec![told],
                image: Some(checkpoint.base.clone()),
            });
            local.derived_from = Some(document);
            fs::rename(&checkpoint.base, checkpoint.base.with_extension("away")).unwrap();
            layer = Some(name);
        },
    );
    fs::rename(
        bed.checkpoint.base.with_extension("away"),
        &bed.checkpoint.base,
    )
    .unwrap();
    (bed, layer.unwrap())
}

fn bed_of(
    adjust: impl FnOnce(&mut Checkpoint),
    plan: impl FnOnce(&Path, &Checkpoint, &mut LocalDisk),
) -> Bed {
    let root = tempfile::tempdir().unwrap();
    let mut checkpoint = Checkpoint::new(root.path());
    adjust(&mut checkpoint);
    let store = PublicationStore::open(&root.path().join("published")).unwrap();
    let journal = StepJournal::open(&root.path().join("state")).unwrap();
    let origin_dir = root.path().join("origin");
    let origin = Arc::new(OriginTarget::new(Origin::Directory(
        DirectoryOrigin::new("o1", &origin_dir).unwrap(),
    )));
    let mut order = checkpoint.encode_order(Compression::Lz4);
    if let Some(DiskPlan::Local(local)) = &mut order.disk {
        plan(root.path(), &checkpoint, local);
    }
    let encoded = encode(&store, &order, "agentrun-test 1", &Stop::new()).unwrap();
    Bed {
        root,
        checkpoint,
        store,
        journal,
        origin_dir,
        origin,
        registry: Registry::default(),
        encoded,
        encode: order,
    }
}

impl Bed {
    fn root(&self) -> &Path {
        self.root.path()
    }

    fn order(&self) -> SendOrder {
        SendOrder {
            artifact_id: self.checkpoint.artifact,
            manifest_digest: self.encoded.manifest_digest,
            uploads: BTreeMap::new(),
            peers_only: false,
            granted: Vec::new(),
            repair: None,
        }
    }

    async fn send(&self, order: &SendOrder) -> std::result::Result<Sent, SendFailed> {
        let stop = Stop::new();
        let ctx = SendContext {
            store: &self.store,
            journal: &self.journal,
            origin: &self.origin,
            registry: &self.registry,
            stop: &stop,
        };
        send(&ctx, order).await
    }

    fn origin_holds(&self, key: &str) -> Option<u64> {
        fs::metadata(self.origin_dir.join(key))
            .ok()
            .map(|m| m.len())
    }
}

fn set_size(checkpoint: &mut Checkpoint, name: &str, bytes: Vec<u8>) {
    fs::write(checkpoint.dir.join(name), &bytes).unwrap();
    for entry in &mut checkpoint.row.layout {
        if entry.name == name {
            entry.size = bytes.len() as u64;
        }
    }
}

#[tokio::test]
async fn every_object_goes_to_its_copy_and_the_root_last() {
    let bed = bed(|_| {});
    let sent = bed.send(&bed.order()).await.unwrap();
    assert_eq!(sent.objects.len(), bed.encoded.objects().len());
    for copy in &sent.objects {
        assert!(copy.new);
        let key = PhysicalCopy::new(copy.name, copy.copy).key();
        assert_eq!(bed.origin_holds(&key), Some(copy.size), "{key}");
    }
    let root_key = sent.location.root().key();
    let stored = fs::read(bed.origin_dir.join(&root_key)).unwrap();
    assert_eq!(root_name(&stored), sent.location.root().root);
    assert_eq!(sent.location.origin(), "o1");
    let decoded = PublicationRoot::decode(&stored).unwrap();
    let root = decoded.root();
    assert_eq!(root.artifact_id, bed.checkpoint.artifact);
    assert_eq!(root.manifest_digest(), bed.encoded.manifest_digest);
    for copy in &sent.objects {
        assert_eq!(root.copy_of(&copy.name), Some(copy.copy));
    }
    // The bundle carries what a restore reads first, in order, each the object's own bytes.
    let order: Vec<ObjectName> = root.bundle.iter().map(|o| o.name).collect();
    assert_eq!(
        order[0],
        bed.encoded.rootfs_chain.as_ref().unwrap().document.name
    );
    assert_eq!(
        order[1],
        bed.encoded.memory_chain.as_ref().unwrap().document.name
    );
    assert_eq!(order[2], bed.encoded.manifest_object);
    for (object, bytes) in decoded.carried() {
        assert_eq!(
            bytes,
            fs::read(bed.store.object_path(&object.name)).unwrap()
        );
    }
    let total: u64 = sent.objects.iter().map(|c| c.size).sum::<u64>() + stored.len() as u64;
    assert_eq!(sent.sent_bytes + sent.present_bytes, total);
}

impl Bed {
    /// The keys of every copy of `name` the origin holds.
    fn copies_of(&self, name: &ObjectName) -> Vec<String> {
        let prefix = format!("{name}.");
        fs::read_dir(self.origin_dir.join("objects"))
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
                    .filter(|file| file.starts_with(&prefix))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The root the send stored, as the origin holds it.
    fn stored_root(&self, sent: &Sent) -> Vec<u8> {
        fs::read(self.origin_dir.join(sent.location.root().key())).unwrap()
    }
}

#[tokio::test]
async fn a_present_copy_is_reused_and_not_stored_again() {
    let bed = bed(|_| {});
    let blob = bed.encoded.blobs[0].name;
    let present = CopyId::new_v7();
    bed.registry.insert(blob, present);
    let sent = bed.send(&bed.order()).await.unwrap();
    let copy = sent.objects.iter().find(|c| c.name == blob).unwrap();
    assert_eq!(copy.copy, present);
    assert!(!copy.new);
    assert_eq!(
        bed.copies_of(&blob),
        Vec::<String>::new(),
        "the send uploads no copy of an object the cell names present"
    );
    assert!(sent.present_bytes >= copy.size);
    let stored = bed.stored_root(&sent);
    let decoded = PublicationRoot::decode(&stored).unwrap();
    assert_eq!(
        decoded.root().copy_of(&blob),
        Some(present),
        "the root binds the present copy"
    );
    for other in sent.objects.iter().filter(|c| c.name != blob) {
        assert!(other.new);
        assert_eq!(decoded.root().copy_of(&other.name), Some(other.copy));
    }
}

#[tokio::test]
async fn a_lookup_the_cell_does_not_answer_stores_every_object_as_a_new_copy() {
    let bed = bed(|_| {});
    let blob = bed.encoded.blobs[0].name;
    bed.registry.insert(blob, CopyId::new_v7());
    bed.registry
        .unreachable
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let failed_before = METRICS.present_lookups_failed_total.value();
    let sent = bed.send(&bed.order()).await.unwrap();
    assert!(METRICS.present_lookups_failed_total.value() > failed_before);
    for copy in &sent.objects {
        assert!(copy.new, "{} goes to a new copy", copy.name);
        let key = PhysicalCopy::new(copy.name, copy.copy).key();
        assert_eq!(bed.origin_holds(&key), Some(copy.size), "{key}");
    }
    let stored = bed.stored_root(&sent);
    let decoded = PublicationRoot::decode(&stored).unwrap();
    for copy in &sent.objects {
        assert_eq!(decoded.root().copy_of(&copy.name), Some(copy.copy));
    }
}

#[tokio::test]
async fn the_stored_root_is_kept_where_the_node_s_peers_read_it_until_the_release() {
    let bed = bed(|_| {});
    let sent = bed.send(&bed.order()).await.unwrap();
    let root = sent.location.root().root;
    let stored = fs::read(bed.origin_dir.join(sent.location.root().key())).unwrap();
    assert_eq!(bed.store.kept_root(&bed.checkpoint.artifact), Some(root));
    assert_eq!(fs::read(bed.store.root_path(&root)).unwrap(), stored);
    // A send again keeps the same root once.
    let again = bed.send(&bed.order()).await.unwrap();
    assert_eq!(again.location.root().root, root);
    assert_eq!(fs::read_dir(bed.store.roots()).unwrap().count(), 1);
    bed.store.release(&bed.checkpoint.artifact).unwrap();
    assert!(!bed.store.root_path(&root).exists());
    assert_eq!(bed.store.kept_root(&bed.checkpoint.artifact), None);
}

#[tokio::test]
async fn a_resumed_send_replaces_a_reused_copy_condemned_since() {
    let bed = bed(|_| {});
    let blob = bed.encoded.blobs[0].name;
    bed.registry.insert(blob, CopyId::new_v7());
    let first = bed.send(&bed.order()).await.unwrap();
    bed.registry.condemn(&blob);
    let second = bed.send(&bed.order()).await.unwrap();
    let copy = second.objects.iter().find(|c| c.name == blob).unwrap();
    assert!(copy.new);
    assert_eq!(
        bed.origin_holds(&PhysicalCopy::new(blob, copy.copy).key()),
        Some(copy.size)
    );
    // Every other copy is the one the first attempt chose.
    for (a, b) in first.objects.iter().zip(&second.objects) {
        if a.name != blob {
            assert_eq!(a, b);
        }
    }
}

/// The commit of a sent root found copies a condemnation took: the send plans again from what it
/// had stored, and asked again it answers the same root.
#[tokio::test]
async fn a_refused_commit_stores_a_new_copy_of_each_object_named_and_of_the_root() {
    let bed = bed(|_| {});
    let (taken, reused) = (bed.encoded.blobs[0].name, bed.encoded.manifest_object);
    let (old, kept) = (CopyId::new_v7(), CopyId::new_v7());
    bed.registry.insert(taken, old);
    bed.registry.insert(reused, kept);
    let first = bed.send(&bed.order()).await.unwrap();
    // The control process recorded the outcome: the remote process forgot the plan.
    bed.journal.forget_plan(&bed.checkpoint.artifact).unwrap();
    // The cell still names the copy present where its answer is an older one's.
    let mut order = bed.order();
    order.repair = Some(CopyRepair {
        location: first.location.to_string(),
        copies: first.objects.clone(),
        stale: vec![taken],
    });
    let second = bed.send(&order).await.unwrap();
    assert_ne!(second.location.root().copy, first.location.root().copy);
    for (before, after) in first.objects.iter().zip(&second.objects) {
        if before.name == taken {
            assert!(after.new && after.copy != old);
            let key = PhysicalCopy::new(taken, after.copy).key();
            assert_eq!(bed.origin_holds(&key), Some(after.size));
        } else {
            assert_eq!(before, after, "it stays where it is");
            // One this publication stored went up once.
            assert_eq!(bed.copies_of(&before.name).len(), usize::from(before.new));
        }
    }
    let stored = bed.stored_root(&second);
    let root = PublicationRoot::decode(&stored).unwrap().into_root();
    for copy in &second.objects {
        assert_eq!(root.copy_of(&copy.name), Some(copy.copy));
    }
    // A lost answer: the same order again names the same copies.
    let again = bed.send(&order).await.unwrap();
    assert_eq!(again.location, second.location);
    assert_eq!(again.objects, second.objects);

    // Only the root's own copy was taken.
    order.repair = Some(CopyRepair {
        location: second.location.to_string(),
        copies: second.objects.clone(),
        stale: Vec::new(),
    });
    let third = bed.send(&order).await.unwrap();
    assert_ne!(third.location, second.location);
    assert_eq!(third.objects, second.objects);
}

#[tokio::test]
async fn a_manifest_other_than_the_encoded_one_is_refused() {
    let bed = bed(|_| {});
    let mut order = bed.order();
    order.manifest_digest = agentrun_identity::ContentDigest::of_bytes(b"another");
    let failed = bed.send(&order).await.unwrap_err();
    assert_eq!(
        failed.error.class(),
        FailureClass::Blocked,
        "{}",
        failed.error
    );
    assert!(
        !bed.origin_dir.join("roots").exists()
            || fs::read_dir(bed.origin_dir.join("roots"))
                .unwrap()
                .next()
                .is_none()
    );
}

#[tokio::test]
async fn a_publication_the_node_no_longer_holds_is_gone() {
    let bed = bed(|_| {});
    bed.store.release(&bed.checkpoint.artifact).unwrap();
    let failed = bed.send(&bed.order()).await.unwrap_err();
    assert!(
        matches!(failed.error, PublicationError::Gone { .. }),
        "{}",
        failed.error
    );
}

#[test]
fn a_root_leaves_out_the_groups_that_do_not_fit() {
    let bed = bed(|checkpoint| set_size(checkpoint, "vmstate.bin", vec![0x5A; 5 << 20]));
    let plan = SendPlan {
        manifest_digest: bed.encoded.manifest_digest,
        root_copy: CopyId::new_v7(),
        copies: bed
            .encoded
            .objects()
            .iter()
            .map(|o| SentCopy {
                name: o.name,
                copy: CopyId::new_v7(),
                size: o.size,
                new: true,
            })
            .collect(),
    };
    let stored = build_root(&bed.store, &bed.encoded, &plan).unwrap();
    assert!(stored.len() <= MAX_ROOT_BYTES);
    let decoded = PublicationRoot::decode(&stored).unwrap();
    let bundle: Vec<ObjectName> = decoded.root().bundle.iter().map(|o| o.name).collect();
    // The documents and the manifest fit; the closure's other files do not, and what comes after
    // them does.
    let after = &bed.encoded.memory_chain.as_ref().unwrap().bundled;
    assert!(!after.is_empty());
    assert_eq!(bundle.len(), 3 + after.len(), "{bundle:?}");
    assert_eq!(bundle[2], bed.encoded.manifest_object);
    assert_eq!(bundle[3], after[0].name);
}

#[tokio::test]
async fn an_object_with_other_bytes_than_its_name_says_is_published_nowhere() {
    // The manifest, which the root carries, and the largest object, which it does not.
    for carried in [true, false] {
        let bed = bed(|_| {});
        let objects = bed.encoded.objects();
        let by_content = objects.iter().filter(|o| o.name.content().is_some());
        let damaged = if carried {
            bed.encoded.manifest_object
        } else {
            by_content.max_by_key(|object| object.size).unwrap().name
        };
        let path = bed.store.object_path(&damaged);
        let mut bytes = fs::read(&path).unwrap();
        bytes[0] ^= 1;
        // The object is a link of a file of the closure: the damage is the store's alone.
        fs::remove_file(&path).unwrap();
        fs::write(&path, &bytes).unwrap();
        let failed = bed.send(&bed.order()).await.unwrap_err();
        assert!(
            matches!(failed.error, PublicationError::Gone { .. }),
            "{}",
            failed.error
        );
        // The next encode makes it again.
        assert!(!path.exists());
        assert_eq!(
            fs::read_dir(bed.origin_dir.join("roots")).map_or(0, Iterator::count),
            0
        );
    }
}

#[test]
fn a_root_body_above_four_mib_ends_the_publication() {
    let bed = bed(|checkpoint| {
        checkpoint.row.toolkits = Some(format!("{{\"mounts\":\"{}\"}}", "a".repeat(5 << 20)));
    });
    let plan = SendPlan {
        manifest_digest: bed.encoded.manifest_digest,
        root_copy: CopyId::new_v7(),
        copies: bed
            .encoded
            .objects()
            .iter()
            .map(|o| SentCopy {
                name: o.name,
                copy: CopyId::new_v7(),
                size: o.size,
                new: true,
            })
            .collect(),
    };
    let error = build_root(&bed.store, &bed.encoded, &plan).unwrap_err();
    assert_eq!(error.class(), FailureClass::Terminal, "{error}");
}

#[test]
fn a_handoff_keeps_its_root_for_the_peers_and_stores_nothing_in_the_origin() {
    let bed = handoff_bed();
    let order = SendOrder {
        peers_only: true,
        ..bed.order()
    };
    let (root, copies) = hold_for_peers(&bed.store, &bed.journal, &order).unwrap();
    // It names every object the export holds.
    assert_eq!(copies.iter().map(|copy| copy.name).collect::<Vec<_>>(), {
        let mut names: Vec<_> = bed.encoded.objects().iter().map(|o| o.name).collect();
        names.sort();
        names
    });
    // Nothing reached the origin: no object, no root.
    fn files(dir: &std::path::Path) -> usize {
        fs::read_dir(dir).map_or(0, |entries| {
            entries
                .flatten()
                .map(|entry| {
                    if entry.path().is_dir() {
                        files(&entry.path())
                    } else {
                        1
                    }
                })
                .sum()
        })
    }
    assert_eq!(files(&bed.origin_dir), 0, "the origin holds something");
    // The root is kept where the range provider reads roots, and names every object.
    assert_eq!(bed.store.kept_root(&bed.checkpoint.artifact), Some(root));
    let kept = fs::read(bed.store.roots().join(root.to_string())).unwrap();
    assert_eq!(root_name(&kept), root);
    let decoded = PublicationRoot::decode(&kept).unwrap();
    let decoded = decoded.root();
    assert_eq!(decoded.manifest_digest(), bed.encoded.manifest_digest);
    for object in bed.encoded.objects() {
        assert!(decoded.copy_of(&object.name).is_some(), "{}", object.name);
    }
    // Held again (a step sent again), the same root.
    assert_eq!(
        hold_for_peers(&bed.store, &bed.journal, &order).unwrap(),
        (root, copies)
    );
}

#[test]
fn a_handoff_of_a_layer_no_peer_serves_is_refused_unless_the_origin_holds_it() {
    // Its layers are named by assignment, and a peer serves an object only by its digest.
    let bed = bed(|_| {});
    let assigned: Vec<_> = bed
        .encoded
        .objects()
        .iter()
        .filter(|object| object.name.content().is_none())
        .map(|object| object.name)
        .collect();
    assert!(!assigned.is_empty());
    let order = SendOrder {
        peers_only: true,
        ..bed.order()
    };
    let error = hold_for_peers(&bed.store, &bed.journal, &order).unwrap_err();
    assert!(error.to_string().contains("no peer serves"), "{error}");
    let granted = assigned
        .iter()
        .map(|name| GrantedCopy {
            name: *name,
            copy: CopyId::new_v7(),
        })
        .collect();
    hold_for_peers(&bed.store, &bed.journal, &SendOrder { granted, ..order }).unwrap();
}

#[test]
fn a_handoffs_root_names_the_origins_copy_of_an_object_another_publication_stored() {
    let bed = handoff_bed();
    let objects = bed.encoded.objects();
    let stored = GrantedCopy {
        name: objects[0].name,
        copy: CopyId::new_v7(),
    };
    // A grant of an object the closure does not reference changes nothing.
    let other = GrantedCopy {
        name: ObjectName::Content(agentrun_identity::ObjectDigest::of_bytes(
            b"another closure's",
        )),
        copy: CopyId::new_v7(),
    };
    let order = SendOrder {
        peers_only: true,
        granted: vec![stored, other],
        ..bed.order()
    };
    let (root, copies) = hold_for_peers(&bed.store, &bed.journal, &order).unwrap();
    assert_eq!(copies.len(), objects.len());
    let kept = fs::read(bed.store.roots().join(root.to_string())).unwrap();
    let decoded = PublicationRoot::decode(&kept).unwrap();
    assert_eq!(
        decoded.root().copy_of(&stored.name),
        Some(stored.copy),
        "a target reads the object from the origin by the copy that is there"
    );
    for copy in &copies {
        assert_eq!(copy.new, copy.name != stored.name, "{}", copy.name);
    }
}

#[tokio::test]
async fn a_registered_layer_is_bound_at_the_copy_the_cell_names_and_never_read_or_sent() {
    let (bed, layer) = registered_bed();
    let present = CopyId::new_v7();
    bed.registry.insert(layer, present);
    assert_eq!(
        bed.encoded
            .objects()
            .iter()
            .filter(|object| object.name == layer)
            .count(),
        0,
        "the closure does not carry it"
    );
    let sent = bed.send(&bed.order()).await.unwrap();
    assert_eq!(bed.copies_of(&layer), Vec::<String>::new());
    let bound = sent.objects.iter().find(|copy| copy.name == layer).unwrap();
    assert_eq!((bound.copy, bound.new), (present, false));
    assert_eq!(bed.encoded.content().objects, sent.objects.len() as u64);
    // A reader finds the layer's copy by the root alone, and its document names the layer lowest.
    let stored = bed.stored_root(&sent);
    let root = PublicationRoot::decode(&stored).unwrap().into_root();
    assert_eq!(root.copy_of(&layer), Some(present));
    let chain = root.rootfs_chain.as_ref().unwrap();
    assert!(chain.objects.iter().all(|object| object.name != layer));
    let document = ObjectName::Content(agentrun_identity::ObjectDigest::from_bytes(
        *chain.document.as_bytes(),
    ));
    let document = agentrun_artifact_format::DiskChainDocument::decode(
        &fs::read(bed.store.object_path(&document)).unwrap(),
    )
    .unwrap();
    assert_eq!(document.lowers[0].name, layer);
    assert!(document.lowers.len() > 1);
}

#[tokio::test]
async fn a_send_over_a_registered_layer_waits_for_the_cells_answer() {
    let (bed, layer) = registered_bed();
    bed.registry.insert(layer, CopyId::new_v7());
    let unreachable = |to| {
        (bed.registry.unreachable).store(to, std::sync::atomic::Ordering::SeqCst);
    };
    unreachable(true);
    let failed = bed.send(&bed.order()).await.unwrap_err();
    assert_eq!(failed.error.class(), FailureClass::Retryable);
    assert!(
        matches!(failed.error, PublicationError::Unanswered { names: 1, .. }),
        "{}",
        failed.error
    );
    assert!(!bed.origin_dir.join("roots").exists());
    unreachable(false);
    bed.send(&bed.order()).await.unwrap();
}

#[tokio::test]
async fn a_registered_layer_that_no_origin_holds_has_the_closure_encoded_with_its_base() {
    let (bed, layer) = registered_bed();
    let failed = bed.send(&bed.order()).await.unwrap_err();
    let PublicationError::Unreferenced { names, .. } = &failed.error else {
        panic!("{}", failed.error);
    };
    assert_eq!(names, &[layer]);

    let mut order = bed.encode.clone();
    let Some(DiskPlan::Local(local)) = &mut order.disk else {
        panic!("no local plan");
    };
    assert!(local.carry_base());
    assert!(!local.carry_base(), "it carries its base already");
    // The same operation's earlier encode is not what this order asks for.
    let encoded = encode(&bed.store, &order, "agentrun-test 1", &Stop::new()).unwrap();
    assert_eq!(encoded.referenced(), Vec::new());
    let again = SendOrder {
        manifest_digest: encoded.manifest_digest,
        ..bed.order()
    };
    let sent = bed.send(&again).await.unwrap();
    assert!(sent.objects.iter().all(|copy| copy.new));
    let chain = encoded.rootfs_chain.as_ref().unwrap();
    assert!(chain.objects.len() > 1, "the base is a layer of its own");
}

#[tokio::test]
async fn a_layer_the_node_holds_after_all_is_stored_as_a_new_copy() {
    let (bed, layer) = registered_bed();
    let held = PublicationStore::open(&bed.root().join("registrar"))
        .unwrap()
        .object_path(&layer);
    let size = fs::metadata(&held).unwrap().len();
    bed.store.link_object(&layer, &held, size).unwrap();
    let sent = bed.send(&bed.order()).await.unwrap();
    let bound = sent.objects.iter().find(|copy| copy.name == layer).unwrap();
    assert!(bound.new);
    let key = PhysicalCopy::new(layer, bound.copy).key();
    assert_eq!(bed.origin_holds(&key), Some(size));
}

/// A commit was refused for the copy of a registered layer: the send binds another one that the
/// origin has, and never the refused one again, however long the cell names it.
#[tokio::test]
async fn a_refused_copy_of_a_registered_layer_is_replaced_by_the_cells_newer_one() {
    let (bed, layer) = registered_bed();
    let (old, newer) = (CopyId::new_v7(), CopyId::new_v7());
    bed.registry.insert(layer, old);
    let first = bed.send(&bed.order()).await.unwrap();
    let mut order = bed.order();
    order.repair = Some(CopyRepair {
        location: first.location.to_string(),
        copies: first.objects.clone(),
        stale: vec![layer],
    });
    bed.registry.insert(layer, newer);
    let second = bed.send(&order).await.unwrap();
    let bound = second
        .objects
        .iter()
        .find(|copy| copy.name == layer)
        .unwrap();
    assert_eq!((bound.copy, bound.new), (newer, false));
    // Its tenant may not name this one either: the closure is encoded again.
    order.repair = Some(CopyRepair {
        location: second.location.to_string(),
        copies: second.objects.clone(),
        stale: vec![layer],
    });
    let failed = bed.send(&order).await.unwrap_err();
    assert!(
        matches!(failed.error, PublicationError::Unreferenced { .. }),
        "{}",
        failed.error
    );
}

#[test]
fn a_handoff_over_a_registered_layer_names_its_copy_or_is_encoded_again() {
    let (bed, layer) = registered_bed();
    let order = SendOrder {
        peers_only: true,
        ..bed.order()
    };
    let error = hold_for_peers(&bed.store, &bed.journal, &order).unwrap_err();
    assert!(
        matches!(&error, PublicationError::Unreferenced { names, .. } if names == &[layer]),
        "{error}"
    );
    let granted = GrantedCopy {
        name: layer,
        copy: CopyId::new_v7(),
    };
    let order = SendOrder {
        granted: vec![granted],
        ..order
    };
    let (root, copies) = hold_for_peers(&bed.store, &bed.journal, &order).unwrap();
    let kept = fs::read(bed.store.roots().join(root.to_string())).unwrap();
    let decoded = PublicationRoot::decode(&kept).unwrap();
    assert_eq!(decoded.root().copy_of(&layer), Some(granted.copy));
    assert_eq!(copies.len() as u64, bed.encoded.content().objects);
}
