#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::IpAddr;
use std::sync::Arc;

use agentrun_identity::{NodeId, SandboxId};
use agentrun_net::{SlotGeneration, Zone};
use agentrun_node::subsystems::{EgressAdmission, NetLink, NetPlane, NetworkPlane};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_config::NodeConfiguration;
use parking_lot::Mutex;

use super::{SlotTopology, gateway_of, namespace_identity};

#[derive(Default)]
struct Recorded(Mutex<Vec<wire::ToNet>>);

impl NetLink for Recorded {
    fn send(&self, message: wire::ToNet) {
        self.0.lock().push(message);
    }
}

fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

#[test]
fn the_gateway_is_the_second_usable_address_of_the_guest_link() {
    assert_eq!(
        gateway_of("169.254.0.20/30"),
        Some("169.254.0.22".parse::<IpAddr>().unwrap())
    );
    assert_eq!(
        gateway_of("fd42:7362:6e62:ffff::/126"),
        Some("fd42:7362:6e62:ffff::2".parse::<IpAddr>().unwrap())
    );
    assert_eq!(gateway_of("not a cidr"), None);
}

#[test]
fn a_bound_slot_completes_the_admit_with_its_hub_tap_listeners_and_gateway() {
    let dir = tempfile::tempdir().unwrap();
    let hub = dir.path().join("arhub");
    std::fs::write(&hub, b"").unwrap();
    let link = Arc::new(Recorded::default());
    let net = Arc::new(NetPlane::new(
        dir.path(),
        Arc::clone(&link) as Arc<dyn NetLink>,
    ));
    let admission = EgressAdmission {
        sandbox: sandbox(),
        epoch: 1,
        mark: 0x4000_0001,
        generation: 3,
        admission: 1,
        policy_digest: "sha256:00".into(),
        forwards: vec![(2049, 40_001)],
        exports: None,
        flows: None,
        group: None,
    };
    net.admit(&admission).unwrap();
    let topology = SlotTopology::new(
        &NodeConfiguration::default(),
        NodeId::parse("node1").unwrap(),
        Arc::clone(&net),
    )
    .with_hub_path(hub.clone());
    let slot = SlotGeneration {
        zone: Zone::new(17).unwrap(),
        subnet: 1,
        transit_v4: None,
        transit_v6: None,
    };
    let tap = topology.names().sandbox_tap(&sandbox(), 3);
    assert!(!topology.slot_known(&sandbox()));
    assert!(topology.slot_bound(sandbox(), &tap, &slot));
    assert!(
        topology.slot_known(&sandbox()),
        "the plane holds the slot's facts"
    );
    let sent = link.0.lock().clone();
    let Some(wire::to_net::Message::Admit(admit)) = sent.last().and_then(|m| m.message.clone())
    else {
        panic!("the admission is sent again: {sent:?}");
    };
    assert_eq!(admit.jail, namespace_identity(&hub));
    assert_eq!(admit.interface, tap.as_str());
    assert_eq!(admit.listeners.len(), 2, "dual stack");
    assert!(
        admit
            .listeners
            .iter()
            .all(|l| l.port == u32::from(slot.listener_port()))
    );
    let forward = admit.forwards.first().unwrap();
    assert_eq!(
        forward.guest.as_ref().unwrap().address,
        vec![169, 254, 0, 22],
        "the forward listens on the guest's gateway"
    );

    // A host with no hub states no slot.
    let absent = SlotTopology::new(
        &NodeConfiguration::default(),
        NodeId::parse("node1").unwrap(),
        net,
    )
    .with_hub_path(dir.path().join("absent"));
    assert!(!absent.slot_bound(sandbox(), &tap, &slot));
}
