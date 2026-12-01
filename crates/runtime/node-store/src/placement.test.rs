use agentrun_identity::{NodeTag, SandboxId, TenantId};

use super::{fnv1a_64, shard_of, shard_of_text};

#[test]
fn fnv1a_64_matches_its_reference_values() {
    // The published FNV-1a 64 test values.
    assert_eq!(fnv1a_64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a_64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a_64(b"foobar"), 0x8594_4171_f739_67e8);
}

#[test]
fn a_sandbox_lands_on_the_shard_of_its_text() {
    let tenant = TenantId::from_value(42).unwrap();
    let tag = NodeTag::from_value(7).unwrap();
    let mut seen = [0usize; 8];
    for id in 0..512u128 {
        let sandbox = SandboxId::new(tenant, id * 7_919, tag);
        let shard = shard_of(&sandbox, 8);
        assert_eq!(shard, shard_of_text(&sandbox.to_string(), 8));
        assert_eq!(
            shard,
            (fnv1a_64(sandbox.to_string().as_bytes()) % 8) as usize
        );
        seen[shard] += 1;
    }
    assert!(seen.iter().all(|count| *count > 0), "{seen:?}");
    assert_eq!(shard_of_text("anything", 1), 0);
    assert_eq!(shard_of_text("anything", 0), 0);
}
