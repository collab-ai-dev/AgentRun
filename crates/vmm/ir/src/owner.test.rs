use super::*;

fn key() -> OwnerKey {
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = i as u8;
    }
    OwnerKey::from_bytes(bytes)
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

#[test]
fn a_signed_claim_verifies_and_names_its_run() {
    let tenant = Some(sandbox().tenant());
    let claim = OwnerClaim::sign(&key(), sandbox(), tenant, 5, [0xaa; 32]);
    claim.verify(&key()).unwrap();
    assert!(claim.names_run(sandbox(), tenant, 5));
    assert!(
        !claim.names_run(sandbox(), tenant, 4),
        "a lost tail is not adopted"
    );
}

#[test]
fn another_key_or_a_changed_field_refuses() {
    let claim = OwnerClaim::sign(&key(), sandbox(), None, 5, [0xaa; 32]);
    assert!(claim.verify(&OwnerKey::from_bytes([9; 32])).is_err());
    let mut forged = claim.clone();
    forged.tenant = Some(sandbox().tenant());
    assert!(forged.verify(&key()).is_err());
    let mut upper = claim.clone();
    upper.signature = upper.signature.to_uppercase();
    assert!(upper.verify(&key()).is_err());
    let mut version = claim;
    version.version = 2;
    assert!(version.verify(&key()).is_err());
}

#[test]
fn the_key_never_prints() {
    assert_eq!(format!("{:?}", key()), "OwnerKey(..)");
}
