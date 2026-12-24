use super::*;

#[test]
fn the_binary_form_round_trips() {
    let id = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    let bin = id.to_binary();
    assert_eq!(&bin[16..24], b"t0a1b2c3");
    assert_eq!(&bin[24..32], b"n9x8y7w6");
    assert_eq!(SandboxId::from_binary(&bin).unwrap(), id);
}

#[test]
fn a_port_and_a_sandbox_id_fit_one_dns_label() {
    let id = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    assert!(format!("65535-{id}").len() <= 63);
}

#[test]
fn a_standalone_create_carries_the_node_tag_and_a_v7_layout() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let tag = NodeTag::parse("n9x8y7w6").unwrap();
    let id = SandboxId::standalone_create(tenant, tag);
    assert_eq!(id.tag(), tag);
    assert_eq!(Uuid::from_bytes(id.id_bytes()).version(), 7);
    assert_eq!(SandboxId::parse(&id.to_string()).unwrap(), id);
}

#[test]
fn serde_refuses_another_spelling() {
    assert!(
        serde_json::from_str::<SandboxId>("\"ar1-T0A1B2C3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6\"")
            .is_err()
    );
}

#[test]
fn only_an_id_of_the_v7_layout_hints_its_time() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let tag = NodeTag::parse("n9x8y7w6").unwrap();
    let id = SandboxId::standalone_create(tenant, tag);
    assert_eq!(
        id.time_hint_ms(),
        Uuid::from_bytes(id.id_bytes()).time_hint_ms()
    );
    assert!(id.time_hint_ms().unwrap() > 1_600_000_000_000);
    let mut bytes = id.to_binary();
    bytes[6] = 0x40;
    assert_eq!(SandboxId::from_binary(&bytes).unwrap().time_hint_ms(), None);
}

#[test]
fn a_text_of_another_width_or_outside_ascii_is_refused_and_never_cut() {
    let good = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
    let refusal = |text: &str| SandboxId::parse(text).unwrap_err().refusal();
    for (text, reason) in [
        (format!("{good}0"), Refusal::InvalidLength),
        (good[..46].to_owned(), Refusal::InvalidLength),
        // One digit more in the middle, and one less.
        (good.replace("-03c", "-003c"), Refusal::InvalidLength),
        (good.replace("-03c", "-3c"), Refusal::InvalidLength),
        (good.replace("-03c", "--3c"), Refusal::InvalidCharacter),
        (good.replace("-03c", "-_3c"), Refusal::InvalidCharacter),
        (good.replace("v7-", "V7-"), Refusal::InvalidCharacter),
        (good.replace("w6", "W6"), Refusal::InvalidCharacter),
    ] {
        assert_eq!(refusal(&text), Some(reason), "{text}");
    }
    // A character of two bytes at every place, with the width kept: no cut inside it panics.
    for at in 0..good.len() - 1 {
        let text = format!("{}\u{e9}{}", &good[..at], &good[at + 2..]);
        assert_eq!(text.len(), SANDBOX_ID_LEN);
        assert!(SandboxId::parse(&text).is_err(), "{text}");
    }
}

#[test]
fn sandbox_ids_of_one_tenant_sort_by_the_time_they_were_made() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let made = |ms: u64, digest: u8, tag: &str| {
        let uuid = crate::hash::v7(ms, &[digest; 32]);
        SandboxId::from_uuid(tenant, uuid, NodeTag::parse(tag).unwrap())
    };
    // The hash of the earlier one is the largest there is, and its tag as well.
    for ms in [0, 35, 1_767_225_600_123, (1 << 48) - 3] {
        let earlier = made(ms, 0xff, "zzzzzzzz");
        let later = made(ms + 2, 0, "00000000");
        assert!(earlier < later, "{ms}");
        assert!(earlier.to_string() < later.to_string(), "{ms}");
    }
}

#[test]
fn an_attempt_has_one_id_for_a_node_and_another_for_each_other_node() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let tag = NodeTag::parse("n9x8y7w6").unwrap();
    let one = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let two = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff1").unwrap();
    let v7 = OperationId::parse("0190f1e2d3c47a5b8c6d7e8f90a1b2c3").unwrap();
    let v8 = OperationId::mutation(tenant, "sandboxes", "key");
    for operation in [v7, v8] {
        let attempt = SandboxId::create_attempt(tenant, operation, one, tag);
        assert_eq!(
            attempt,
            SandboxId::create_attempt(tenant, operation, one, tag)
        );
        let other = SandboxId::create_attempt(tenant, operation, two, tag);
        assert_ne!(attempt.id(), other.id());
        assert_eq!(attempt.tag(), tag);
        // The time, the version and the variant are the operation's.
        for id in [attempt, other] {
            let (id, operation) = (id.id_bytes(), operation.as_bytes());
            assert_eq!(id[..6], operation[..6]);
            assert_eq!(id[6] >> 4, operation[6] >> 4);
            assert_eq!(id[8] >> 6, operation[8] >> 6);
        }
    }
    let timeless = SandboxId::create_attempt(tenant, v8, one, tag);
    assert_eq!(timeless.time_hint_ms(), None);
}

#[test]
fn each_child_of_a_fork_has_its_own_id_and_the_time_the_fork_was_accepted() {
    const ACCEPTED: u64 = 1_767_225_600_123;
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let tag = NodeTag::parse("n9x8y7w6").unwrap();
    let one = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap();
    let two = InstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff1").unwrap();
    let fork = OperationId::mutation(tenant, "sandbox", "fork");
    let child = |ms, slot, instance| SandboxId::fork_child(tenant, fork, ms, slot, instance, tag);
    let ids: std::collections::BTreeSet<_> = (0..8)
        .flat_map(|slot| [child(ACCEPTED, slot, one), child(ACCEPTED, slot, two)])
        .chain([SandboxId::create_attempt(tenant, fork, one, tag)])
        .collect();
    assert_eq!(ids.len(), 17);
    let first = child(ACCEPTED, 0, one);
    assert_eq!(first, child(ACCEPTED, 0, one));
    assert_eq!(first.time_hint_ms(), Some(ACCEPTED));
    for slot in 0..8 {
        assert!(first < child(ACCEPTED + 1, slot, one));
    }
}
