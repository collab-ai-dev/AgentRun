use agentrun_identity::{SandboxId, TenantId};

use super::MountDomain;

#[test]
fn a_domain_is_its_tenants() {
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    assert_eq!(
        MountDomain::of_sandbox(&sandbox),
        MountDomain::of_tenant(tenant)
    );
    assert_eq!(MountDomain::of_tenant(tenant).tenant(), tenant);
    assert_eq!(MountDomain::of_tenant(tenant).to_string(), "t0a1b2c3");
    let other = TenantId::parse("t0a1b2c4").unwrap();
    assert_ne!(
        MountDomain::of_tenant(other),
        MountDomain::of_tenant(tenant)
    );
}

#[test]
fn a_domain_round_trips_as_its_tenants_text() {
    let domain = MountDomain::of_tenant(TenantId::parse("t0a1b2c3").unwrap());
    let text = serde_json::to_string(&domain).unwrap();
    assert_eq!(text, "\"t0a1b2c3\"");
    assert_eq!(serde_json::from_str::<MountDomain>(&text).unwrap(), domain);
    assert!(serde_json::from_str::<MountDomain>("\"T0A1B2C3\"").is_err());
}
