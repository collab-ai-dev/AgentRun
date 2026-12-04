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
        vec![
            format!("blobs/sha256:{}", hex(2)),
            format!("blobs/sha256:{}", hex(1))
        ]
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
fn a_delete_takes_only_the_copies_its_listing_took() {
    let listed_at = SystemTime::now() - Duration::from_secs(3600);
    let first = PhysicalCopy::mint(name(1));
    let republished = PhysicalCopy::mint(name(1));
    let other = PhysicalCopy::mint(name(2));
    let listing = OriginListing::of([
        listed(first.key(), Some(listed_at - DAY * 2)),
        // Uploaded after the condemnation listed the origin: a republication of the object.
        listed(republished.key(), Some(listed_at + Duration::from_secs(5))),
        listed(other.key(), Some(listed_at - DAY * 2)),
    ]);
    let objects = vec![format!("blobs/sha256:{}", hex(1))];
    assert_eq!(
        listing.copies_taken(&objects, listed_at, DAY),
        vec![CopyKey::Object(first)]
    );
    assert!(
        listing
            .copies_taken(&objects, listed_at, DAY * 3)
            .is_empty(),
        "a copy younger than the minimum age at the listing is never taken"
    );
    assert!(
        listing
            .copies_taken(&["blobs/sha256:none".to_owned()], listed_at, DAY)
            .is_empty()
    );
}

#[test]
fn every_aged_copy_of_a_doomed_object_is_taken() {
    let listed_at = SystemTime::now();
    let a = PhysicalCopy::mint(name(7));
    let b = PhysicalCopy::mint(name(7));
    let listing = OriginListing::of([
        listed(a.key(), Some(listed_at - DAY * 5)),
        listed(b.key(), Some(listed_at - DAY * 4)),
    ]);
    let taken = listing.copies_taken(&[format!("blobs/sha256:{}", hex(7))], listed_at, DAY);
    assert_eq!(taken.len(), 2);
    assert_eq!(listing.candidates(listed_at, DAY).len(), 1);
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
