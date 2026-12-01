use agentrun_identity::{ArtifactId, ObjectDigest};

use super::{ArtifactKind, Blob, Manifest, check_blob_name};
use crate::error::Refusal;

fn blob(name: &str, seed: &[u8]) -> Blob {
    Blob {
        name: name.to_owned(),
        digest: ObjectDigest::of_bytes(seed),
        size: 4096,
        media_type: "application/octet-stream".to_owned(),
    }
}

fn manifest(blobs: Vec<Blob>) -> Manifest {
    Manifest {
        artifact_id: ArtifactId::parse("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap(),
        kind: ArtifactKind::Snapshot,
        parent: None,
        blobs,
    }
}

#[test]
fn freezing_sorts_the_blobs_and_decoding_gives_the_same_digest() {
    let frozen = manifest(vec![blob("z", b"1"), blob("a/b", b"2")])
        .freeze()
        .unwrap();
    assert_eq!(frozen.blobs[0].name, "a/b");
    let again = Manifest::decode(frozen.bytes()).unwrap();
    assert_eq!(again.digest(), frozen.digest());
    assert_eq!(again.document(), frozen.document());
}

#[test]
fn a_repeated_name_or_digest_is_refused() {
    let names = manifest(vec![blob("a", b"1"), blob("a", b"2")]).freeze();
    assert_eq!(names.unwrap_err().refusal(), Refusal::Invalid);
    let digests = manifest(vec![blob("a", b"1"), blob("b", b"1")]).freeze();
    assert_eq!(digests.unwrap_err().refusal(), Refusal::Invalid);
}

#[test]
fn no_blob_is_refused() {
    assert!(manifest(Vec::new()).freeze().is_err());
}

#[test]
fn blob_names_follow_their_rules() {
    for good in ["a", "memory/state", "a.b/c-d_e", "..a/b.."] {
        check_blob_name(good).unwrap();
    }
    let long = "x".repeat(241);
    for bad in [
        "", "/a", "a/", "a//b", "./a", "a/../b", "a\\b", "a\u{0}b", "a\u{7f}b", "a\nb", &long,
    ] {
        assert!(check_blob_name(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_size_past_a_terabyte_is_refused() {
    let mut big = blob("a", b"1");
    big.size = (1 << 40) + 1;
    assert_eq!(
        manifest(vec![big]).freeze().unwrap_err().refusal(),
        Refusal::Size
    );
}
