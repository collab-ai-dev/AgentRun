//! The deploy example every drill builds its node file from parses and validates as it stands,
//! and the edits a drill makes to it (a managed node, a Cloud Hypervisor node) parse too.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_node_config::{
    Backend, Choice, GuestProfile, NodeConfiguration, PoolSettings, SnapshotMode,
};

const EXAMPLE: &str = include_str!("../../../../deploy/agentrund.example.toml");
const DENY_ALWAYS: &str = include_str!("../../../../deploy/deny.always.example");
const NATIVE_POLICY: &str = include_str!("../../../../deploy/native-policy.example.json");

/// `text` with `from` replaced once by `to`; the example must hold `from`.
fn edit(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the example holds {from:?}");
    text.replacen(from, to, 1)
}

#[test]
fn the_deploy_example_parses_and_validates_as_it_stands() {
    let c = NodeConfiguration::parse(EXAMPLE).unwrap();
    assert!(!c.node.managed);
    assert_eq!(c.node.node_id, "node-a-01");
    assert_eq!(c.node.data_dirs().len(), 2);
    assert_eq!(c.node.landlock, Choice::Auto);
    assert_eq!(c.vmm.backend, Some(Backend::Firecracker));
    assert_eq!(c.snapshot.mode, SnapshotMode::SoftDirty);
    assert_eq!(c.network.native.guest_profile, GuestProfile::DualStack);
    assert!(c.network.native.enabled);
    let tenants = c.tenants();
    assert_eq!(tenants.len(), 1);
    assert_eq!(tenants[0].id.as_str(), "accept01");
    assert!(c.template.artifacts.contains_key("acceptance"));
}

#[test]
fn the_deploy_example_states_the_node_s_default_stocks() {
    let c = NodeConfiguration::parse(EXAMPLE).unwrap();
    let defaults = PoolSettings::default();
    assert_eq!(c.pool.process.low_watermark, defaults.process.low_watermark);
    assert_eq!(
        c.pool.process.high_watermark,
        defaults.process.high_watermark
    );
    assert_eq!(c.pool.process.ready_leaves, defaults.process.ready_leaves);
    assert_eq!(c.pool.slot.low_watermark, defaults.slot.low_watermark);
    assert_eq!(c.pool.slot.high_watermark, defaults.slot.high_watermark);
    assert_eq!(
        c.pool.ublk.disk.low_watermark,
        defaults.ublk.disk.low_watermark
    );
    assert_eq!(
        c.pool.ublk.memory.low_watermark,
        defaults.ublk.memory.low_watermark
    );
}

#[test]
fn a_drill_s_managed_edit_of_the_example_parses() {
    let mut text = edit(EXAMPLE, "managed = false", "managed = true");
    for key in [
        "control_plane_url",
        "node_token_file",
        "fact_listen",
        "fact_advertise",
        "fact_transport",
        "placement_domain",
        "heartbeat_interval_secs",
        "consumer_replicas",
    ] {
        text = edit(&text, &format!("# {key} = "), &format!("{key} = "));
    }
    // A managed node's tenants and tickets come from its cell.
    text = edit(
        &text,
        "[[auth.tenants]]\nname = \"accept01\"\ntoken_file = \"/etc/agentrun/tenants/accept01.token\"\n",
        "",
    );
    text = edit(
        &text,
        "ticket_seed_file = \"/etc/agentrun/ticket.seed\"\nticket_kid = \"node-a-01-1\"\n",
        "",
    );
    let c = NodeConfiguration::parse(&text).unwrap();
    assert!(c.node.managed);
    assert!(c.tenants().is_empty());
}

#[test]
fn a_drill_s_cloud_hypervisor_edit_of_the_example_parses() {
    let mut text = edit(
        EXAMPLE,
        "[vmm]\nbackend = \"firecracker\"",
        "[vmm]\nbackend = \"cloud-hv\"",
    );
    text = edit(&text, "mode = \"soft-dirty\"", "mode = \"full\"");
    text = edit(
        &text,
        "# [vmm.cloud_hv]\n# binary",
        "[vmm.cloud_hv]\nbinary",
    );
    text = edit(
        &text,
        "# kernel = \"/opt/agentrun/kernels/vmlinux-6.6-cloudhv\"",
        "kernel = \"/opt/agentrun/kernels/vmlinux-6.6-cloudhv\"",
    );
    text = edit(
        &text,
        "[template.artifacts.acceptance]\nbackend = \"firecracker\"",
        "[template.artifacts.acceptance]\nbackend = \"cloud-hv\"",
    );
    let c = NodeConfiguration::parse(&text).unwrap();
    assert_eq!(c.vmm.backend, Some(Backend::CloudHv));
    assert_eq!(c.snapshot.mode, SnapshotMode::Full);
}

#[test]
fn the_deny_list_and_the_native_policy_beside_the_example_read() {
    let denied = agentrun_network_policy::parse_list(DENY_ALWAYS).unwrap();
    assert_eq!(denied.len(), 6);
    let policy =
        agentrun_network_policy::PolicyDocument::from_json(NATIVE_POLICY.as_bytes()).unwrap();
    assert!(format!("{policy:?}").contains("pypi.org"));
}
