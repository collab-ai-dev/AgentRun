use agentrun_error::{ErrorExt, PublicCode, StatusCode};

use super::*;
use crate::PolicyError;

fn document(json: &str) -> PolicyDocument {
    PolicyDocument::from_json(json.as_bytes()).unwrap()
}

fn sample() -> PolicyDocument {
    document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "domains": ["a.example", "*.b.example"],
             "ports": [{"first": 443, "last": 443}]},
            {"transport": "udp", "cidrs": ["2001:db8::/32", "192.0.2.0/24"]}
        ]}, "deny": [{"transport": "any", "cidrs": ["10.0.0.0/8"]}], "audit": "full"}"#,
    )
}

#[test]
fn the_header_names_the_format() {
    assert_eq!(
        hex::encode(HEADER),
        "6167656e7472756e2d6e6574776f726b2d706f6c6963790002"
    );
}

#[test]
fn the_empty_none_policy_encodes_its_header_tags_and_counts() {
    let none = document(r#"{"allow": {"mode": "none"}, "deny": []}"#);
    let mut expected = HEADER.to_vec();
    expected.extend_from_slice(&[1, 0, 0, 0, 0, 0]);
    assert_eq!(none.canonical_bytes().as_bytes(), expected);
}

#[test]
fn canonical_bytes_decode_to_their_document() {
    let original = sample();
    let bytes = original.canonical_bytes();
    let decoded = CanonicalPolicy::from_canonical_bytes(bytes.as_bytes()).unwrap();
    assert_eq!(decoded.document(), &original);
    assert_eq!(decoded.digest(), &bytes.digest());
    assert_eq!(decoded.canonical_bytes(), bytes);
    assert_eq!(CanonicalPolicy::new(original.clone()), decoded);
}

fn decode_error(bytes: &[u8]) -> PolicyError {
    CanonicalPolicy::from_canonical_bytes(bytes).unwrap_err()
}

#[test]
fn malformed_bytes_are_refused() {
    let good = sample().canonical_bytes().into_bytes();

    let mut truncated = good.clone();
    truncated.pop();
    assert!(matches!(
        decode_error(&truncated),
        PolicyError::MalformedBytes { .. }
    ));

    let mut trailing = good.clone();
    trailing.push(0);
    assert!(matches!(
        decode_error(&trailing),
        PolicyError::MalformedBytes { .. }
    ));

    let mut header = good.clone();
    header[24] = 1;
    assert!(matches!(
        decode_error(&header),
        PolicyError::MalformedBytes { .. }
    ));

    let mut allow = good.clone();
    allow[HEADER.len()] = 3;
    assert!(matches!(
        decode_error(&allow),
        PolicyError::MalformedBytes { .. }
    ));

    let mut audit = good.clone();
    let last = audit.len() - 1;
    audit[last] = 3;
    assert!(matches!(
        decode_error(&audit),
        PolicyError::MalformedBytes { .. }
    ));

    let mut count = good;
    count[HEADER.len() + 1..HEADER.len() + 5].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(matches!(
        decode_error(&count),
        PolicyError::MalformedBytes { .. }
    ));

    assert!(matches!(
        decode_error(&[]),
        PolicyError::MalformedBytes { .. }
    ));
}

/// Encodes a document of one deny rule `any` with the given CIDR entry bytes, unnormalized.
fn deny_cidrs(entries: &[&[u8]]) -> Vec<u8> {
    let mut out = HEADER.to_vec();
    out.push(0); // unrestricted
    out.extend_from_slice(&1u32.to_be_bytes());
    out.push(0); // any
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for entry in entries {
        out.extend_from_slice(entry);
    }
    out.extend_from_slice(&0u32.to_be_bytes());
    out.push(0); // audit none
    out
}

#[test]
fn only_the_normalized_encoding_is_accepted() {
    let normalized = deny_cidrs(&[&[4, 10, 0, 0, 0, 8]]);
    assert!(CanonicalPolicy::from_canonical_bytes(&normalized).is_ok());

    // Host bits set.
    let host_bits = deny_cidrs(&[&[4, 10, 0, 0, 1, 8]]);
    assert!(matches!(
        decode_error(&host_bits),
        PolicyError::NotCanonical { .. }
    ));

    // Two adjacent networks that aggregate.
    let unmerged = deny_cidrs(&[&[4, 10, 0, 0, 0, 9], &[4, 10, 128, 0, 0, 9]]);
    assert!(matches!(
        decode_error(&unmerged),
        PolicyError::NotCanonical { .. }
    ));

    // An IPv4-mapped network.
    let mut mapped = vec![6];
    mapped.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 10, 0, 0, 0]);
    mapped.push(104);
    let mapped = deny_cidrs(&[&mapped]);
    assert!(matches!(
        decode_error(&mapped),
        PolicyError::NotCanonical { .. }
    ));

    // A prefix longer than the family's width.
    let long = deny_cidrs(&[&[4, 10, 0, 0, 0, 33]]);
    assert!(matches!(
        decode_error(&long),
        PolicyError::MalformedBytes { .. }
    ));

    // An unknown family.
    let family = deny_cidrs(&[&[5, 10, 0, 0, 0, 8]]);
    assert!(matches!(
        decode_error(&family),
        PolicyError::MalformedBytes { .. }
    ));
}

#[test]
fn rules_out_of_order_are_not_canonical() {
    let mut out = HEADER.to_vec();
    out.push(0);
    out.extend_from_slice(&2u32.to_be_bytes());
    for transport in [2u8, 1u8] {
        out.push(transport);
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&1u32.to_be_bytes());
        out.extend_from_slice(&[4, 10, 0, 0, 0, 8]);
        out.extend_from_slice(&0u32.to_be_bytes());
    }
    out.push(0);
    assert!(matches!(
        decode_error(&out),
        PolicyError::NotCanonical { .. }
    ));
}

#[test]
fn a_name_not_in_normal_form_is_not_canonical() {
    let mut out = HEADER.to_vec();
    out.push(0);
    out.extend_from_slice(&1u32.to_be_bytes());
    out.push(0);
    out.extend_from_slice(&1u32.to_be_bytes());
    out.push(0);
    out.extend_from_slice(&11u32.to_be_bytes());
    out.extend_from_slice(b"Example.com");
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.push(0);
    assert!(matches!(
        decode_error(&out),
        PolicyError::NotCanonical { .. }
    ));

    let lower: Vec<u8> = out.iter().map(|byte| byte.to_ascii_lowercase()).collect();
    assert!(CanonicalPolicy::from_canonical_bytes(&lower).is_ok());
}

#[test]
fn decoding_faults_are_internal() {
    let error = decode_error(&[1, 2, 3]);
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::Internal.answer())
    );
}

#[test]
fn a_digest_is_sha256_text() {
    let digest = PolicyDigest::of(b"");
    assert_eq!(
        digest.to_string(),
        "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(digest.to_string().parse::<PolicyDigest>().unwrap(), digest);
    for text in [
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "sha256:E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855",
        "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b85",
        "sha256:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b8555",
        "sha256:g3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        "sha512:e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    ] {
        assert!(PolicyDigest::parse(text).is_err(), "{text}");
    }
    let json = serde_json::to_string(&digest).unwrap();
    assert_eq!(serde_json::from_str::<PolicyDigest>(&json).unwrap(), digest);
}

#[test]
fn the_checked_decode_compares_the_digest_first() {
    let bytes = sample().canonical_bytes();
    let other = PolicyDigest::of(b"other");
    assert!(matches!(
        CanonicalPolicy::from_canonical_bytes_checked(bytes.as_bytes(), &other),
        Err(PolicyError::DigestMismatch { .. })
    ));
    let checked =
        CanonicalPolicy::from_canonical_bytes_checked(bytes.as_bytes(), &bytes.digest()).unwrap();
    assert_eq!(checked.document(), &sample());
}

#[test]
fn equal_meaning_gives_equal_bytes() {
    let one = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "udp", "cidrs": ["192.0.2.0/25", "192.0.2.128/25"]},
            {"transport": "tcp", "domains": ["B.example", "a.example."]}
        ]}, "deny": []}"#,
    );
    let other = document(
        r#"{"allow": {"mode": "rules", "rules": [
            {"transport": "tcp", "domains": ["a.example", "b.example", "a.example"]},
            {"transport": "udp", "cidrs": ["192.0.2.0/24"]},
            {"transport": "udp", "cidrs": ["192.0.2.9/24"]}
        ]}, "deny": [], "audit": "none"}"#,
    );
    assert_eq!(one.canonical_bytes(), other.canonical_bytes());
    assert_eq!(one.digest(), other.digest());
}
