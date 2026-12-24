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
