use proptest::prelude::*;

use super::*;

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(FNV_OFFSET, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(FNV_PRIME)
    })
}

#[test]
fn a_part_is_fnv_1a_with_a_separator() {
    // FNV-1a of "a" is a published value.
    assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    let mut with_separator = b"a".to_vec();
    with_separator.push(0xff);
    assert_eq!(Hash64::new().part(b"a").0, fnv1a(&with_separator));
    // Parts are framed: ["ab"] and ["a", "b"] differ.
    assert_ne!(
        Hash64::new().part(b"ab").finish(),
        Hash64::new().part(b"a").part(b"b").finish()
    );
}

#[test]
fn entry_hashes_follow_their_parts() {
    let base = tenant_entry_hash("aaaaaaaa", [("memory", 5), ("vcpu", 2)]);
    assert_eq!(
        base,
        tenant_entry_hash("aaaaaaaa", [("memory", 5), ("vcpu", 2)])
    );
    // A zero quantity is not held.
    assert_eq!(
        base,
        tenant_entry_hash("aaaaaaaa", [("disk", 0), ("memory", 5), ("vcpu", 2)])
    );
    assert_ne!(
        base,
        tenant_entry_hash("aaaaaaaa", [("memory", 5), ("vcpu", 3)])
    );
    assert_ne!(
        base,
        tenant_entry_hash("bbbbbbbb", [("memory", 5), ("vcpu", 2)])
    );

    let holding = holding_entry_hash("aaaaaaaa/base@1", "sha256:00", 5);
    assert_ne!(
        holding,
        holding_entry_hash("aaaaaaaa/base@1", "sha256:00", 4)
    );
    assert_eq!(readiness_byte(true, false, true, false, false, false), 5);
    assert_eq!(readiness_byte(false, true, false, true, true, true), 58);

    let warm = warm_entry_hash("aaaaaaaa", "key", 1, 2, None);
    assert_ne!(warm, warm_entry_hash("aaaaaaaa", "key", 1, 2, Some(0)));
    assert_ne!(warm, warm_entry_hash("aaaaaaaa", "key", 2, 1, None));
}

#[test]
fn canonical_roster_bytes_have_their_layout() {
    let tenant = TenantId::parse("aaaaaaaa").unwrap();
    let entry = CanonicalRosterEntry {
        sandbox_key: 0x0190_f1e2_d3c4_7a5b_8c6d_7e8f_90a1_b2c3,
        tenant,
        execution: [7; 16],
        tenancy: 1,
        roster_seq: 9,
        state: 3,
        expiry_bucket: 1_767_226_200,
        birth_tag: NodeTag::parse("node0001").unwrap(),
    };
    let bytes = entry.bytes();
    assert_eq!(bytes.len(), 73);
    assert_eq!(&bytes[0..16], &entry.sandbox_key.to_be_bytes());
    assert_eq!(&bytes[16..24], &Sha256::digest(b"aaaaaaaa")[..8]);
    assert_eq!(&bytes[24..40], &[7; 16]);
    assert_eq!(&bytes[40..48], &1u64.to_le_bytes());
    assert_eq!(&bytes[48..56], &9u64.to_le_bytes());
    assert_eq!(bytes[56], 3);
    assert_eq!(&bytes[57..65], &1_767_226_200i64.to_le_bytes());
    assert_eq!(&bytes[65..73], b"node0001");
    let digest = Sha256::digest(bytes);
    let mut first = [0u8; 16];
    first.copy_from_slice(&digest[..16]);
    assert_eq!(entry.hash(), u128::from_le_bytes(first));
}

proptest! {
    #[test]
    fn a_set_digest_ignores_order_and_folds_back(hashes in proptest::collection::vec(any::<u128>(), 0..40)) {
        let mut forward = SetDigest::default();
        let mut backward = SetDigest::default();
        for hash in &hashes {
            forward.insert(*hash);
        }
        for hash in hashes.iter().rev() {
            backward.insert(*hash);
        }
        prop_assert_eq!(forward, backward);
        prop_assert_eq!(forward.count, hashes.len() as u64);
        if let Some(first) = hashes.first() {
            let mut replaced = forward;
            replaced.replace(*first, 42);
            let mut removed = forward;
            removed.remove(*first);
            removed.insert(42);
            prop_assert_eq!(replaced, removed);
        }
        for hash in &hashes {
            forward.remove(*hash);
        }
        prop_assert_eq!(forward, SetDigest::default());
    }
}
