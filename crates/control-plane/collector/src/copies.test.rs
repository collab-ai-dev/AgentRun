use agentrun_origin::DirectoryOrigin;
use bytes::Bytes;

use super::*;

const DAY: Duration = Duration::from_secs(86_400);

fn name(n: u8) -> ObjectName {
    ObjectName::parse(&format!("sha256:{}", hex(n))).unwrap()
}

fn hex(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

fn listed(copy: PhysicalCopy, uploaded: Option<SystemTime>) -> ListedCopy {
    ListedCopy {
        key: copy.key(),
        copy: CopyKey::Object(copy),
        size: 3,
        uploaded,
    }
}

/// An object's copies, as a walk met them.
fn met(copies: Vec<ListedCopy>) -> ObjectCopies {
    ObjectCopies {
        object: object_key(&copies[0].copy),
        last: copies.last().unwrap().key.clone(),
        copies,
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
fn a_candidate_names_the_copies_old_enough_and_no_younger_one() {
    let listed_at = SystemTime::now() - Duration::from_secs(3600);
    let [first, second, republished, undated] = [(); 4].map(|()| PhysicalCopy::mint(name(1)));
    let object = met(vec![
        listed(first, Some(listed_at - DAY * 4)),
        listed(second, Some(listed_at - DAY * 2)),
        // Uploaded after the condemnation listed the origin: a republication of the object.
        listed(republished, Some(listed_at + Duration::from_secs(5))),
        listed(undated, None),
    ]);
    assert_eq!(
        object.candidate(listed_at, DAY),
        Some((condemned(1, &[first, second]), 6))
    );
    assert_eq!(
        object.candidate(listed_at, DAY * 3),
        Some((condemned(1, &[first]), 3)),
        "a copy younger than the minimum age at the listing is never named"
    );
    assert_eq!(object.candidate(listed_at, DAY * 10), None);
}

#[test]
fn a_minimum_age_before_the_epoch_takes_nothing() {
    let object = met(vec![listed(
        PhysicalCopy::mint(name(1)),
        Some(SystemTime::UNIX_EPOCH),
    )]);
    let age = Duration::from_secs(1);
    assert_eq!(object.candidate(SystemTime::UNIX_EPOCH, age), None);
}

/// An origin in a directory of its own that holds an empty object under each of `keys`.
async fn origin_of(keys: impl IntoIterator<Item = String>) -> (tempfile::TempDir, Origin) {
    let dir = tempfile::tempdir().unwrap();
    let origin = Origin::Directory(DirectoryOrigin::new("o1", dir.path()).unwrap());
    for key in keys {
        origin.put(&key, Bytes::new()).await.unwrap();
    }
    (dir, origin)
}

/// The objects a walk meets after the key `after`, each with the number of its copies.
async fn walked(origin: &Origin, after: Option<&str>) -> Vec<(String, usize)> {
    let mut walk = Walk::new(origin, after);
    let mut out = Vec::new();
    while let Some(object) = walk.next_object().await.unwrap() {
        out.push((object.object, object.copies.len()));
    }
    out
}

fn numbered(n: usize) -> ObjectName {
    ObjectName::parse(&format!("sha256:{n:064x}")).unwrap()
}

#[tokio::test]
async fn an_object_is_met_once_with_all_its_copies_wherever_a_page_ends() {
    // A page holds 1,000 keys: one object's copies lie on both sides of its end.
    let mut keys: Vec<String> = (0..998)
        .map(|n| PhysicalCopy::mint(numbered(n)).key())
        .collect();
    keys.extend((0..4).map(|_| PhysicalCopy::mint(numbered(998)).key()));
    keys.push(PhysicalCopy::mint(numbered(999)).key());
    let root = RootCopy {
        root: ObjectDigest::parse(&format!("sha256:{}", hex(2))).unwrap(),
        copy: CopyId::new_v7(),
    };
    keys.push(root.key());
    let (_dir, origin) = origin_of(keys.iter().cloned()).await;
    let mut expected: Vec<(String, usize)> = (0..1_000)
        .map(|n| {
            (
                format!("blobs/{}", numbered(n)),
                if n == 998 { 4 } else { 1 },
            )
        })
        .collect();
    expected.push((format!("roots/sha256:{}", hex(2)), 1));
    assert_eq!(walked(&origin, None).await, expected);
    // From after an object's last copy a walk meets the rest, and no part of that object.
    assert_eq!(walked(&origin, Some(&keys[1_001])).await, expected[999..]);
    assert_eq!(walked(&origin, Some(&keys[1_002])).await, expected[1_000..]);
    assert_eq!(walked(&origin, Some(&keys[1_003])).await, []);
}

#[tokio::test]
async fn an_object_is_met_with_its_oldest_copies_up_to_the_bound_and_passed_whole() {
    let mut copies: Vec<PhysicalCopy> = (0..COPIES_MAX + 3)
        .map(|_| PhysicalCopy::mint(name(7)))
        .collect();
    copies.sort_by_key(PhysicalCopy::key);
    let (_dir, origin) = origin_of(copies.iter().map(PhysicalCopy::key)).await;
    let mut walk = Walk::new(&origin, None);
    let object = walk.next_object().await.unwrap().unwrap();
    let met: Vec<CopyKey> = object.copies.iter().map(|copy| copy.copy).collect();
    let oldest: Vec<CopyKey> = copies[..COPIES_MAX]
        .iter()
        .copied()
        .map(CopyKey::Object)
        .collect();
    assert_eq!(met, oldest);
    assert_eq!(object.last, copies[COPIES_MAX + 2].key());
    assert_eq!(walk.next_object().await.unwrap(), None);
    assert_eq!(walk.copies(), COPIES_MAX as u64 + 3);
}

#[tokio::test]
async fn a_key_that_no_upload_writes_is_passed_and_counted() {
    let copy = PhysicalCopy::mint(name(1));
    let (_dir, origin) = origin_of([
        "objects/not-a-copy".to_owned(),
        copy.key(),
        "roots/sha256:zz.1".to_owned(),
    ])
    .await;
    let mut walk = Walk::new(&origin, None);
    let object = walk.next_object().await.unwrap().unwrap();
    assert_eq!(object.object, format!("blobs/{}", name(1)));
    assert_eq!(walk.next_object().await.unwrap(), None);
    assert_eq!((walk.copies(), walk.skipped()), (1, 2));
}

#[tokio::test]
async fn an_origin_that_does_not_list_in_the_order_of_its_keys_ends_the_walk() {
    let (_dir, origin) = origin_of([]).await;
    let mut walk = Walk::new(&origin, None);
    let page = [2, 1].map(|n| ListedObject {
        key: PhysicalCopy::mint(name(n)).key(),
        size: 1,
        etag: None,
        last_modified: None,
    });
    walk.page = page.into();
    walk.next_copy().await.unwrap();
    let error = walk.next_copy().await.unwrap_err();
    assert!(
        matches!(error, CollectorError::OutOfOrder { .. }),
        "{error}"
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
