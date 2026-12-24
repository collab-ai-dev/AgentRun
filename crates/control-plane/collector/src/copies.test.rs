use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use agentrun_identity::{CopyId, ObjectDigest};
use agentrun_origin::{CopyKey, ListedObject, ObjectName, PhysicalCopy, RootCopy};

use super::*;

const DAY: Duration = Duration::from_secs(86_400);

fn name(n: u8) -> ObjectName {
    ObjectName::parse(&format!("sha256:{}", hex(n))).unwrap()
}

fn hex(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

fn listed(key: String, uploaded: Option<SystemTime>) -> ListedObject {
    ListedObject {
        key,
        size: 1,
        etag: None,
        last_modified: uploaded,
    }
}

fn condemned(n: u8, copies: &[PhysicalCopy]) -> CondemnedObject {
    let copies = copies.iter().map(|c| c.copy.to_string()).collect();
    CondemnedObject::new(format!("blobs/sha256:{}", hex(n)), copies)
}

fn decided(candidates: Vec<CondemnedObject>, doomed: &[&str]) -> Condemnation {
    serde_json::from_value(serde_json::json!({
        "origin_id": "o1", "condemnation_id": 4, "fence": 2, "holder": "c1", "mode": "enforce",
        "state": "decided", "listed_at": 1000, "deleted_before": 1000,
        "candidates": candidates, "candidate_count": candidates.len(),
        "doomed": doomed, "doomed_count": doomed.len(), "acknowledged": [], "artifacts": [],
        "deleted": false, "created_at": 1000, "decided_at": 1000, "purged_at": null
    }))
    .unwrap()
}

#[test]
fn an_object_copy_is_keyed_by_its_blob_and_a_root_by_its_digest() {
    let copy = PhysicalCopy::mint(name(1));
    assert_eq!(
        object_key(&CopyKey::Object(copy)),
        format!("blobs/sha256:{}", hex(1))
    );
    let root = RootCopy {
        root: ObjectDigest::parse(&format!("sha256:{}", hex(2))).unwrap(),
        copy: CopyId::new_v7(),
    };
    assert_eq!(
        object_key(&CopyKey::Root(root)),
        format!("roots/sha256:{}", hex(2))
    );
}

#[test]
fn only_aged_copies_make_candidates_oldest_first() {
    let now = SystemTime::now();
    let old = PhysicalCopy::mint(name(1));
    let older = PhysicalCopy::mint(name(2));
    let young = PhysicalCopy::mint(name(3));
    let listing = OriginListing::of([
        listed(old.key(), Some(now - DAY * 2)),
        listed(older.key(), Some(now - DAY * 3)),
        listed(young.key(), Some(now - Duration::from_secs(60))),
    ]);
    assert_eq!(listing.copies(), 3);
    assert_eq!(
        listing.candidates(now, DAY),
        vec![condemned(2, &[older]), condemned(1, &[old])]
    );
    assert!(listing.candidates(now, DAY * 10).is_empty());
}

#[test]
fn a_key_no_upload_writes_or_an_unknown_age_is_never_a_candidate() {
    let now = SystemTime::now();
    let undated = PhysicalCopy::mint(name(1));
    let listing = OriginListing::of([
        listed("objects/not-a-copy".to_owned(), Some(now - DAY * 9)),
        listed("roots/sha256:zz.1".to_owned(), Some(now - DAY * 9)),
        listed(undated.key(), None),
    ]);
    assert_eq!(listing.copies(), 0);
    assert_eq!(listing.skipped(), 3);
    assert!(listing.candidates(now, Duration::ZERO).is_empty());
}

#[test]
fn a_candidate_names_the_copies_old_enough_and_no_younger_one() {
    let listed_at = SystemTime::now() - Duration::from_secs(3600);
    let first = PhysicalCopy::mint(name(1));
    let second = PhysicalCopy::mint(name(1));
    let republished = PhysicalCopy::mint(name(1));
    let listing = OriginListing::of([
        listed(second.key(), Some(listed_at - DAY * 2)),
        // Uploaded after the condemnation listed the origin: a republication of the object.
        listed(republished.key(), Some(listed_at + Duration::from_secs(5))),
        listed(first.key(), Some(listed_at - DAY * 4)),
    ]);
    assert_eq!(
        listing.candidates(listed_at, DAY),
        vec![condemned(1, &[first, second])]
    );
    assert_eq!(
        listing.candidates(listed_at, DAY * 3),
        vec![condemned(1, &[first])],
        "a copy younger than the minimum age at the listing is never named"
    );
}

#[test]
fn a_candidate_names_its_oldest_copies_up_to_the_bound() {
    let listed_at = SystemTime::now();
    let minted: Vec<PhysicalCopy> = (0..COPIES_MAX + 3)
        .map(|_| PhysicalCopy::mint(name(7)))
        .collect();
    let listing = OriginListing::of(minted.iter().enumerate().map(|(i, copy)| {
        let age = DAY * 9 - Duration::from_secs(i as u64);
        listed(copy.key(), Some(listed_at - age))
    }));
    assert_eq!(
        listing.candidates(listed_at, DAY),
        vec![condemned(7, &minted[..COPIES_MAX])]
    );
}

#[test]
fn a_delete_takes_the_copies_the_condemnation_names_and_no_other() {
    let doomed = [PhysicalCopy::mint(name(1)), PhysicalCopy::mint(name(1))];
    let claimed = PhysicalCopy::mint(name(2));
    let root = RootCopy {
        root: ObjectDigest::parse(&format!("sha256:{}", hex(3))).unwrap(),
        copy: CopyId::new_v7(),
    };
    let root_key = format!("roots/sha256:{}", hex(3));
    let blob = format!("blobs/sha256:{}", hex(1));
    let candidates = vec![
        condemned(1, &doomed),
        condemned(2, &[claimed]),
        CondemnedObject::new(root_key.clone(), vec![root.copy.to_string()]),
    ];
    let c = decided(candidates, &[&blob, &root_key]);
    let mut all: Vec<CopyKey> = doomed.map(CopyKey::Object).to_vec();
    all.push(CopyKey::Root(root));
    all.sort();
    assert_eq!(condemned_copies(&c, &BTreeSet::new()), all);
    // An object a node admitted since the decision claims stays.
    assert_eq!(
        condemned_copies(&c, &BTreeSet::from([blob])),
        vec![CopyKey::Root(root)]
    );
}

#[test]
fn a_minimum_age_before_the_epoch_takes_nothing() {
    let listing = OriginListing::of([listed(
        PhysicalCopy::mint(name(1)).key(),
        Some(SystemTime::UNIX_EPOCH),
    )]);
    assert!(
        listing
            .candidates(SystemTime::UNIX_EPOCH, Duration::from_secs(1))
            .is_empty()
    );
}
