use agentrun_identity::{NodeId, NodeTag, SandboxId, TenantId};

use super::*;

fn names(node: &str) -> HostNames {
    HostNames::new(NodeId::parse(node).unwrap())
}

#[test]
fn every_name_carries_the_tag_and_fits_an_interface() {
    let names = names("node-a");
    let tag = names.tag().to_string();
    assert_eq!(tag.len(), 3);
    assert!(
        tag.bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    );
    assert_eq!(names.hub(), format!("arhub-{tag}"));
    assert_eq!(names.isolated_namespace(), format!("ariso-{tag}"));
    assert_eq!(names.uplink_root().as_str(), format!("av{tag}0000000000"));
    assert_eq!(names.uplink_root().as_str().len(), IFNAME_MAX);
    assert_eq!(
        hub_of_uplink(names.uplink_root().as_str()),
        Some(names.hub())
    );
    for other in [
        "eth0",
        "av1c0000000000",
        "avA1c0000000000",
        "at1c00000000000",
    ] {
        assert_eq!(hub_of_uplink(other), None, "{other}");
    }
    assert_eq!(names.policy_table(), "ar_policy_node-a");
    assert_eq!(names.claim_table(), "ar_marks_node-a");
}

#[test]
fn the_tag_is_stable_and_differs_between_nodes() {
    assert_eq!(names("node-a").tag(), names("node-a").tag());
    let distinct: std::collections::HashSet<_> =
        (0..64).map(|i| names(&format!("node-{i}")).tag()).collect();
    assert!(distinct.len() > 50, "{}", distinct.len());
}

#[test]
fn taps_are_fifteen_bytes_and_recognized() {
    let names = names("node-a");
    let stock = names.stock_tap("stock-1");
    assert_eq!(stock.as_str().len(), IFNAME_MAX);
    assert!(names.is_tap(stock.as_str()));
    assert_ne!(stock, names.stock_tap("stock-2"));
    let sandbox = SandboxId::standalone_create(
        TenantId::parse("t0a1b2c3").unwrap(),
        NodeTag::parse("n9x8y7w6").unwrap(),
    );
    let first = names.sandbox_tap(&sandbox, 1);
    assert!(names.is_tap(first.as_str()));
    assert_ne!(first, names.sandbox_tap(&sandbox, 2));
    assert!(!names.is_tap(names.uplink_root().as_str()));
    assert!(!names.is_tap("at"));
    assert!(!other_tap_prefix(&names));
}

fn other_tap_prefix(names: &HostNames) -> bool {
    let other = HostNames::new(NodeId::parse("node-zz-other").unwrap());
    other.tag() != names.tag() && names.is_tap(other.stock_tap("s").as_str())
}

#[test]
fn an_ifname_key_is_zero_padded() {
    let name = IfName::new("hup").unwrap();
    let key = name.key();
    assert_eq!(&key[..3], b"hup");
    assert!(key[3..].iter().all(|b| *b == 0));
    assert!(IfName::new("").is_err());
    assert!(IfName::new("a/b").is_err());
    assert!(IfName::new("sixteen-bytes-xx").is_err());
}

#[test]
fn another_nodes_table_of_the_same_tag_conflicts() {
    let ours = names("node-a");
    // Find another node ID whose tag collides with ours.
    let twin = (0..200_000)
        .map(|i| format!("twin-{i}"))
        .find(|id| HubTag::of(&NodeId::parse(id).unwrap()) == ours.tag())
        .unwrap();
    for prefix in [POLICY_TABLE_PREFIX, CLAIM_TABLE_PREFIX] {
        let twin_table = format!("{prefix}{twin}");
        let tables = ["ar_policy_node-a", "unrelated", twin_table.as_str()];
        assert_eq!(ours.tag_conflict(tables), Some(twin_table.as_str()));
    }
    let tables = ["ar_policy_node-a", "ar_marks_node-a", "ar_marks_x"];
    assert_eq!(ours.tag_conflict(tables), None);
}
