use super::*;

#[test]
fn each_name_has_its_own_domain_and_inputs() {
    let a = NodeId::parse("node-a").unwrap();
    let b = NodeId::parse("node-b").unwrap();
    assert_ne!(hub_tag(&a), hub_tag(&b));
    assert_eq!(hub_tag(&a), hub_tag(&a));
    assert_ne!(stock_tap(&a, "s1"), stock_tap(&a, "s2"));
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    assert_ne!(sandbox_tap(&a, &sandbox, 1), sandbox_tap(&a, &sandbox, 2));
    assert_ne!(sandbox_tap(&a, &sandbox, 1), sandbox_tap(&b, &sandbox, 1));
}
