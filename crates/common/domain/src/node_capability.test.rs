use super::*;

#[test]
fn a_capability_has_one_name() {
    let names = [
        (
            NodeCapability::Backend("firecracker"),
            "backend.firecracker",
        ),
        (NodeCapability::GuestSystem("linux"), "guest.linux"),
        (
            NodeCapability::Guest("macos", "x86_64"),
            "guest.macos.x86_64",
        ),
        (NodeCapability::DiskCapture, "capture.disk"),
        (NodeCapability::DiskVersions, "disk.versions"),
        (NodeCapability::ToolkitBuild, "build.toolkit"),
        (NodeCapability::GuestLink("0a1b"), "guest-link.0a1b"),
    ];
    for (capability, name) in names {
        assert_eq!(capability.to_string(), name);
        assert_eq!(
            NodeCapability::is_guest_link(name),
            matches!(capability, NodeCapability::GuestLink(_))
        );
    }
}

#[test]
fn works_spread_over_the_nodes_and_only_those_of_a_lost_one_move() {
    let nodes = ["node-1", "node-2", "node-3", "node-4"];
    let chosen = |work: u32, among: &[&'static str]| {
        let work = work.to_be_bytes();
        *among
            .iter()
            .max_by_key(|node| turn_of(&work, node))
            .unwrap()
    };
    let mut counts = std::collections::BTreeMap::new();
    for work in 0..400 {
        let node = chosen(work, &nodes);
        *counts.entry(node).or_insert(0) += 1;
        let left = chosen(work, &nodes[1..]);
        assert!(node == "node-1" || node == left, "{work} moved");
    }
    assert!(
        counts.len() == 4 && counts.values().all(|n| *n > 50),
        "{counts:?}"
    );
}
