use std::collections::BTreeSet;

use agentrun_identity::DiskVersionId;

use super::*;
use crate::entry::disk_versions::VersionView;
use crate::entry::disk_versions::tests::{guest_writes, take, version_reads, wait_for_compactions};
use crate::entry::version_imports::tests::{Bed, make_durable, start};
use crate::testing::{FakeNode, mutation};
use crate::versions::SendRefused;
use crate::versions::testing::Far;

const BLOCK: u64 = 4096;

fn local(node: &FakeNode, id: SandboxId) -> VersionView {
    node.engine()
        .take_disk_version(id, take(mutation()))
        .unwrap()
}

/// The layers of a recorded version.
fn layers(far: &Far, id: DiskVersionId) -> BTreeSet<String> {
    let records = far.records.lock();
    let document = records[&id].document.to_string();
    let names = records[&id].copies.keys();
    names.filter(|name| **name != document).cloned().collect()
}

fn away(far: &Far, away: bool) {
    *far.away.lock() = away.then(|| SendRefused {
        operator: false,
        reason: "away".to_owned(),
    });
}

/// A source with a durable version, then a local one, and a clone of the local one.
fn cloned() -> (Bed, VersionView, SandboxId) {
    let bed = Bed::new();
    guest_writes(&bed.source, bed.id, 3, 7);
    let durable = bed.durable();
    guest_writes(&bed.source, bed.id, 4, 8);
    let above = local(&bed.source, bed.id);
    let clone = start(&bed.source, above.id, None).unwrap();
    guest_writes(&bed.source, clone, 5, 9);
    (bed, durable, clone)
}

fn reads(far: &Far, id: DiskVersionId, expected: &[(u64, u8)]) {
    for (block, byte) in expected {
        assert_eq!(far.read_at(id, block * BLOCK, Some(1)), [*byte], "{block}");
    }
}

#[test]
fn a_clone_above_a_durable_version_sends_one_layer() {
    let (bed, durable, clone) = cloned();
    let below = layers(&bed.far, durable.id);
    let own = make_durable(&bed.source, clone);
    let first = layers(&bed.far, own.id);
    assert!(first.is_superset(&below));
    assert_eq!(first.len(), below.len() + 1);
    reads(&bed.far, own.id, &[(3, 7), (4, 8), (5, 9), (6, 0)]);

    // From then on it is a store like any other: what follows goes over its own.
    guest_writes(&bed.source, clone, 6, 10);
    let next = make_durable(&bed.source, clone);
    let second = layers(&bed.far, next.id);
    assert!(second.is_superset(&first));
    assert_eq!(second.len(), first.len() + 1);
    reads(&bed.far, next.id, &[(3, 7), (4, 8), (5, 9), (6, 10)]);
    // The source has lost nothing by it, and its next one goes over its own too.
    guest_writes(&bed.source, bed.id, 7, 11);
    let of_source = bed.durable();
    assert!(!layers(&bed.far, of_source.id).is_superset(&first));
    reads(&bed.far, of_source.id, &[(3, 7), (4, 8), (5, 0), (7, 11)]);
}

#[test]
fn the_source_may_go_once_the_clone_s_store_names_the_chain() {
    let (mut bed, durable, clone) = cloned();
    let below = layers(&bed.far, durable.id);
    away(&bed.far, true);
    let mut asked = take(mutation());
    asked.durable = true;
    let own = bed.source.engine().take_disk_version(clone, asked).unwrap();
    bed.source.engine().upload_due();
    bed.source.engine().kill(bed.id, mutation()).unwrap();
    wait_for_compactions(&bed.source);
    bed.source.engine().end_store(bed.id);
    // The node needs the layers for the clone alone now.
    let needs = bed.source.engine().core.version_paths().unwrap();
    for layer in &below {
        assert!(needs.iter().any(|path| path.contains(layer)), "{layer}");
    }
    // The process ends too: what it had found is written down.
    bed.source.restart();
    away(&bed.far, false);
    bed.source.clock.advance(300_000);
    for _ in 0..3 {
        bed.source.engine().queue_upload(clone);
        bed.source.engine().upload_due();
        bed.source.clock.advance(23_000);
    }
    assert!(layers(&bed.far, own.id).is_superset(&below));
    reads(&bed.far, own.id, &[(3, 7), (4, 8), (5, 9)]);
}

#[test]
fn a_source_that_went_before_costs_a_whole_disk_and_nothing_else() {
    let (bed, durable, clone) = cloned();
    bed.source.engine().kill(bed.id, mutation()).unwrap();
    wait_for_compactions(&bed.source);
    bed.source.engine().end_store(bed.id);
    let own = make_durable(&bed.source, clone);
    let alone = layers(&bed.far, own.id);
    assert_eq!(alone.len(), 1);
    assert!(alone.is_disjoint(&layers(&bed.far, durable.id)));
    reads(&bed.far, own.id, &[(3, 7), (4, 8), (5, 9)]);
}

#[test]
fn a_disk_that_came_from_the_origin_goes_on_over_its_chain() {
    let bed = Bed::new();
    guest_writes(&bed.source, bed.id, 3, 7);
    bed.durable();
    guest_writes(&bed.source, bed.id, 4, 8);
    let durable = bed.durable();
    let record = bed.record(&durable);
    let below = layers(&bed.far, durable.id);
    assert_eq!(below.len(), 2);

    let clone = start(&bed.here, durable.id, Some(record.clone())).unwrap();
    let fetched = bed.fetches();
    guest_writes(&bed.here, clone, 5, 9);
    let own = make_durable(&bed.here, clone);
    // The document was read once more, and no layer.
    assert_eq!(bed.fetches(), fetched + 1);
    let first = layers(&bed.far, own.id);
    assert!(first.is_superset(&below));
    assert_eq!(first.len(), 3);
    reads(&bed.far, own.id, &[(3, 7), (4, 8), (5, 9), (6, 0)]);
    assert_eq!(version_reads(&bed.here, &own, 4), 8);
    guest_writes(&bed.here, clone, 6, 10);
    let next = make_durable(&bed.here, clone);
    assert_eq!(bed.fetches(), fetched + 1);
    assert_eq!(layers(&bed.far, next.id).len(), 4);
    reads(&bed.far, next.id, &[(3, 7), (4, 8), (5, 9), (6, 10)]);

    // The document cannot be read, or the control store knows no copy of it: the disk is sent.
    let second = start(&bed.here, durable.id, Some(record.clone())).unwrap();
    bed.here.remote.objects.lock().clear();
    let whole = make_durable(&bed.here, second);
    assert_eq!(layers(&bed.far, whole.id).len(), 1);
    reads(&bed.far, whole.id, &[(3, 7), (4, 8), (5, 0)]);
    let third = start(&bed.here, durable.id, Some(record.clone())).unwrap();
    bed.far.present.lock().remove(&record.document);
    let fetched = bed.fetches();
    let whole = make_durable(&bed.here, third);
    assert_eq!(bed.fetches(), fetched);
    reads(&bed.far, whole.id, &[(3, 7), (4, 8)]);
}

/// A fold may take the file in between two looks, and an upload may have come before.
#[test]
fn a_store_goes_over_no_chain_whose_newest_file_it_has_not() {
    let (bed, _, clone) = cloned();
    local(&bed.source, clone);
    let core = &bed.source.engine().core;
    let store = core.store_of(clone).unwrap().unwrap();
    // Nothing waits.
    assert!(store.lock().first_to_go_over().unwrap().is_empty());
    let source = core.store_of(bed.id).unwrap().unwrap();
    let found = source.lock().uploaded().cloned().unwrap();
    let from = source.lock().dir().path().to_path_buf();
    let another = Uploaded {
        head: Some("gone.d1.cow".to_owned()),
        ..found.clone()
    };
    assert!(!store.lock().go_over(another, &from).unwrap());
    assert_eq!(store.lock().uploaded(), None);
    // A directory without the document leaves the store as it was.
    let empty = tempfile::tempdir().unwrap();
    let before = store.lock().dir().names().unwrap().len();
    assert!(store.lock().go_over(found.clone(), empty.path()).is_err());
    assert_eq!(store.lock().uploaded(), None);
    assert_eq!(store.lock().dir().names().unwrap().len(), before);
    assert!(store.lock().go_over(found.clone(), &from).unwrap());
    assert!(!store.lock().go_over(found, &from).unwrap());
}
